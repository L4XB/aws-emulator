// SPDX-License-Identifier: CC0-1.0

//! `UpdatePipe`, end to end over the wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch` — the one path a
//! socket-served request takes — reusing the harness in `tests/all/pipe_lifecycle.rs`
//! rather than copying it, so what is tested is the HTTP behaviour of `UpdatePipe` read
//! back through `DescribePipe`/`ListPipes` and not a Rust helper.
//!
//! The tables span the class each rule generalises over: which members the request
//! carries, the form and type of their values, the lifecycle state the pipe is in, and
//! the number of concurrent writers.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pipe_lifecycle::{
    call, create, describe, list, listed_names, minimal_body, resting, router,
    with_batch_size_in_force, Reply, PAST_SETTLE, REGION,
};

const ROLE_A: &str = "arn:aws:iam::000000000000:role/pipes-role";
const ROLE_B: &str = "arn:aws:iam::000000000000:role/pipes-other";
const TARGET_A: &str = "arn:aws:lambda:us-west-2:000000000000:function:handler";
const TARGET_B: &str = "arn:aws:sqs:us-west-2:000000000000:results";
const SOURCE_SQS: &str = "arn:aws:sqs:us-west-2:000000000000:orders";
const SOURCE_KINESIS: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/events";
const ENRICHMENT: &str = "arn:aws:lambda:us-west-2:000000000000:function:enrich";

/// One `UpdatePipe` call: `PUT /v1/pipes/{Name}`. Source: the `UpdatePipe` http binding
/// in `OPERATIONS.md`. `pub(crate)` so `tests/all/pipe_refusal_bodies.rs` reaches the SAME
/// one request path rather than copying it.
pub(crate) async fn update(router: &MultiServiceRouter, name: &str, body: Value) -> Reply {
    call(
        router,
        "PUT",
        &format!("/v1/pipes/{name}"),
        Some(body),
        REGION,
    )
    .await
}

/// A `CreatePipe` body carrying the three required members plus `extra`.
pub(crate) fn create_body(source: &str, target: &str, extra: Value) -> Value {
    let mut body = minimal_body(source, target);
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        body[member.clone()] = value.clone();
    }
    body
}

/// One row of the member-by-member update table.
struct Case {
    /// Also the pipe's name, so every row is independent.
    name: String,
    create: Value,
    update: Value,
    /// Members `DescribePipe` must report with exactly this value after the update.
    expected: Value,
    /// Members `DescribePipe` must report nothing for after the update.
    absent: Vec<&'static str>,
}

