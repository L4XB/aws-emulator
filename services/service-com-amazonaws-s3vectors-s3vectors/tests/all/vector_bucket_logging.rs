// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the vector bucket LOGGING slice: PutVectorBucketLogging and
//! GetVectorBucketLogging, served over the real `restJson1` wire through the router
//! production uses.
//!
//! THE RULE: a vector bucket carries AT MOST ONE server access logging configuration. A put
//! REPLACES it with the `loggingEnabled` the status names, a put of an EMPTY status disables
//! logging again, and a get reports the stored configuration — the empty status, with
//! `loggingEnabled` absent, for a bucket logging is disabled on, because the status is a
//! property every vector bucket has rather than a resource of its own. The published bound
//! on the key prefix (800 bytes of UTF-8) is refused as the modelled 400, and a refused put
//! leaves the stored configuration exactly as it was.
//!
//! The tables span what the rule generalises over: whether logging is enabled, the prefix
//! form and size, both `partitionDateSource` values the model's enum publishes, which
//! operation is called, and how the bucket is named (`vectorBucketName`, `vectorBucketArn`).
//! The TARGET bucket's own requirements are decided by the service that holds that bucket,
//! so they are pinned where both services run —
//! `core/router/tests/all/s3vectors_logging_target_bucket_requirements.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_s3vectors_s3vectors::state::logging::MAX_TARGET_PREFIX_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use crate::vector_lifecycle::{
    call, error_code, expected_bucket_arn, field_list, message_of, ok, router,
};

/// A fresh router with one empty vector bucket of this name.
async fn with_bucket(bucket: &str) -> MultiServiceRouter {
    let router = router();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": bucket }),
    )
    .await;
    router
}

/// A `vectorBucketLoggingStatus` that ENABLES logging with these members.
fn enabled(target: &str, prefix: &str, source: &str) -> Value {
    json!({
        "loggingEnabled": {
            "targetBucket": target,
            "targetPrefix": prefix,
            "targetObjectKeyFormat": { "partitionedPrefix": { "partitionDateSource": source } },
        }
    })
}

/// The status GetVectorBucketLogging reports for `bucket`.
async fn get_logging(router: &MultiServiceRouter, bucket: &str) -> Value {
    let body = ok(
        router,
        "GetVectorBucketLogging",
        &json!({ "vectorBucketName": bucket }),
    )
    .await;
    body["vectorBucketLoggingStatus"].clone()
}

/// Statuses a put must accept and a get must report back unchanged.
///
/// The rows differ along what the rule generalises over: the target bucket, the prefix form
/// (empty, nested, no trailing delimiter, at the published byte bound, multi-byte) and both
/// values of `PartitionDateSource` (`smithy_query(query="shape",
/// shape="PartitionDateSource")`).
fn accepted_statuses() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a nested prefix partitioned by event time",
            enabled("vector-logs-target", "vectors/logs/", "EventTime"),
        ),
        (
            "the empty prefix, which adds none",
            enabled("vector-logs-target", "", "DeliveryTime"),
        ),
        (
            "a prefix with no trailing delimiter",
            enabled("other-logs-target", "prefix", "DeliveryTime"),
        ),
        (
            "a prefix at the published byte bound",
            enabled(
                "vector-logs-target",
                &"p".repeat(MAX_TARGET_PREFIX_BYTES),
                "EventTime",
            ),
        ),
        (
            "a multi-byte prefix at the published byte bound",
            enabled(
                "vector-logs-target",
                &"\u{00e9}".repeat(MAX_TARGET_PREFIX_BYTES / 2),
                "EventTime",
            ),
        ),
        (
            "logging disabled by an empty status",
            json!({}),
        ),
    ]
}

/// Every accepted status round-trips through put and get, and the bucket keeps exactly the
/// last one put: a put REPLACES the configuration rather than merging into it.
#[tokio::test]
async fn every_accepted_logging_status_round_trips_through_put_and_get() {
    let router = with_bucket("logging-roundtrip").await;

    for (case, status) in accepted_statuses() {
        ok(
            &router,
            "PutVectorBucketLogging",
            &json!({
                "vectorBucketName": "logging-roundtrip",
                "vectorBucketLoggingStatus": status,
            }),
        )
        .await;
        let reported = get_logging(&router, "logging-roundtrip").await;
        assert_eq!(
            reported, status,
            "case {case:?}: expected {status}, got {reported}"
        );
    }
}