/// RULE: `UpdatePipe` applies to the stored pipe exactly the members the request carries
/// and leaves every member it omits unchanged; a parameters object it names is written
/// WHOLE, so a field that object omits returns to its system default while the create-only
/// members no request can restate, and the `BatchSize` the source is polled with, are kept.
///
/// The rows differ along what that rule generalises over: which members the request
/// carries, their value (text, unicode text, the empty string, an ARN, numbers, nested
/// structures), which parameters branch is updated, and the pipe's name length.
#[tokio::test]
async fn update_pipe_changes_only_the_members_the_request_carries() {
    let cases = vec![
        Case {
            name: "description-only".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({"Description": "before", "Tags": {"env": "test"}}),
            ),
            update: json!({"RoleArn": ROLE_A, "Description": "after"}),
            expected: json!({
                "Description": "after",
                "Target": TARGET_A,
                "RoleArn": ROLE_A,
                "Tags": {"env": "test"},
            }),
            absent: vec![],
        },
        Case {
            name: "unicode-description".to_string(),
            create: create_body(SOURCE_SQS, TARGET_A, json!({"Description": "before"})),
            update: json!({
                "RoleArn": ROLE_A,
                "Description": "données — 日本語 ✅ 🚀 naïve",
            }),
            expected: json!({"Description": "données — 日本語 ✅ 🚀 naïve"}),
            absent: vec![],
        },
        Case {
            name: "empty-description".to_string(),
            create: create_body(SOURCE_SQS, TARGET_A, json!({"Description": "before"})),
            // `PipeDescription` is `@length(min: 0)`, so the empty string is a value a
            // request may carry — and it is how a caller CLEARS the description: it is
            // stored exactly as an omitted one, so the pipe then reports no `Description`
            // at all. `tests/all/pipe_description.rs` pins that rule over a table.
            update: json!({"RoleArn": ROLE_A, "Description": ""}),
            expected: json!({}),
            absent: vec!["Description"],
        },
        Case {
            name: "role-arn-only".to_string(),
            create: create_body(SOURCE_SQS, TARGET_A, json!({"Description": "kept"})),
            update: json!({"RoleArn": ROLE_B}),
            expected: json!({
                "RoleArn": ROLE_B,
                "Description": "kept",
                "Target": TARGET_A,
            }),
            absent: vec![],
        },
        Case {
            name: "target-replaced".to_string(),
            create: create_body(SOURCE_SQS, TARGET_A, json!({"Description": "kept"})),
            update: json!({"RoleArn": ROLE_A, "Target": TARGET_B}),
            expected: json!({"Target": TARGET_B, "Description": "kept"}),
            absent: vec![],
        },
        Case {
            name: "target-parameters-overridden-as-one".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_B,
                json!({
                    "TargetParameters": {
                        "InputTemplate": "$.detail",
                        "SqsQueueParameters": {"MessageGroupId": "g1"},
                    },
                }),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "TargetParameters": {"InputTemplate": "$.id"},
            }),
            // `SqsQueueParameters` was not re-specified, so it is back at its default.
            expected: json!({"TargetParameters": {"InputTemplate": "$.id"}}),
            absent: vec![],
        },
        Case {
            name: "enrichment-removed".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({
                    "Enrichment": ENRICHMENT,
                    "EnrichmentParameters": {"InputTemplate": "$.detail"},
                }),
            ),
            // `OptionalArn` admits the empty string, which is how an enrichment resource
            // is removed.
            update: json!({"RoleArn": ROLE_A, "Enrichment": ""}),
            expected: json!({}),
            absent: vec!["Enrichment"],
        },
        Case {
            name: "enrichment-added".to_string(),
            create: minimal_body(SOURCE_SQS, TARGET_A),
            update: json!({
                "RoleArn": ROLE_A,
                "Enrichment": ENRICHMENT,
                "EnrichmentParameters": {"InputTemplate": "$.detail"},
            }),
            expected: json!({
                "Enrichment": ENRICHMENT,
                "EnrichmentParameters": {"InputTemplate": "$.detail"},
            }),
            absent: vec![],
        },
        Case {
            name: "kms-key-removed".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({"KmsKeyIdentifier": "alias/pipes-key"}),
            ),
            // The operation doc: specifying an empty string moves the pipe back to the
            // Amazon Web Services owned key, so no customer managed key is reported.
            update: json!({"RoleArn": ROLE_A, "KmsKeyIdentifier": ""}),
            expected: json!({}),
            absent: vec!["KmsKeyIdentifier"],
        },
        Case {
            name: "kms-key-replaced".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({"KmsKeyIdentifier": "alias/pipes-key"}),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "KmsKeyIdentifier": "arn:aws:kms:us-west-2:000000000000:key/abcd1234",
            }),
            expected: json!({
                "KmsKeyIdentifier": "arn:aws:kms:us-west-2:000000000000:key/abcd1234",
            }),
            absent: vec![],
        },
        Case {
            name: "source-parameters-object-replaced-whole".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({
                    "SourceParameters": {
                        "FilterCriteria": {"Filters": [{"Pattern": "{\"source\":[\"demo\"]}"}]},
                        "SqsQueueParameters": {
                            "BatchSize": 7,
                            "MaximumBatchingWindowInSeconds": 3,
                        },
                    },
                }),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": 9}},
            }),
            // The parameters object the update NAMES is written whole, so the batching
            // window it leaves out returns to its default (absent); `FilterCriteria` is a
            // member of its own that this request does not name at all, so it stays.
            expected: json!({
                "SourceParameters": {
                    "FilterCriteria": {"Filters": [{"Pattern": "{\"source\":[\"demo\"]}"}]},
                    "SqsQueueParameters": {"BatchSize": 9},
                },
            }),
            absent: vec![],
        },
        Case {
            name: "source-parameters-keep-create-only-members".to_string(),
            create: create_body(
                SOURCE_KINESIS,
                TARGET_A,
                json!({
                    "SourceParameters": {
                        "KinesisStreamParameters": {
                            "StartingPosition": "LATEST",
                            "BatchSize": 5,
                            "MaximumRetryAttempts": 4,
                        },
                    },
                }),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "SourceParameters": {"KinesisStreamParameters": {"BatchSize": 11}},
            }),
            // `UpdatePipeSourceKinesisStreamParameters` has no `StartingPosition`, so no
            // request can restate it and the created one is kept; `MaximumRetryAttempts` it
            // CAN express, so leaving it out puts it back at its default (absent).
            expected: json!({
                "SourceParameters": {
                    "KinesisStreamParameters": {
                        "StartingPosition": "LATEST",
                        "BatchSize": 11,
                    },
                },
            }),
            absent: vec![],
        },
        Case {
            name: "log-configuration-replaced".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({
                    "LogConfiguration": {
                        "Level": "INFO",
                        "CloudwatchLogsLogDestination": {
                            "LogGroupArn": "arn:aws:logs:us-west-2:000000000000:log-group:/aws/pipes",
                        },
                    },
                }),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "LogConfiguration": {
                    "Level": "ERROR",
                    "S3LogDestination": {
                        "BucketName": "pipe-logs",
                        "BucketOwner": "000000000000",
                        "OutputFormat": "json",
                    },
                },
            }),
            expected: json!({
                "LogConfiguration": {
                    "Level": "ERROR",
                    "S3LogDestination": {
                        "BucketName": "pipe-logs",
                        "BucketOwner": "000000000000",
                        "OutputFormat": "json",
                    },
                },
            }),
            absent: vec![],
        },
        Case {
            name: "desired-state-and-description".to_string(),
            create: create_body(
                SOURCE_SQS,
                TARGET_A,
                json!({"DesiredState": "RUNNING", "Description": "before"}),
            ),
            update: json!({
                "RoleArn": ROLE_A,
                "DesiredState": "STOPPED",
                "Description": "stopping",
            }),
            expected: json!({"Description": "stopping", "DesiredState": "STOPPED"}),
            absent: vec![],
        },
        Case {
            // The longest name `PipeName` allows (`@length(max: 64)`).
            name: "u".repeat(64),
            create: minimal_body(SOURCE_SQS, TARGET_A),
            update: json!({"RoleArn": ROLE_A, "Description": "longest name"}),
            expected: json!({"Description": "longest name"}),
            absent: vec![],
        },
    ];

    for case in cases {
        let name = case.name.as_str();
        let router = router();
        let created = create(&router, name, case.create.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreatePipe must succeed, got {created:?}"
        );
        // Past the settle span the pipe is out of CREATING, so the update is accepted.
        tokio::time::sleep(PAST_SETTLE).await;

        let updated = update(&router, name, case.update.clone()).await;
        assert_eq!(
            updated.status, 200,
            "case {name:?}: UpdatePipe must succeed, got {updated:?}"
        );
        assert_eq!(
            updated.string("Arn"),
            created.string("Arn"),
            "case {name:?}: an update must not re-mint the ARN, got {updated:?}"
        );
        assert_eq!(
            updated.string("Name"),
            name,
            "case {name:?}: UpdatePipe must echo the name, got {updated:?}"
        );
        assert_eq!(
            updated.number("CreationTime"),
            created.number("CreationTime"),
            "case {name:?}: CreationTime must never change, got {updated:?}"
        );
        // The two stamps are reported at the granularity this service reports one — whole
        // seconds — so an update that lands in the SAME second as the create reports the
        // same value; what the rule forbids is the stamp going backwards.
        assert!(
            updated.number("LastModifiedTime") >= created.number("LastModifiedTime"),
            "case {name:?}: the update must not move LastModifiedTime back from {}, got {:?}",
            created.number("LastModifiedTime"),
            updated.number("LastModifiedTime")
        );

        // An update that names no `DesiredState` leaves the pipe's own one alone.
        let expected_desired = case
            .update
            .get("DesiredState")
            .or_else(|| case.create.get("DesiredState"))
            .and_then(Value::as_str)
            .unwrap_or("RUNNING")
            .to_string();
        assert_eq!(
            updated.string("DesiredState"),
            expected_desired,
            "case {name:?}: DesiredState must be {expected_desired}, got {updated:?}"
        );

        tokio::time::sleep(PAST_SETTLE).await;
        let described = describe(&router, name).await;
        assert_eq!(
            described.status, 200,
            "case {name:?}: DescribePipe must still find the pipe, got {described:?}"
        );
        for (member, expected) in case
            .expected
            .as_object()
            .expect("the case's expectations are an object")
        {
            assert_eq!(
                described.member(member),
                expected,
                "case {name:?}: DescribePipe must report {member} as {expected}, got {:?}",
                described.member(member)
            );
        }
        for member in &case.absent {
            assert_eq!(
                described.member(member),
                &Value::Null,
                "case {name:?}: {member} was removed, so DescribePipe must report none, \
                 got {:?}",
                described.member(member)
            );
        }
        // `Source` is not an `UpdatePipe` member, so no update can move it.
        assert_eq!(
            described.member("Source"),
            case.create
                .get("Source")
                .expect("every case creates a source"),
            "case {name:?}: Source is not updatable, got {:?}",
            described.member("Source")
        );
        assert_eq!(
            described.string("CurrentState"),
            expected_desired,
            "case {name:?}: past the settle span the pipe must be {expected_desired}, \
             got {described:?}"
        );
    }
}

/// RULE: an accepted update puts the pipe into `UPDATING` at once and the move into the
/// state it is meant to be in is owed to the clock, so a caller acting straight after the
/// call still sees `UPDATING` and one past the span sees the settled state.
///
/// The rows differ along the pipe's stored desired state and whether the update names one.
#[tokio::test]
async fn update_pipe_reports_updating_then_settles_into_the_desired_state() {
    // (case, the created DesiredState, the DesiredState the update names, the settled state)
    let rows: Vec<(&str, Option<&str>, Option<&str>, &str)> = vec![
        ("default-untouched", None, None, "RUNNING"),
        ("running-untouched", Some("RUNNING"), None, "RUNNING"),
        ("running-to-stopped", Some("RUNNING"), Some("STOPPED"), "STOPPED"),
        ("stopped-untouched", Some("STOPPED"), None, "STOPPED"),
        ("stopped-to-running", Some("STOPPED"), Some("RUNNING"), "RUNNING"),
        ("stopped-restated", Some("STOPPED"), Some("STOPPED"), "STOPPED"),
    ];

    for (case, created_state, requested_state, settled) in rows {
        let router = router();
        let mut body = minimal_body(SOURCE_SQS, TARGET_A);
        if let Some(created_state) = created_state {
            body["DesiredState"] = json!(created_state);
        }
        let created = create(&router, case, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must succeed, got {created:?}"
        );
        tokio::time::sleep(PAST_SETTLE).await;

        let mut update_body = json!({"RoleArn": ROLE_A});
        if let Some(requested_state) = requested_state {
            update_body["DesiredState"] = json!(requested_state);
        }
        let updated = update(&router, case, update_body).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdatePipe must succeed, got {updated:?}"
        );
        assert_eq!(
            updated.string("CurrentState"),
            "UPDATING",
            "case {case:?}: an accepted update reports UPDATING, got {updated:?}"
        );
        assert_eq!(
            updated.string("DesiredState"),
            settled,
            "case {case:?}: DesiredState must be {settled}, got {updated:?}"
        );

        let immediately = describe(&router, case).await;
        assert_eq!(
            immediately.string("CurrentState"),
            "UPDATING",
            "case {case:?}: a caller acting straight after the update still sees \
             UPDATING, got {immediately:?}"
        );

        // Nothing sleeps in the handler; the due instant is stored, so the move shows up
        // on the first read taken past it.
        tokio::time::sleep(PAST_SETTLE).await;
        let settled_read = describe(&router, case).await;
        assert_eq!(
            settled_read.string("CurrentState"),
            settled,
            "case {case:?}: past the settle span the pipe must be {settled}, \
             got {settled_read:?}"
        );
        assert_eq!(
            settled_read.number("LastModifiedTime"),
            immediately.number("LastModifiedTime"),
            "case {case:?}: settling a state move must not re-stamp LastModifiedTime, \
             got {settled_read:?}"
        );
    }
}

/// One row of the mid-transition table: the pipe/case name, the HTTP method of the call
/// that starts the transition (empty for the CREATING row, which the create itself
/// starts), that call's URI suffix under `/v1/pipes/{Name}`, and the transient state it
/// leaves the pipe in.
type TransitionRow = (&'static str, &'static str, &'static str, &'static str);