/// A bucket nothing has configured reports the EMPTY status rather than a refusal, and the
/// status goes with the bucket: enabling it on one leaves another's alone, and a bucket
/// re-created under the same name carries no configuration.
#[tokio::test]
async fn a_bucket_logging_is_disabled_on_reports_the_empty_status() {
    let router = router();
    for bucket in ["logging-fresh", "logging-other", "logging-gone"] {
        ok(
            &router,
            "CreateVectorBucket",
            &json!({ "vectorBucketName": bucket }),
        )
        .await;
    }

    // Before any put: the empty status, with no `loggingEnabled` in it.
    for bucket in ["logging-fresh", "logging-other", "logging-gone"] {
        let reported = get_logging(&router, bucket).await;
        assert_eq!(
            reported,
            json!({}),
            "case {bucket:?}: a bucket logging is disabled on reports the empty status, \
             got {reported}"
        );
    }

    let status = enabled("vector-logs-target", "one/", "EventTime");
    for bucket in ["logging-fresh", "logging-gone"] {
        ok(
            &router,
            "PutVectorBucketLogging",
            &json!({ "vectorBucketName": bucket, "vectorBucketLoggingStatus": status }),
        )
        .await;
    }

    let untouched = get_logging(&router, "logging-other").await;
    assert_eq!(
        untouched,
        json!({}),
        "enabling logging on one bucket must not touch another's, got {untouched}"
    );

    // Disabling it on one leaves the other's configuration in place.
    ok(
        &router,
        "PutVectorBucketLogging",
        &json!({ "vectorBucketName": "logging-fresh", "vectorBucketLoggingStatus": json!({}) }),
    )
    .await;
    let reported = get_logging(&router, "logging-gone").await;
    assert_eq!(
        reported, status,
        "disabling logging on one bucket must not touch another's, got {reported}"
    );

    // And the configuration does not outlive its bucket.
    ok(
        &router,
        "DeleteVectorBucket",
        &json!({ "vectorBucketName": "logging-gone" }),
    )
    .await;
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": "logging-gone" }),
    )
    .await;
    let reported = get_logging(&router, "logging-gone").await;
    assert_eq!(
        reported,
        json!({}),
        "a re-created bucket carries no logging configuration, got {reported}"
    );
}

/// The model marks PutVectorBucketLogging `@idempotent`: putting the same status twice, and
/// disabling logging that is already disabled, leave the same state and answer the same way.
#[tokio::test]
async fn a_repeated_put_leaves_the_same_configuration() {
    let router = with_bucket("logging-idempotent").await;
    let status = enabled("vector-logs-target", "repeat/", "DeliveryTime");

    for round in ["first", "second"] {
        ok(
            &router,
            "PutVectorBucketLogging",
            &json!({
                "vectorBucketName": "logging-idempotent",
                "vectorBucketLoggingStatus": status,
            }),
        )
        .await;
        let reported = get_logging(&router, "logging-idempotent").await;
        assert_eq!(
            reported, status,
            "case {round:?} put: expected {status}, got {reported}"
        );
    }

    for round in ["first", "second"] {
        ok(
            &router,
            "PutVectorBucketLogging",
            &json!({
                "vectorBucketName": "logging-idempotent",
                "vectorBucketLoggingStatus": json!({}),
            }),
        )
        .await;
        let reported = get_logging(&router, "logging-idempotent").await;
        assert_eq!(
            reported,
            json!({}),
            "case {round:?} disable: expected the empty status, got {reported}"
        );
    }
}