/// RULE: a pipe whose last call left it mid-transition is not reconfigurable — until that
/// move lands, `UpdatePipe` is refused with `ConflictException` (409) and the stored
/// record is left exactly as it was; once it has landed the same update is accepted.
///
/// The rows differ along which call started the transition, hence which transient state
/// the pipe is in.
#[tokio::test]
async fn update_pipe_during_a_transition_is_refused_and_changes_nothing() {
    let rows: Vec<TransitionRow> = vec![
        ("creating", "", "", "CREATING"),
        ("stopping", "POST", "/stop", "STOPPING"),
        ("starting", "POST", "/start", "STARTING"),
        ("updating", "PUT", "", "UPDATING"),
    ];

    for (case, method, suffix, transient) in rows {
        let router = router();
        let created = create(
            &router,
            case,
            create_body(SOURCE_SQS, TARGET_A, json!({"Description": "kept"})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must succeed, got {created:?}"
        );

        if !method.is_empty() {
            // Let the CREATING move land first, then start the one under test.
            tokio::time::sleep(PAST_SETTLE).await;
            let uri = format!("/v1/pipes/{case}{suffix}");
            let body = if method == "PUT" {
                Some(json!({"RoleArn": ROLE_A, "Description": "kept"}))
            } else {
                None
            };
            let starting = call(&router, method, &uri, body, REGION).await;
            assert_eq!(
                starting.status, 200,
                "case {case:?}: the call that starts the transition must succeed, \
                 got {starting:?}"
            );
            assert_eq!(
                starting.string("CurrentState"),
                transient,
                "case {case:?}: that call must leave the pipe {transient}, got {starting:?}"
            );
        }

        let refused = update(
            &router,
            case,
            json!({"RoleArn": ROLE_B, "Description": "must not land"}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (409, "ConflictException"),
            "case {case:?}: an update while {transient} must be 409 ConflictException, \
             got {refused:?}"
        );

        let described = describe(&router, case).await;
        assert_eq!(
            described.string("Description"),
            "kept",
            "case {case:?}: a refused update must not have changed the record, \
             got {described:?}"
        );
        assert_eq!(
            described.string("RoleArn"),
            ROLE_A,
            "case {case:?}: a refused update must not have changed the record, \
             got {described:?}"
        );

        // Once the move has landed the very same update is accepted.
        tokio::time::sleep(PAST_SETTLE).await;
        let accepted = update(
            &router,
            case,
            json!({"RoleArn": ROLE_B, "Description": "lands now"}),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: past the transition the update must be accepted, \
             got {accepted:?}"
        );
        let reread = describe(&router, case).await;
        assert_eq!(
            reread.string("Description"),
            "lands now",
            "case {case:?}: the accepted update must be readable back, got {reread:?}"
        );
    }
}

/// RULE: `UpdatePipe` names a pipe that must already exist — a name nothing created is
/// `NotFoundException` (404) and no pipe by that name comes into being.
///
/// The rows differ along the form of the absent name: plain, differing only in case from
/// a stored one, the longest the model allows, and one carrying the other characters
/// `PipeName`'s pattern admits.
#[tokio::test]
async fn update_pipe_on_an_unknown_name_is_not_found_and_creates_nothing() {
    let router = router();
    let created = create(&router, "stored", minimal_body(SOURCE_SQS, TARGET_A)).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );

    let long_name = "n".repeat(64);
    let rows: Vec<&str> = vec![
        "never-created",
        // `PipeName` is case-sensitive, so this is a different pipe from "stored".
        "STORED",
        long_name.as_str(),
        "dotted.name_with-every.allowed_char0",
    ];
    for name in rows {
        let refused = update(
            &router,
            name,
            json!({"RoleArn": ROLE_A, "Description": "for a pipe that is not there"}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (404, "NotFoundException"),
            "case {name:?}: UpdatePipe on an unknown name must be 404 NotFoundException, \
             got {refused:?}"
        );
        let described = describe(&router, name).await;
        assert_eq!(
            described.status, 404,
            "case {name:?}: the refused update must not have created a pipe, \
             got {described:?}"
        );
        let listed = listed_names(&list(&router, "").await);
        assert_eq!(
            listed,
            vec!["stored".to_string()],
            "case {name:?}: ListPipes must still report only the fixture pipe, got {listed:?}"
        );
    }
}

/// RULE: an update outside what the service accepts is refused — `ValidationException`
/// (400) — and the stored record is left as it was.
///
/// The rows differ along which rule the request breaks: a required member, a modelled
/// length, a modelled pattern, a modelled enum, and the one rule the model cannot state
/// (a `SourceParameters` branch whose create-only members the pipe holds nothing for).
#[tokio::test]
async fn update_pipe_refuses_a_request_outside_what_the_service_accepts() {
    let router = router();
    let created = create(
        &router,
        "guarded",
        create_body(
            SOURCE_SQS,
            TARGET_A,
            json!({
                "Description": "kept",
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": 4}},
            }),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );
    tokio::time::sleep(PAST_SETTLE).await;

    let too_long = "d".repeat(513);
    let rows: Vec<(&str, Value)> = vec![
        ("RoleArn missing", json!({"Description": "no role"})),
        (
            "RoleArn outside its pattern",
            json!({"RoleArn": "not-an-arn"}),
        ),
        (
            "Description longer than PipeDescription allows",
            json!({"RoleArn": ROLE_A, "Description": too_long}),
        ),
        (
            "DesiredState outside RequestedPipeState",
            json!({"RoleArn": ROLE_A, "DesiredState": "PAUSED"}),
        ),
        (
            "Target shorter than Arn allows",
            json!({"RoleArn": ROLE_A, "Target": ""}),
        ),
        (
            // The pipe holds no DynamoDB stream parameters, so the members only
            // `CreatePipe` can state (the starting position) have nowhere to come from.
            "SourceParameters branch the pipe has none of",
            json!({
                "RoleArn": ROLE_A,
                "SourceParameters": {"DynamoDBStreamParameters": {"BatchSize": 2}},
            }),
        ),
    ];

    for (case, body) in rows {
        let refused = update(&router, "guarded", body).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {refused:?}"
        );
    }

    let described = describe(&router, "guarded").await;
    assert_eq!(
        described.string("Description"),
        "kept",
        "a refused update must not have changed the record, got {described:?}"
    );
    assert_eq!(
        described.string("RoleArn"),
        ROLE_A,
        "a refused update must not have changed the record, got {described:?}"
    );
    assert_eq!(
        described.member("SourceParameters"),
        &json!({"SqsQueueParameters": {"BatchSize": 4}}),
        "a refused update must not have changed the record, got {described:?}"
    );
}

/// RULE: updates racing on one pipe are serialised — at least one is accepted, every
/// refusal is the modelled conflict, and the stored record ends as ONE writer's whole
/// update rather than a mix of several.
///
/// The rows differ along the number of writers racing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_updates_leave_one_writers_update_whole() {
    for writers in [2usize, 3, 8] {
        let router = Arc::new(router());
        let name = format!("raced-{writers}");
        let created = create(&router, &name, minimal_body(SOURCE_SQS, TARGET_A)).await;
        assert_eq!(
            created.status, 200,
            "case {writers}: CreatePipe must succeed, got {created:?}"
        );
        // Out of CREATING, so the race is between the updates and nothing else.
        tokio::time::sleep(PAST_SETTLE).await;

        let mut tasks = Vec::new();
        for writer in 0..writers {
            let router = Arc::clone(&router);
            let name = name.clone();
            tasks.push(tokio::spawn(async move {
                // Three members moved together: a record carrying one writer's value for
                // one of them and another writer's for a second would be corrupt.
                let body = json!({
                    "Description": format!("writer-{writer}"),
                    "Target": format!("arn:aws:sqs:us-west-2:000000000000:results-{writer}"),
                    "RoleArn": format!("arn:aws:iam::000000000000:role/writer-{writer}"),
                });
                update(&router, &name, body).await
            }));
        }

        let mut accepted = 0usize;
        for task in tasks {
            let reply = task.await.expect("the update task must not panic");
            if reply.status == 200 {
                accepted += 1;
            } else {
                assert_eq!(
                    (reply.status, reply.error_code.as_str()),
                    (409, "ConflictException"),
                    "case {writers}: a racing update is either accepted or the modelled \
                     conflict, got {reply:?}"
                );
            }
        }
        assert!(
            accepted >= 1,
            "case {writers}: at least one racing UpdatePipe must be accepted, \
             got {accepted} of {writers}"
        );

        tokio::time::sleep(PAST_SETTLE).await;
        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 200,
            "case {writers}: DescribePipe must still find the pipe, got {described:?}"
        );
        let landed = described.string("Description");
        let writer = landed
            .strip_prefix("writer-")
            .and_then(|index| index.parse::<usize>().ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {writers}: the stored Description must be one writer's, \
                     got {described:?}"
                )
            });
        assert!(
            writer < writers,
            "case {writers}: the stored Description names writer {writer}, got {described:?}"
        );
        assert_eq!(
            described.string("Target"),
            format!("arn:aws:sqs:us-west-2:000000000000:results-{writer}"),
            "case {writers}: Target must come from the same writer as Description \
             ({writer}), got {described:?}"
        );
        assert_eq!(
            described.string("RoleArn"),
            format!("arn:aws:iam::000000000000:role/writer-{writer}"),
            "case {writers}: RoleArn must come from the same writer as Description \
             ({writer}), got {described:?}"
        );
    }
}

/// A DynamoDB stream `Source`, whose ARN names the table's stream rather than the table.
const SOURCE_DYNAMODB: &str =
    "arn:aws:dynamodb:us-west-2:000000000000:table/orders/stream/2026-01-01T00:00:00.000";

/// A Rabbit MQ broker `Source`: an Amazon MQ broker ARN, which names the broker without
/// saying which engine it runs.
const SOURCE_RABBIT_MQ: &str = "arn:aws:mq:us-west-2:000000000000:broker:orders:b-1234";

/// A self-managed Apache Kafka `Source`: the `smk://` form the other branch of `ArnOrUrl`
/// admits.
const SOURCE_SELF_MANAGED_KAFKA: &str = "smk://b-1.broker.kafka.us-west-2.amazonaws.com:9092";

/// One row of the source-parameter replacement table.
struct Merge {
    case: &'static str,
    source: &'static str,
    /// The `SourceParameters` the pipe is CREATED with.
    created: Value,
    /// The `SourceParameters` the update carries.
    sent: Value,
    /// The `SourceParameters` the pipe is left STORED with; the read reports them with the
    /// batch size in force (`with_batch_size_in_force`), because a read reports the
    /// configuration the pipe is polled under.
    reported: Value,
}

/// RULE: a service-specific parameters object an `UpdatePipe` NAMES REPLACES the stored one
/// of that member in full — "EventBridge updates the fields in these objects atomically as
/// one and overrides existing values … if you don't specify an optional field in one of
/// these Parameters objects, EventBridge sets that field to its system-default value during
/// the update" (the operation's own documentation) — with ONE exception: the `BatchSize` the
/// pipe polls its source with stays in force until a request states another, so an object
/// that does not restate it keeps the size the pipe was configured with. The members of
/// `SourceParameters` the request does not name at all, and the create-only members
/// `UpdatePipeSourceParameters` cannot express, are left exactly as the pipe holds them.
///
/// The rows differ along what that rule generalises over: the source type (a queue, both
/// stream types, a broker, a self-managed Kafka cluster), which member the update restates
/// and which it leaves out, whether the parameters object itself is mentioned at all, and the
/// type of the values dropped or carried over (integers, an enum, text, a list, a union, a
/// nested structure). The recorded case — a queue source whose batching window an update
/// does not restate — is the first row.
#[tokio::test]
async fn update_pipe_replaces_the_source_parameters_object_it_names() {
    // The event pattern the filtered rows are created with, kept as one value so the row
    // that leaves `FilterCriteria` out can state that the pipe still reports it.
    let pattern = json!({"Filters": [{"Pattern": "{\"source\":[\"demo\"]}"}]});
    let cases = [
        Merge {
            case: "queue-batching-window-dropped",
            source: SOURCE_SQS,
            created: json!({
                "SqsQueueParameters": {"BatchSize": 1, "MaximumBatchingWindowInSeconds": 25},
            }),
            sent: json!({"SqsQueueParameters": {"BatchSize": 4}}),
            reported: json!({"SqsQueueParameters": {"BatchSize": 4}}),
        },
        Merge {
            case: "queue-batch-size-not-restated",
            source: SOURCE_SQS,
            created: json!({"SqsQueueParameters": {"BatchSize": 4}}),
            sent: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 30}}),
            // The batch size the create put in force is not a field of the object this
            // request restates: it stays until a request states another.
            reported: json!({
                "SqsQueueParameters": {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 30},
            }),
        },
        Merge {
            case: "queue-parameters-not-mentioned-at-all",
            source: SOURCE_SQS,
            created: json!({
                "FilterCriteria": pattern.clone(),
                "SqsQueueParameters": {"BatchSize": 2},
            }),
            // "To remove a filter, specify a FilterCriteria object with an empty array of
            // Filter objects" (`UpdatePipeSourceParameters$FilterCriteria`) — the one member
            // this request carries, so the queue parameters are left alone.
            sent: json!({"FilterCriteria": {"Filters": []}}),
            reported: json!({"SqsQueueParameters": {"BatchSize": 2}}),
        },
        Merge {
            case: "filter-criteria-left-out",
            source: SOURCE_SQS,
            created: json!({
                "FilterCriteria": pattern.clone(),
                "SqsQueueParameters": {"BatchSize": 2},
            }),
            sent: json!({"SqsQueueParameters": {"BatchSize": 5}}),
            reported: json!({
                "FilterCriteria": pattern.clone(),
                "SqsQueueParameters": {"BatchSize": 5},
            }),
        },
        Merge {
            case: "kinesis-stream-members-dropped",
            source: SOURCE_KINESIS,
            created: json!({
                "KinesisStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": 5,
                    "MaximumRetryAttempts": 4,
                    "MaximumRecordAgeInSeconds": 120,
                    "ParallelizationFactor": 2,
                    "OnPartialBatchItemFailure": "AUTOMATIC_BISECT",
                },
            }),
            sent: json!({"KinesisStreamParameters": {"MaximumBatchingWindowInSeconds": 7}}),
            // `StartingPosition` survives because the update shape cannot express it, so no
            // request can restate it, and the batch size because it stays in force until one
            // does. Everything else the object named is back at its default.
            reported: json!({
                "KinesisStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": 5,
                    "MaximumBatchingWindowInSeconds": 7,
                },
            }),
        },
        Merge {
            case: "dynamodb-stream-retry-bound-dropped",
            source: SOURCE_DYNAMODB,
            created: json!({
                "DynamoDBStreamParameters": {
                    "StartingPosition": "TRIM_HORIZON",
                    "BatchSize": 3,
                    "MaximumRetryAttempts": 2,
                },
            }),
            sent: json!({"DynamoDBStreamParameters": {"BatchSize": 6}}),
            reported: json!({
                "DynamoDBStreamParameters": {
                    "StartingPosition": "TRIM_HORIZON",
                    "BatchSize": 6,
                },
            }),
        },
        Merge {
            case: "broker-credentials-restated-queue-and-batch-kept",
            source: SOURCE_RABBIT_MQ,
            created: json!({
                "RabbitMQBrokerParameters": {
                    "Credentials": {
                        "BasicAuth":
                            "arn:aws:secretsmanager:us-west-2:000000000000:secret:mq-abc",
                    },
                    "QueueName": "orders",
                    "VirtualHost": "prod",
                    "BatchSize": 3,
                },
            }),
            // `Credentials` is `@required` on the update shape, so every request that
            // carries this object restates them; the rest is left out.
            sent: json!({
                "RabbitMQBrokerParameters": {
                    "Credentials": {
                        "BasicAuth":
                            "arn:aws:secretsmanager:us-west-2:000000000000:secret:mq-def",
                    },
                    "MaximumBatchingWindowInSeconds": 9,
                },
            }),
            // The queue and the virtual host are create-only, so they are kept, and so is
            // the batch size in force.
            reported: json!({
                "RabbitMQBrokerParameters": {
                    "Credentials": {
                        "BasicAuth":
                            "arn:aws:secretsmanager:us-west-2:000000000000:secret:mq-def",
                    },
                    "QueueName": "orders",
                    "VirtualHost": "prod",
                    "BatchSize": 3,
                    "MaximumBatchingWindowInSeconds": 9,
                },
            }),
        },
        Merge {
            case: "self-managed-kafka-credentials-dropped",
            source: SOURCE_SELF_MANAGED_KAFKA,
            created: json!({
                "SelfManagedKafkaParameters": {
                    "TopicName": "orders",
                    "StartingPosition": "LATEST",
                    "AdditionalBootstrapServers": ["b-2.broker.example.com:9092"],
                    "ConsumerGroupID": "group-1",
                    "BatchSize": 3,
                    "Credentials": {
                        "BasicAuth":
                            "arn:aws:secretsmanager:us-west-2:000000000000:secret:kafka-abc",
                    },
                },
            }),
            sent: json!({"SelfManagedKafkaParameters": {"MaximumBatchingWindowInSeconds": 12}}),
            // The topic, the starting position, the extra bootstrap servers and the consumer
            // group are create-only, and the batch size stays in force; the credentials this
            // object omits are neither, so they go.
            reported: json!({
                "SelfManagedKafkaParameters": {
                    "TopicName": "orders",
                    "StartingPosition": "LATEST",
                    "AdditionalBootstrapServers": ["b-2.broker.example.com:9092"],
                    "ConsumerGroupID": "group-1",
                    "BatchSize": 3,
                    "MaximumBatchingWindowInSeconds": 12,
                },
            }),
        },
    ];

    for (index, case) in cases.into_iter().enumerate() {
        let router = router();
        let name = format!("merged-{index}");
        let mut body = create_body(
            case.source,
            TARGET_A,
            json!({"SourceParameters": case.created.clone()}),
        );
        // STOPPED, because this table is about the configuration a write leaves behind and
        // not about what a running pipe does with it.
        body["DesiredState"] = json!("STOPPED");
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            case.case
        );
        resting(&router, &name).await;

        let updated = update(
            &router,
            &name,
            json!({"RoleArn": ROLE_A, "SourceParameters": case.sent.clone()}),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePipe must succeed, got {updated:?}",
            case.case
        );

        let described = resting(&router, &name).await;
        assert_eq!(
            described.status, 200,
            "case {:?}: DescribePipe must find the pipe, got {described:?}",
            case.case
        );
        let expected = with_batch_size_in_force(&case.reported);
        assert_eq!(
            described.member("SourceParameters"),
            &expected,
            "case {:?}: DescribePipe must report SourceParameters as {expected}, got {:?}",
            case.case,
            described.member("SourceParameters")
        );
    }
}