/// A `targetPrefix` past the published bound is refused as the modelled 400 naming the
/// member that failed, and the refused put stores nothing: the configuration in force stays
/// the one the last accepted put left.
///
/// The rows walk the bound from both sides, in one-byte and two-byte characters.
#[tokio::test]
async fn a_target_prefix_past_the_published_bound_is_refused_and_stores_nothing() {
    let router = with_bucket("logging-prefix-bound").await;
    let in_force = enabled("vector-logs-target", "kept/", "EventTime");
    ok(
        &router,
        "PutVectorBucketLogging",
        &json!({
            "vectorBucketName": "logging-prefix-bound",
            "vectorBucketLoggingStatus": in_force,
        }),
    )
    .await;

    let cases: Vec<(&str, String)> = vec![
        (
            "one byte over the bound",
            "p".repeat(MAX_TARGET_PREFIX_BYTES + 1),
        ),
        (
            "far over the bound",
            "p".repeat(MAX_TARGET_PREFIX_BYTES * 4),
        ),
        (
            "two-byte characters one character past the bound",
            "\u{00e9}".repeat(MAX_TARGET_PREFIX_BYTES / 2 + 1),
        ),
    ];

    for (case, prefix) in cases {
        let (status, body) = call(
            &router,
            "PutVectorBucketLogging",
            &json!({
                "vectorBucketName": "logging-prefix-bound",
                "vectorBucketLoggingStatus": enabled("vector-logs-target", &prefix, "EventTime"),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a prefix past the bound must be refused, got {status} {body}"
        );
        let message = message_of(&body);
        assert!(
            message.contains(&MAX_TARGET_PREFIX_BYTES.to_string()) && !message.contains(&prefix),
            "case {case:?}: the sentence must state the limit and echo no part of the \
             rejected prefix, got {message:?}"
        );
        assert_eq!(
            field_list(&body)
                .first()
                .map(|(path, _)| path.clone())
                .unwrap_or_default(),
            "targetPrefix".to_string(),
            "case {case:?}: fieldList must name the member that failed, got {body}"
        );

        let reported = get_logging(&router, "logging-prefix-bound").await;
        assert_eq!(
            reported, in_force,
            "case {case:?}: a refused put must store nothing, got {reported}"
        );
    }
}

/// A `partitionDateSource` outside the model's own enum is refused ahead of the handler, by
/// the modelled-constraint layer every operation of this service is served behind, and
/// stores nothing — so the handler owns the prefix bound alone and no unmodelled key format
/// can reach the store.
///
/// The rows differ in how the value misses the value set the model publishes
/// (`smithy_query(query="shape", shape="PartitionDateSource")`): wrong case, a value of a
/// neighbouring concept, and the empty string.
#[tokio::test]
async fn a_partition_date_source_outside_the_modelled_enum_is_refused() {
    let router = with_bucket("logging-enum").await;
    let in_force = enabled("vector-logs-target", "kept/", "DeliveryTime");
    ok(
        &router,
        "PutVectorBucketLogging",
        &json!({
            "vectorBucketName": "logging-enum",
            "vectorBucketLoggingStatus": in_force,
        }),
    )
    .await;

    for case in ["eventtime", "CreationTime", ""] {
        let (status, body) = call(
            &router,
            "PutVectorBucketLogging",
            &json!({
                "vectorBucketName": "logging-enum",
                "vectorBucketLoggingStatus": enabled("vector-logs-target", "", case),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a value outside the enum must be refused, got {status} {body}"
        );
        let reported = get_logging(&router, "logging-enum").await;
        assert_eq!(
            reported, in_force,
            "case {case:?}: a refused put must store nothing, got {reported}"
        );
    }
}

/// Either logging operation takes the bucket by `vectorBucketName` or by `vectorBucketArn`,
/// and the two forms reach the same bucket.
#[tokio::test]
async fn a_logging_operation_takes_either_accepted_bucket_form() {
    let router = with_bucket("logging-arn-form").await;
    let arn = expected_bucket_arn("logging-arn-form");
    let status = enabled("vector-logs-target", "by-arn/", "DeliveryTime");

    // Put by ARN, read back by name...
    ok(
        &router,
        "PutVectorBucketLogging",
        &json!({ "vectorBucketArn": arn, "vectorBucketLoggingStatus": status }),
    )
    .await;
    let reported = get_logging(&router, "logging-arn-form").await;
    assert_eq!(
        reported, status,
        "a status put by ARN must be readable by name, got {reported}"
    );

    // ... and by ARN.
    let body = ok(
        &router,
        "GetVectorBucketLogging",
        &json!({ "vectorBucketArn": arn }),
    )
    .await;
    assert_eq!(
        body["vectorBucketLoggingStatus"], status,
        "a get by ARN must report the same status, got {body}"
    );
}

/// A logging operation that cannot resolve the bucket it names is refused the way every
/// bucket-scoped operation of this service refuses it: the modelled 400 for a selector that
/// names no one bucket, and the modelled 404 for a bucket this account does not hold.
#[tokio::test]
async fn a_logging_operation_refuses_a_bucket_it_cannot_resolve() {
    let router = with_bucket("logging-targets").await;
    let status = enabled("vector-logs-target", "refused/", "EventTime");

    // (case, operation, request, status, error code)
    let cases: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "put names no bucket",
            "PutVectorBucketLogging",
            json!({ "vectorBucketLoggingStatus": status }),
            400,
            "ValidationException",
        ),
        (
            "put names a name and an ARN that disagree",
            "PutVectorBucketLogging",
            json!({
                "vectorBucketName": "logging-targets",
                "vectorBucketArn": expected_bucket_arn("other-bucket"),
                "vectorBucketLoggingStatus": status,
            }),
            400,
            "ValidationException",
        ),
        (
            "put names a bucket that does not exist",
            "PutVectorBucketLogging",
            json!({
                "vectorBucketName": "logging-absent",
                "vectorBucketLoggingStatus": status,
            }),
            404,
            "NotFoundException",
        ),
        (
            "get names no bucket",
            "GetVectorBucketLogging",
            json!({}),
            400,
            "ValidationException",
        ),
        (
            "get names an index ARN where a bucket ARN belongs",
            "GetVectorBucketLogging",
            json!({ "vectorBucketArn":
                    format!("{}/index/i", expected_bucket_arn("logging-targets")) }),
            400,
            "ValidationException",
        ),
        (
            "get names a bucket that does not exist",
            "GetVectorBucketLogging",
            json!({ "vectorBucketName": "logging-absent" }),
            404,
            "NotFoundException",
        ),
    ];

    for (case, operation, request, expected_status, code) in cases {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (expected_status, code),
            "case {case:?}: {operation} must answer {expected_status} {code}, got {status} {body}"
        );
    }

    // And the bucket that does exist still carries no configuration: nothing above wrote.
    let reported = get_logging(&router, "logging-targets").await;
    assert_eq!(
        reported,
        json!({}),
        "a refused request must store nothing, got {reported}"
    );
}