/// One row of the cleared-member table.
struct Cleared {
    case: &'static str,
    /// The members the pipe is CREATED with, beside the three required ones.
    created: Value,
    /// The members the update carries, beside `RoleArn`.
    sent: Value,
    /// The member `DescribePipe` must report the container of, and the member inside that
    /// container the read must report NOTHING for.
    container: &'static str,
    cleared: &'static str,
}

/// RULE: a member whose EMPTY value is how a caller says "none" — an `InputTemplate` that is
/// the empty string, a `FilterCriteria` carrying an empty array of filters, the documented
/// way to remove a filter (`UpdatePipeSourceParameters$FilterCriteria`) — is stored exactly
/// as an omitted one, so a read afterwards reports no such member at all and the pipe is
/// left passing the raw source record on and admitting every record.
///
/// The rows differ along what that rule generalises over: which member is cleared (the
/// target's template, the enrichment's, the source's filter), which write clears it
/// (`CreatePipe` as well as `UpdatePipe`), and whether the container keeps other members
/// beside the cleared one.
#[tokio::test]
async fn an_empty_value_clears_the_member_it_is_sent_on() {
    let pattern = json!({"Filters": [{"Pattern": "{\"source\":[\"demo\"]}"}]});
    let cases = [
        Cleared {
            case: "target-template-cleared-by-an-update",
            created: json!({"TargetParameters": {"InputTemplate": "{\"id\": <$.id>}"}}),
            sent: json!({"TargetParameters": {"InputTemplate": ""}}),
            container: "TargetParameters",
            cleared: "InputTemplate",
        },
        Cleared {
            case: "enrichment-template-cleared-by-an-update",
            created: json!({
                "Enrichment": ENRICHMENT,
                "EnrichmentParameters": {"InputTemplate": "{\"id\": <$.id>}"},
            }),
            sent: json!({"EnrichmentParameters": {"InputTemplate": ""}}),
            container: "EnrichmentParameters",
            cleared: "InputTemplate",
        },
        Cleared {
            case: "filter-cleared-by-an-update",
            created: json!({
                "SourceParameters": {
                    "FilterCriteria": pattern.clone(),
                    "SqsQueueParameters": {"BatchSize": 1},
                },
            }),
            sent: json!({"SourceParameters": {"FilterCriteria": {"Filters": []}}}),
            container: "SourceParameters",
            cleared: "FilterCriteria",
        },
        Cleared {
            case: "target-template-never-installed",
            created: json!({"TargetParameters": {"InputTemplate": ""}}),
            // The update moves another member, so the empty template the create carried is
            // the only thing that could have put one on the record.
            sent: json!({"Description": "unrelated"}),
            container: "TargetParameters",
            cleared: "InputTemplate",
        },
        Cleared {
            case: "filter-never-installed",
            created: json!({
                "SourceParameters": {
                    "FilterCriteria": {"Filters": []},
                    "SqsQueueParameters": {"BatchSize": 1},
                },
            }),
            sent: json!({"Description": "unrelated"}),
            container: "SourceParameters",
            cleared: "FilterCriteria",
        },
    ];

    for case in cases {
        let router = router();
        let name = case.case;
        let mut body = create_body(SOURCE_SQS, TARGET_A, case.created.clone());
        body["DesiredState"] = json!("STOPPED");
        let created = create(&router, name, body).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreatePipe must succeed, got {created:?}"
        );
        resting(&router, name).await;

        let mut update_body = json!({"RoleArn": ROLE_A});
        for (member, value) in case
            .sent
            .as_object()
            .expect("the sent members are an object")
        {
            update_body[member.clone()] = value.clone();
        }
        let updated = update(&router, name, update_body).await;
        assert_eq!(
            updated.status, 200,
            "case {name:?}: UpdatePipe must succeed, got {updated:?}"
        );

        let described = resting(&router, name).await;
        let container = described.member(case.container).clone();
        assert_eq!(
            container.get(case.cleared),
            None,
            "case {name:?}: {} must carry no {} once it was sent empty, got {container}",
            case.container,
            case.cleared
        );
    }
}

/// RULE: an Amazon S3 log destination is stored with the format its records are written in
/// — the one the configuration names, or `json` where it names none, since "EventBridge
/// currently only supports json formatting" (`S3LogDestinationParameters$OutputFormat`) — so
/// a read reports the format in force beside the bucket rather than nothing.
///
/// The rows differ along what that rule generalises over: whether the configuration names a
/// format and which of the modelled ones it names (`S3OutputFormat`: json | plain | w3c),
/// whether a prefix is given, and which write installed the configuration.
#[tokio::test]
async fn an_s3_log_destination_reports_the_format_its_records_are_written_in() {
    const BUCKET: &str = "pipe-logs";
    // (the case and pipe name, the OutputFormat the configuration names, the format the read
    // must report)
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("s3formatomitted", None, "json"),
        ("s3formatjson", Some("json"), "json"),
        // The other two values `S3OutputFormat` declares, which a configuration may name.
        ("s3formatplain", Some("plain"), "plain"),
        ("s3formatw3c", Some("w3c"), "w3c"),
    ];

    for (case, named, expected) in rows {
        let router = router();
        let mut destination = json!({
            "BucketName": BUCKET,
            "BucketOwner": "000000000000",
            "Prefix": "pipe-logs",
        });
        if let Some(named) = named {
            destination["OutputFormat"] = json!(named);
        }
        let mut body = create_body(
            SOURCE_SQS,
            TARGET_A,
            json!({
                "LogConfiguration": {"Level": "INFO", "S3LogDestination": destination},
            }),
        );
        body["DesiredState"] = json!("STOPPED");
        let created = create(&router, case, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must succeed, got {created:?}"
        );

        let described = describe(&router, case).await;
        let reported = described.member("LogConfiguration")["S3LogDestination"].clone();
        assert_eq!(
            reported,
            json!({
                "BucketName": BUCKET,
                "BucketOwner": "000000000000",
                "Prefix": "pipe-logs",
                "OutputFormat": expected,
            }),
            "case {case:?}: DescribePipe must report the destination with OutputFormat \
             {expected:?}, got {reported}"
        );

        // The same rule on the write that REPLACES a log configuration: the destination an
        // update installs without a format is stored with the format in force too.
        resting(&router, case).await;
        let updated = update(
            &router,
            case,
            json!({
                "RoleArn": ROLE_A,
                "LogConfiguration": {
                    "Level": "ERROR",
                    "S3LogDestination": {"BucketName": BUCKET, "BucketOwner": "000000000000"},
                },
            }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdatePipe must succeed, got {updated:?}"
        );
        let described = resting(&router, case).await;
        let reported = described.member("LogConfiguration")["S3LogDestination"].clone();
        assert_eq!(
            reported["OutputFormat"],
            json!("json"),
            "case {case:?}: an update that names no OutputFormat must store the format in \
             force, got {reported}"
        );
    }
}

/// One row of the batch-size-in-force table: the source the pipe reads, the parameters it is
/// created with, the parameters each successive update carries, and the `BatchSize` the read
/// after the last of them must report.
struct InForce {
    case: &'static str,
    source: &'static str,
    /// The `SourceParameters` the pipe is CREATED with.
    created: Value,
    /// The `SourceParameters` of each update, applied in order.
    updates: Vec<Value>,
    /// The `BatchSize` `DescribePipe` must report under the row's source parameters member,
    /// and the member it is reported under.
    member: &'static str,
    batch_size: i64,
}

/// RULE: the `BatchSize` a pipe polls its source with is the one most recently STATED for it
/// — an update whose parameters object does not restate it leaves it in force, however many
/// such updates follow, and only a request that states another moves it; a pipe no request
/// ever stated one for is polled under, and reports, the service's default.
///
/// The rows differ along what the rule generalises over: the source type (a queue, a stream
/// whose parameters carry members no update can restate), whether a size was ever configured,
/// how many updates that do not restate it follow (one, two), whether the update's object
/// carries another member at all, and whether a later update states a new size (including one
/// at the member's published minimum).
///
/// SOURCE of the bounds: `PipeSourceSqsQueueParameters$BatchSize` targets `LimitMax10000`,
/// `@range(min: 1, max: 10000)`, in `smithy-model/com-amazonaws-pipes-pipes.json`.
#[tokio::test]
async fn the_batch_size_in_force_survives_an_update_that_does_not_restate_it() {
    // The `BatchSize` a source polls with when no request ever stated one.
    let default_batch_size = service_com_amazonaws_pipes_pipes::state::DEFAULT_BATCH_SIZE as i64;

    let cases = vec![
        InForce {
            case: "queue-window-only-keeps-the-created-size",
            source: SOURCE_SQS,
            created: json!({"SqsQueueParameters": {"BatchSize": 4}}),
            updates: vec![json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 7}})],
            member: "SqsQueueParameters",
            batch_size: 4,
        },
        InForce {
            case: "queue-two-updates-that-never-restate-the-size",
            source: SOURCE_SQS,
            created: json!({"SqsQueueParameters": {"BatchSize": 6}}),
            updates: vec![
                json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 2}}),
                json!({"SqsQueueParameters": {}}),
            ],
            member: "SqsQueueParameters",
            batch_size: 6,
        },
        InForce {
            case: "queue-a-later-update-states-the-published-minimum",
            source: SOURCE_SQS,
            created: json!({"SqsQueueParameters": {"BatchSize": 6}}),
            updates: vec![
                json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 2}}),
                json!({"SqsQueueParameters": {"BatchSize": 1}}),
            ],
            member: "SqsQueueParameters",
            batch_size: 1,
        },
        InForce {
            case: "queue-no-size-ever-stated-reports-the-default",
            source: SOURCE_SQS,
            created: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 3}}),
            updates: vec![json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 7}})],
            member: "SqsQueueParameters",
            batch_size: default_batch_size,
        },
        InForce {
            case: "stream-parallelization-factor-only-keeps-the-created-size",
            source: SOURCE_KINESIS,
            created: json!({
                "KinesisStreamParameters": {"StartingPosition": "TRIM_HORIZON", "BatchSize": 1},
            }),
            updates: vec![json!({"KinesisStreamParameters": {"ParallelizationFactor": 2}})],
            member: "KinesisStreamParameters",
            batch_size: 1,
        },
        InForce {
            case: "stream-a-later-update-states-another-size",
            source: SOURCE_KINESIS,
            created: json!({
                "KinesisStreamParameters": {"StartingPosition": "TRIM_HORIZON", "BatchSize": 1},
            }),
            updates: vec![
                json!({"KinesisStreamParameters": {"ParallelizationFactor": 2}}),
                json!({"KinesisStreamParameters": {"BatchSize": 25}}),
            ],
            member: "KinesisStreamParameters",
            batch_size: 25,
        },
    ];

    for case in cases {
        let router = router();
        let name = case.case;
        let mut body = create_body(
            case.source,
            TARGET_A,
            json!({"SourceParameters": case.created.clone()}),
        );
        // STOPPED, because this table is about the configuration the writes leave behind and
        // not about what a running pipe does with it.
        body["DesiredState"] = json!("STOPPED");
        let created = create(&router, name, body).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreatePipe must succeed, got {created:?}"
        );
        resting(&router, name).await;

        for (index, sent) in case.updates.iter().enumerate() {
            let updated = update(
                &router,
                name,
                json!({"RoleArn": ROLE_A, "SourceParameters": sent}),
            )
            .await;
            assert_eq!(
                updated.status, 200,
                "case {name:?}: update {index} must succeed, got {updated:?}"
            );
            resting(&router, name).await;
        }

        let described = resting(&router, name).await;
        let reported = described.member("SourceParameters")[case.member].clone();
        assert_eq!(
            reported["BatchSize"],
            json!(case.batch_size),
            "case {name:?}: expected the BatchSize in force to be {}, got {reported}",
            case.batch_size
        );
    }
}
