// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the stateful stream slice of Kinesis Video Streams:
//! `CreateStream`, `DescribeStream`, `ListStreams`, `GetDataEndpoint`, `UpdateStream`,
//! `DeleteStream`.
//!
//! Every case drives the real request walk (route -> deserialize -> validate ->
//! handle -> serialize) through [`MultiServiceRouter::dispatch`], so a response here
//! is the same bytes a client on the socket would see.
//!
//! Where a modeled `@pattern` has to be proved, the test feeds the generated value
//! BACK IN through an input member carrying that same pattern (`StreamARN`,
//! `CurrentVersion`, `NextToken`). The boundary validator is then the oracle for the
//! pattern, instead of this file re-implementing one.
//!
//! The `UpdateStream` cases at the end of this file read the metadata they wrote back
//! through `DescribeStream`, so what they assert is the STORED record rather than the
//! update's own (empty) answer.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// A router carrying only this service, over its own engine, with request
/// authentication off so a case can send an unsigned-but-scoped request.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// The control-plane endpoint every case addresses. `GetDataEndpoint` resolves a
/// stream's media calls to a DATA host instead of this one — the plane-by-plane rule
/// `stream_data_endpoint.rs` covers.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// POST one restJson1 call and return its status and parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    path: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/json")
        // The SigV4 credential scope is what routes the request to this service and
        // names its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, parsed)
}

/// The wire error code of a failure body (`__type`), with any Smithy namespace
/// stripped.
fn error_code(body: &serde_json::Value) -> String {
    body.get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .rsplit('#')
        .next()
        .unwrap_or("")
        .to_string()
}

/// Create `name` and return its `StreamARN`, failing the test if the call did not
/// succeed.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(status, 200, "case {name:?}: CreateStream failed with {body:?}");
    body.get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN: {body:?}"))
        .to_string()
}

/// Describe `name` and return its `StreamInfo`.
async fn describe_stream(router: &MultiServiceRouter, name: &str) -> serde_json::Value {
    let (status, body) = call(
        router,
        "/describeStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: DescribeStream failed with {body:?}"
    );
    body.get("StreamInfo")
        .cloned()
        .unwrap_or_else(|| panic!("case {name:?}: DescribeStream returned no StreamInfo: {body:?}"))
}

/// Wait out [`kvs::state::STREAM_ACTIVATION_SPAN`] so the clock owes every freshly
/// created stream its move to `ACTIVE`.
pub(crate) fn wait_for_activation() {
    std::thread::sleep(kvs::state::STREAM_ACTIVATION_SPAN + Duration::from_millis(150));
}

/// Wait out [`kvs::state::STREAM_DELETION_SPAN`] so the clock owes every stream
/// marked for deletion its removal from the store.
pub(crate) fn wait_for_deletion() {
    std::thread::sleep(kvs::state::STREAM_DELETION_SPAN + Duration::from_millis(150));
}

/// The whole client script from the issue, over one store: create, read back, list,
/// get a data endpoint, delete, watch the deletion settle, and read back the absence.
#[tokio::test]
async fn a_stream_is_created_read_listed_endpointed_and_deleted() {
    let router = harness();

    let (status, body) = call(
        &router,
        "/createStream",
        serde_json::json!({
            "StreamName": "demo-stream",
            "MediaType": "video/h264",
            "DataRetentionInHours": 24
        }),
    )
    .await;
    assert_eq!(status, 200, "CreateStream: {body:?}");
    let arn = body
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .expect("CreateStream returns a StreamARN")
        .to_string();

    // The ARN segments the modeled `@pattern`
    // `^arn:[a-z\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$`
    // calls for, with the region taken from the request's credential scope.
    let fields: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(
        fields.len(),
        6,
        "StreamARN must have six colon-separated fields, got {arn:?}"
    );
    assert_eq!(fields[2], "kinesisvideo", "ARN service field: got {arn:?}");
    assert_eq!(fields[3], "us-east-1", "ARN region field: got {arn:?}");
    assert!(
        fields[4].chars().all(|c| c.is_ascii_digit()),
        "ARN account field must be digits, got {arn:?}"
    );
    let resource: Vec<&str> = fields[5].split('/').collect();
    assert_eq!(
        resource.len(),
        3,
        "ARN resource must be stream/<name>/<digits>, got {arn:?}"
    );
    assert_eq!(resource[0], "stream", "ARN resource type: got {arn:?}");
    assert_eq!(resource[1], "demo-stream", "ARN resource name: got {arn:?}");
    assert!(
        resource[2].chars().all(|c| c.is_ascii_digit()) && !resource[2].is_empty(),
        "ARN trailing segment must be digits, got {arn:?}"
    );

    wait_for_activation();

    let info = describe_stream(&router, "demo-stream").await;
    assert_eq!(
        info.get("StreamName").and_then(serde_json::Value::as_str),
        Some("demo-stream"),
        "DescribeStream reads back the created name: {info:?}"
    );
    assert_eq!(
        info.get("StreamARN").and_then(serde_json::Value::as_str),
        Some(arn.as_str()),
        "DescribeStream reads back the minted ARN: {info:?}"
    );
    assert_eq!(
        info.get("MediaType").and_then(serde_json::Value::as_str),
        Some("video/h264"),
        "DescribeStream reads back MediaType: {info:?}"
    );
    assert_eq!(
        info.get("DataRetentionInHours")
            .and_then(serde_json::Value::as_i64),
        Some(24),
        "DescribeStream reads back DataRetentionInHours: {info:?}"
    );
    assert_eq!(
        info.get("Status").and_then(serde_json::Value::as_str),
        Some("ACTIVE"),
        "a stream past its activation span is ACTIVE: {info:?}"
    );
    assert!(
        info.get("CreationTime").is_some(),
        "DescribeStream reports a CreationTime: {info:?}"
    );
    let version = info
        .get("Version")
        .and_then(serde_json::Value::as_str)
        .expect("DescribeStream reports a Version")
        .to_string();

    // Describing by the minted ARN must reach the same record. It also proves the ARN
    // satisfies `ResourceARN`'s pattern: an ARN that did not would be refused at the
    // boundary before this handler ran.
    let (status, body) = call(
        &router,
        "/describeStream",
        serde_json::json!({ "StreamARN": arn }),
    )
    .await;
    assert_eq!(status, 200, "DescribeStream by ARN: {body:?}");
    assert_eq!(
        body.get("StreamInfo"),
        Some(&info),
        "name and ARN must resolve to the same record: {body:?}"
    );

    let (status, body) = call(&router, "/listStreams", serde_json::json!({})).await;
    assert_eq!(status, 200, "ListStreams: {body:?}");
    let listed = body
        .get("StreamInfoList")
        .and_then(serde_json::Value::as_array)
        .expect("ListStreams returns StreamInfoList");
    assert_eq!(listed, &vec![info.clone()], "ListStreams: {body:?}");
    assert!(
        body.get("NextToken")
            .is_some_and(serde_json::Value::is_null),
        "the last page carries the NextToken member as null: {body:?}"
    );

    let (status, body) = call(
        &router,
        "/getDataEndpoint",
        serde_json::json!({ "StreamName": "demo-stream", "APIName": "PUT_MEDIA" }),
    )
    .await;
    assert_eq!(status, 200, "GetDataEndpoint: {body:?}");
    assert_ne!(
        body.get("DataEndpoint").and_then(serde_json::Value::as_str),
        Some(format!("https://{ENDPOINT_HOST}").as_str()),
        "the data endpoint is the stream's ingest plane, not the control plane the call \
         was made to: {body:?}"
    );

    let (status, body) = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": arn, "CurrentVersion": version }),
    )
    .await;
    assert_eq!(status, 200, "DeleteStream with the current version: {body:?}");

    // The delete MARKED the stream for deletion: it is still describable, with every
    // member carried over unchanged and only the status moved.
    let deleting = describe_stream(&router, "demo-stream").await;
    let mut expected = info.clone();
    expected["Status"] = serde_json::json!("DELETING");
    assert_eq!(
        deleting, expected,
        "a stream marked for deletion keeps its record with Status DELETING: \
         expected {expected:?}, got {deleting:?}"
    );

    let (status, body) = call(&router, "/listStreams", serde_json::json!({})).await;
    assert_eq!(status, 200, "ListStreams inside the deletion span: {body:?}");
    assert_eq!(
        body.get("StreamInfoList")
            .and_then(serde_json::Value::as_array),
        Some(&vec![deleting.clone()]),
        "ListStreams reports the same record DescribeStream does: {body:?}"
    );

    wait_for_deletion();

    let (status, body) = call(
        &router,
        "/describeStream",
        serde_json::json!({ "StreamName": "demo-stream" }),
    )
    .await;
    assert_eq!(
        status, 404,
        "DescribeStream once the deletion fell due: {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "DescribeStream once the deletion fell due: {body:?}"
    );

    let (status, body) = call(&router, "/listStreams", serde_json::json!({})).await;
    assert_eq!(status, 200, "ListStreams after the deletion span: {body:?}");
    assert_eq!(
        body.get("StreamInfoList")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(0),
        "ListStreams must not report a removed stream: {body:?}"
    );
}

/// Every member `CreateStream` accepts is persisted and read back unchanged, and the
/// members it does not receive take their documented defaults. The rows differ along
/// what the rule generalises over: which optional members are present, and the value,
/// form and size of each.
#[tokio::test]
async fn describe_stream_reads_back_exactly_what_create_stream_persisted() {
    /// `KmsKeyId` docs: "If no key ID is specified, the default, Kinesis
    /// Video-managed key (aws/kinesisvideo) is used."
    const DEFAULT_KEY: &str = "arn:aws:kms:us-east-1:000000000000:alias/aws/kinesisvideo";

    let cases: Vec<(&str, serde_json::Value, serde_json::Value)> = vec![
        (
            "only the required name",
            serde_json::json!({ "StreamName": "bare" }),
            // `DataRetentionInHours`: "The default value is 0".
            serde_json::json!({
                "DeviceName": null, "MediaType": null,
                "KmsKeyId": DEFAULT_KEY, "DataRetentionInHours": 0
            }),
        ),
        (
            "device name and a single media type",
            serde_json::json!({
                "StreamName": "cam.1", "DeviceName": "device_01", "MediaType": "video/h264"
            }),
            serde_json::json!({
                "DeviceName": "device_01", "MediaType": "video/h264",
                "KmsKeyId": DEFAULT_KEY, "DataRetentionInHours": 0
            }),
        ),
        (
            "a multi-part media type and a caller-chosen key",
            serde_json::json!({
                "StreamName": "cam-2", "MediaType": "video/h264,audio/aac",
                "KmsKeyId": "arn:aws:kms:us-east-1:000000000000:key/abcd-1234",
                "DataRetentionInHours": 1
            }),
            serde_json::json!({
                "DeviceName": null, "MediaType": "video/h264,audio/aac",
                "KmsKeyId": "arn:aws:kms:us-east-1:000000000000:key/abcd-1234",
                "DataRetentionInHours": 1
            }),
        ),
        (
            "retention at its modeled minimum, with tags",
            serde_json::json!({
                "StreamName": "zero_retention", "DataRetentionInHours": 0,
                "Tags": { "env": "test", "owner": "" }
            }),
            serde_json::json!({
                "DeviceName": null, "MediaType": null,
                "KmsKeyId": DEFAULT_KEY, "DataRetentionInHours": 0
            }),
        ),
        (
            "a large retention and a storage configuration",
            serde_json::json!({
                "StreamName": "warm-tier", "DataRetentionInHours": 87_600,
                "StreamStorageConfiguration": { "DefaultStorageTier": "WARM" }
            }),
            serde_json::json!({
                "DeviceName": null, "MediaType": null,
                "KmsKeyId": DEFAULT_KEY, "DataRetentionInHours": 87_600
            }),
        ),
    ];

    let router = harness();
    for (case, request, expected) in cases {
        let name = request
            .get("StreamName")
            .and_then(serde_json::Value::as_str)
            .expect("each row names a stream")
            .to_string();

        let (status, body) = call(&router, "/createStream", request.clone()).await;
        assert_eq!(status, 200, "case {case:?}: CreateStream gave {body:?}");

        let info = describe_stream(&router, &name).await;
        for (member, want) in expected.as_object().expect("expected is an object") {
            let got = info.get(member).unwrap_or(&serde_json::Value::Null);
            assert_eq!(
                got, want,
                "case {case:?}: {member} expected {want:?}, got {got:?}"
            );
        }
        assert_eq!(
            info.get("StreamName").and_then(serde_json::Value::as_str),
            Some(name.as_str()),
            "case {case:?}: StreamName round-trip, got {info:?}"
        );
    }
}

/// `CreateStream` refuses a name the modeled `@length`/`@pattern` on `StreamName`
/// excludes, with the service's own `InvalidArgumentException`; it accepts every name
/// inside them. Both published length bounds are covered, plus one past each.
#[tokio::test]
async fn create_stream_enforces_the_modeled_stream_name_constraint() {
    let at_min = "a".to_string();
    let at_max = "n".repeat(256);
    let past_max = "n".repeat(257);

    let cases: Vec<(&str, &str, u16)> = vec![
        ("the length minimum, 1 character", at_min.as_str(), 200),
        ("every allowed character class", "Stream_name.9-x", 200),
        ("the length maximum, 256 characters", at_max.as_str(), 200),
        ("one past the length minimum, empty", "", 400),
        ("one past the length maximum, 257", past_max.as_str(), 400),
        ("a space, outside the pattern", "bad name", 400),
        ("a slash, outside the pattern", "bad/name", 400),
    ];

    let router = harness();
    for (case, name, expected_status) in cases {
        let (status, body) = call(
            &router,
            "/createStream",
            serde_json::json!({ "StreamName": name }),
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                error_code(&body),
                "InvalidArgumentException",
                "case {case:?}: expected InvalidArgumentException, got {body:?}"
            );
        }
    }
}

/// A stream name is unique per account and region, so a second create under a name
/// already in the store is refused and leaves the stored record untouched.
#[tokio::test]
async fn a_duplicate_stream_name_is_refused_as_resource_in_use() {
    let router = harness();
    let arn = create_stream(&router, "taken").await;

    for case in ["identical request", "different optional members"] {
        let request = if case == "identical request" {
            serde_json::json!({ "StreamName": "taken" })
        } else {
            serde_json::json!({ "StreamName": "taken", "MediaType": "video/h265" })
        };
        let (status, body) = call(&router, "/createStream", request).await;
        assert_eq!(status, 400, "case {case:?}: got {body:?}");
        assert_eq!(
            error_code(&body),
            "ResourceInUseException",
            "case {case:?}: got {body:?}"
        );
    }

    let info = describe_stream(&router, "taken").await;
    assert_eq!(
        info.get("StreamARN").and_then(serde_json::Value::as_str),
        Some(arn.as_str()),
        "a refused duplicate must not replace the stored record: {info:?}"
    );
    assert_eq!(
        info.get("MediaType").unwrap_or(&serde_json::Value::Null),
        &serde_json::Value::Null,
        "a refused duplicate must not alter the stored record: {info:?}"
    );
}

/// How a reader states an identifier it cannot resolve: a pair that does not name
/// EXACTLY one identifier — neither, or both, even two that agree — is a bad argument
/// (400), a well-formed identifier for no stored stream is a missing resource (404).
/// Asserted for both readers that take the pair.
#[tokio::test]
async fn an_unresolvable_identifier_is_stated_the_same_by_every_reader() {
    let router = harness();
    let arn = create_stream(&router, "present").await;
    let other_arn = create_stream(&router, "other").await;

    let cases: Vec<(&str, serde_json::Value, u16, &str)> = vec![
        (
            "neither identifier",
            serde_json::json!({}),
            400,
            "InvalidArgumentException",
        ),
        (
            "a name that is not in the store",
            serde_json::json!({ "StreamName": "no-such-stream" }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an ARN that is not in the store",
            serde_json::json!({
                "StreamARN": "arn:aws:kinesisvideo:us-east-1:000000000000:stream/ghost/1"
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a name and an ARN naming different streams",
            serde_json::json!({ "StreamName": "present", "StreamARN": other_arn }),
            400,
            "InvalidArgumentException",
        ),
        (
            "a name and its own ARN",
            serde_json::json!({ "StreamName": "present", "StreamARN": arn }),
            400,
            "InvalidArgumentException",
        ),
    ];

    for (case, mut identifier, expected_status, expected_code) in cases {
        let (status, body) = call(&router, "/describeStream", identifier.clone()).await;
        assert_eq!(
            status, expected_status,
            "case {case:?} on DescribeStream: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if !expected_code.is_empty() {
            assert_eq!(
                error_code(&body),
                expected_code,
                "case {case:?} on DescribeStream: got {body:?}"
            );
        }

        // `GetDataEndpoint` takes the same pair and must state the same verdict.
        identifier
            .as_object_mut()
            .expect("each row is an object")
            .insert("APIName".to_string(), serde_json::json!("GET_MEDIA"));
        let (status, body) = call(&router, "/getDataEndpoint", identifier).await;
        assert_eq!(
            status, expected_status,
            "case {case:?} on GetDataEndpoint: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if !expected_code.is_empty() {
            assert_eq!(
                error_code(&body),
                expected_code,
                "case {case:?} on GetDataEndpoint: got {body:?}"
            );
        }
    }
}

/// `GetDataEndpoint` answers for every `APIName` the model publishes, and refuses one
/// it does not. The catalog is the model's own
/// [`kvs::ops::types::A_P_I_NAME_VALUES`], so a model change cannot leave a value
/// untested.
#[tokio::test]
async fn get_data_endpoint_serves_every_modeled_api_name() {
    let router = harness();
    create_stream(&router, "endpointed").await;

    assert!(
        kvs::ops::types::A_P_I_NAME_VALUES.len() >= 8,
        "the model should publish the full APIName set, got {:?}",
        kvs::ops::types::A_P_I_NAME_VALUES
    );

    for api_name in kvs::ops::types::A_P_I_NAME_VALUES {
        let (status, body) = call(
            &router,
            "/getDataEndpoint",
            serde_json::json!({ "StreamName": "endpointed", "APIName": api_name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {api_name:?}: expected HTTP 200, got {status} with {body:?}"
        );
        assert_ne!(
            body.get("DataEndpoint").and_then(serde_json::Value::as_str),
            Some(format!("https://{ENDPOINT_HOST}").as_str()),
            "case {api_name:?}: the data endpoint must not be the control-plane one: \
             {body:?}"
        );
    }

    for case in ["NOT_AN_API", "put_media", ""] {
        let (status, body) = call(
            &router,
            "/getDataEndpoint",
            serde_json::json!({ "StreamName": "endpointed", "APIName": case }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            // Refused at the boundary, which the stream stack states as the generic
            // validation refusal (this crate's `service::refusal_envelope`).
            "ValidationException",
            "case {case:?}: got {body:?}"
        );
    }

    let (status, body) = call(
        &router,
        "/getDataEndpoint",
        serde_json::json!({ "StreamName": "endpointed" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an absent required APIName must be refused, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "an absent required APIName: got {body:?}"
    );
}

/// `MaxResults` is a real page bound: draining the pages yields every stream exactly
/// once, in sorted name order, with a `NextToken` on every page but the last. The
/// rows vary the page size against the store size, including the published bounds of
/// `MaxResults` (1 and 10000).
#[tokio::test]
async fn list_streams_honours_max_results_as_a_page_bound() {
    let cases: Vec<(&str, usize, i64)> = vec![
        ("one stream, page of 1", 1, 1),
        ("five streams, page of 1 (the modeled minimum)", 5, 1),
        ("five streams, page of 2", 5, 2),
        ("five streams, page of 5 (exactly the store)", 5, 5),
        ("five streams, page of 6 (larger than the store)", 5, 6),
        ("nine streams, page of 4", 9, 4),
        ("three streams, page of 10000 (the modeled maximum)", 3, 10_000),
    ];

    for (case, total, max_results) in cases {
        let router = harness();
        let mut expected = Vec::new();
        for index in 0..total {
            let name = format!("s-{index:02}");
            create_stream(&router, &name).await;
            expected.push(name);
        }
        expected.sort();

        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut request = serde_json::json!({ "MaxResults": max_results });
            if let Some(token) = token.as_deref() {
                request
                    .as_object_mut()
                    .expect("the request is an object")
                    .insert("NextToken".to_string(), serde_json::json!(token));
            }
            let (status, body) = call(&router, "/listStreams", request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListStreams page {pages} gave {body:?}"
            );
            let page = body
                .get("StreamInfoList")
                .and_then(serde_json::Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no StreamInfoList in {body:?}"));
            let page_size = usize::try_from(max_results).unwrap_or(usize::MAX);
            let remaining = expected.len() - seen.len();
            assert_eq!(
                page.len(),
                remaining.min(page_size),
                "case {case:?}: page {pages} size, got {body:?}"
            );
            for info in page {
                seen.push(
                    info.get("StreamName")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_else(|| panic!("case {case:?}: no StreamName in {info:?}"))
                        .to_string(),
                );
            }
            pages += 1;
            // Feeding the token straight back in also proves it satisfies
            // `NextToken`'s `^[a-zA-Z0-9+/=]*$` pattern: one that did not would be
            // refused at the boundary.
            token = body
                .get("NextToken")
                .and_then(serde_json::Value::as_str)
                .map(ToString::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                pages <= expected.len() + 1,
                "case {case:?}: pagination did not terminate after {pages} pages"
            );
        }

        assert_eq!(
            seen, expected,
            "case {case:?}: draining every page must yield each stream once, in name order"
        );
        assert_eq!(
            seen.iter().collect::<BTreeSet<_>>().len(),
            seen.len(),
            "case {case:?}: a stream was reported on two pages: {seen:?}"
        );
    }
}

/// `MaxResults` outside its modeled `@range` 1..10000 is refused rather than clamped.
#[tokio::test]
async fn list_streams_refuses_a_max_results_outside_its_modeled_range() {
    let router = harness();
    create_stream(&router, "any").await;

    for (case, max_results, expected_status) in [
        ("the range minimum", 1, 200),
        ("the range maximum", 10_000, 200),
        ("one past the minimum", 0, 400),
        ("one past the maximum", 10_001, 400),
    ] {
        let (status, body) = call(
            &router,
            "/listStreams",
            serde_json::json!({ "MaxResults": max_results }),
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case:?} ({max_results}): expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                error_code(&body),
                "InvalidArgumentException",
                "case {case:?}: got {body:?}"
            );
        }
    }
}

/// `StreamNameCondition` is a server-side filter: BEGINS_WITH on `ComparisonValue`
/// selects exactly the stored names with that prefix, and it composes with the page
/// bound.
#[tokio::test]
async fn list_streams_applies_stream_name_condition_server_side() {
    let router = harness();
    for name in [
        "alpha-one",
        "alpha-two",
        "alpha.three",
        "beta-one",
        "gamma_1",
    ] {
        create_stream(&router, name).await;
    }

    let cases: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "a prefix shared by several names",
            "alpha",
            vec!["alpha-one", "alpha-two", "alpha.three"],
        ),
        ("a longer prefix narrowing it", "alpha-", vec!["alpha-one", "alpha-two"]),
        ("a prefix matching one name", "beta", vec!["beta-one"]),
        ("a whole name as the prefix", "gamma_1", vec!["gamma_1"]),
        ("a prefix matching nothing", "delta", vec![]),
        (
            "a one-character prefix",
            "a",
            vec!["alpha-one", "alpha-two", "alpha.three"],
        ),
    ];

    for (case, prefix, want) in cases {
        let mut expected: Vec<String> = want.iter().map(ToString::to_string).collect();
        expected.sort();

        let (status, body) = call(
            &router,
            "/listStreams",
            serde_json::json!({
                "StreamNameCondition": {
                    "ComparisonOperator": "BEGINS_WITH",
                    "ComparisonValue": prefix
                }
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: got {body:?}");
        let got: Vec<String> = body
            .get("StreamInfoList")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no StreamInfoList in {body:?}"))
            .iter()
            .filter_map(|info| info.get("StreamName").and_then(serde_json::Value::as_str))
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            got, expected,
            "case {case:?}: expected {expected:?}, got {got:?}"
        );

        // The filter is applied before the page bound, not after it.
        let (status, body) = call(
            &router,
            "/listStreams",
            serde_json::json!({
                "MaxResults": 1,
                "StreamNameCondition": {
                    "ComparisonOperator": "BEGINS_WITH",
                    "ComparisonValue": prefix
                }
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?} with MaxResults=1: got {body:?}");
        let first_page = body
            .get("StreamInfoList")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no StreamInfoList in {body:?}"));
        assert_eq!(
            first_page.len(),
            expected.len().min(1),
            "case {case:?} with MaxResults=1: got {body:?}"
        );
        // A resume token is minted only while matches remain; on the last page the
        // member still reaches the wire, as JSON `null`.
        assert_eq!(
            body.get("NextToken")
                .is_some_and(|token| !token.is_null()),
            expected.len() > 1,
            "case {case:?}: NextToken carries a token only while matches remain, got {body:?}"
        );
    }

    // A condition with no value to compare against cannot be evaluated.
    let (status, body) = call(
        &router,
        "/listStreams",
        serde_json::json!({ "StreamNameCondition": { "ComparisonOperator": "BEGINS_WITH" } }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a condition with no ComparisonValue must be refused, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidArgumentException",
        "a condition with no ComparisonValue: got {body:?}"
    );
}

/// A `NextToken` this listing never issued is refused rather than silently treated as
/// a resume point; the modeled empty token means "from the beginning", and a token
/// this listing did mint resumes where it left off.
#[tokio::test]
async fn list_streams_states_its_verdict_on_a_next_token() {
    let router = harness();
    for name in ["t-1", "t-2"] {
        create_stream(&router, name).await;
    }

    // A token this listing minted is honoured: it resumes after the page it ended.
    let (status, body) = call(
        &router,
        "/listStreams",
        serde_json::json!({ "MaxResults": 1 }),
    )
    .await;
    assert_eq!(status, 200, "the first page: got {body:?}");
    let issued = body
        .get("NextToken")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("the first page carries a NextToken: {body:?}"))
        .to_string();
    let (status, body) = call(
        &router,
        "/listStreams",
        serde_json::json!({ "NextToken": issued }),
    )
    .await;
    assert_eq!(status, 200, "a token this listing minted: got {body:?}");
    assert_eq!(
        body.get("StreamInfoList")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1),
        "a token this listing minted resumes after its page: got {body:?}"
    );

    // Everything else: the empty token is the modeled "from the beginning", and a
    // token this listing did not mint is refused — including one that merely happens
    // to be base64, and one carrying another listing's marker.
    for (case, token, expected_status, expected_len) in [
        ("the modeled empty token", "", 200, 2),
        // base64 of "t-1", i.e. a bare stream name with no marker.
        ("base64 this listing never minted", "dC0x", 400, 0),
        // base64 of "other/v1/t-1": a marker that is not this listing's.
        ("another listing's marker", "b3RoZXIvdjEvdC0x", 400, 0),
        ("a token that is not base64", "a", 400, 0),
    ] {
        let (status, body) = call(
            &router,
            "/listStreams",
            serde_json::json!({ "NextToken": token }),
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if expected_status == 200 {
            assert_eq!(
                body.get("StreamInfoList")
                    .and_then(serde_json::Value::as_array)
                    .map(Vec::len),
                Some(expected_len),
                "case {case:?}: got {body:?}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "InvalidArgumentException",
                "case {case:?}: got {body:?}"
            );
        }
    }
}

/// The hub device the edge configurations of
/// [`every_paginated_listing_mints_and_reads_tokens_under_its_own_marker`] name, in the
/// one form `HubDeviceArn`'s modeled `@pattern`
/// `^arn:[a-z\d-]+:iot:[a-z0-9-]+:[0-9]+:thing/[a-zA-Z0-9_.-]+$` accepts — so the
/// boundary validator is the oracle for the pattern rather than this file.
const PAGE_TOKEN_HUB_DEVICE_ARN: &str = "arn:aws:iot:us-east-1:000000000000:thing/pt-hub";

/// The secret those same edge configurations record from, in the one form
/// `MediaUriSecretArn`'s modeled Secrets Manager pattern accepts.
const PAGE_TOKEN_MEDIA_URI_SECRET_ARN: &str =
    "arn:aws:secretsmanager:us-east-1:000000000000:secret:page-token";

/// `request` with its `NextToken` set to `token`.
fn with_next_token(request: &serde_json::Value, token: &str) -> serde_json::Value {
    let mut request = request.clone();
    request
        .as_object_mut()
        .expect("the request is an object")
        .insert("NextToken".to_string(), serde_json::json!(token));
    request
}

/// The `key_member` of every item of the page `list_member` carries, in the order the
/// listing returned them. An absent or null list is an empty page.
fn page_keys(body: &serde_json::Value, list_member: &str, key_member: &str) -> Vec<String> {
    body.get(list_member)
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get(key_member).and_then(serde_json::Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The `Message` of a failure body, which is part of the refusal a caller reads.
fn message(body: &serde_json::Value) -> String {
    body.get("Message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// One page of `path` bounded to a single item, as (the token it minted, the keys it
/// carried).
async fn mint_page_token(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    request: &serde_json::Value,
    list_member: &str,
    key_member: &str,
) -> (String, Vec<String>) {
    let mut bounded = request.clone();
    bounded
        .as_object_mut()
        .expect("the request is an object")
        .insert("MaxResults".to_string(), serde_json::json!(1));
    let (status, body) = call(router, path, bounded).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first page gave {status} with {body:?}"
    );
    let keys = page_keys(&body, list_member, key_member);
    assert_eq!(
        keys.len(),
        1,
        "case {case:?}: a page bounded to one item carries one, got {body:?}"
    );
    let token = body
        .get("NextToken")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a truncated page carries a NextToken, got {body:?}")
        })
        .to_string();
    (token, keys)
}

/// One paginated listing of this service, as the page-token case below drives it.
struct Listing {
    /// How a failure names this listing.
    case: &'static str,
    /// The request path the listing is called at.
    path: &'static str,
    /// The request as sent, carrying no token.
    request: serde_json::Value,
    /// The output member the page arrives in.
    list_member: &'static str,
    /// The item member carrying an item's resume key.
    key_member: &'static str,
    /// Every resume key the listing reports from the beginning, in order.
    keys: Vec<&'static str>,
    /// The token this listing minted, where it can truncate a page at all.
    minted: Option<String>,
}

/// RULE: every paginated listing of this service mints its `NextToken` as the base64 of a
/// marker of its OWN followed by the key of the last item the page carried, and reads a
/// token back only under that same marker — so a token resumes the listing that minted it
/// and is refused, as an invalid argument, by every other listing; the modeled empty token
/// is "from the beginning" everywhere.
///
/// The rows are the four listings this service paginates (the streams, the signaling
/// channels, the edge-agent configurations and a stream's mapped resources), each fed
/// every OTHER listing's freshly minted token. The stream listing and the edge-agent
/// listing resume on the SAME key here, so what separates their tokens is the marker
/// rather than the resume key.
#[tokio::test]
async fn every_paginated_listing_mints_and_reads_tokens_under_its_own_marker() {
    let router = harness();

    // Two streams that retain data, so each can carry an edge configuration, and two
    // signaling channels: every listing that can truncate then has a second page.
    for name in ["pt-alpha", "pt-bravo"] {
        let (status, body) = call(
            &router,
            "/createStream",
            serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateStream gave {status} with {body:?}"
        );
    }
    for name in ["pt-channel-alpha", "pt-channel-bravo"] {
        let (status, body) = call(
            &router,
            "/createSignalingChannel",
            serde_json::json!({ "ChannelName": name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateSignalingChannel gave {status} with {body:?}"
        );
    }
    // An edge-configuration submission is served on an ACTIVE stream only, so each
    // stream is waited on by CONDITION rather than by a stretch of the clock.
    for name in ["pt-alpha", "pt-bravo"] {
        crate::stream_configuration::poll_until_active(&router, name).await;
        let (status, body) = call(
            &router,
            "/startEdgeConfigurationUpdate",
            serde_json::json!({
                "StreamName": name,
                "EdgeConfig": {
                    "HubDeviceArn": PAGE_TOKEN_HUB_DEVICE_ARN,
                    "RecorderConfig": {
                        "MediaSourceConfig": {
                            "MediaUriSecretArn": PAGE_TOKEN_MEDIA_URI_SECRET_ARN,
                            "MediaUriType": "RTSP_URI"
                        }
                    }
                }
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: StartEdgeConfigurationUpdate gave {status} with {body:?}"
        );
    }

    let streams_request = serde_json::json!({});
    let channels_request = serde_json::json!({});
    let edge_request = serde_json::json!({ "HubDeviceArn": PAGE_TOKEN_HUB_DEVICE_ARN });
    // A stream carries at most one mapped resource and the modeled list holds at most one
    // item, so this listing is never truncated and mints no token of its own: what it has
    // to get right is reading one back.
    let mapped_request = serde_json::json!({ "StreamName": "pt-alpha" });

    let (streams_token, streams_first) = mint_page_token(
        &router,
        "the stream listing",
        "/listStreams",
        &streams_request,
        "StreamInfoList",
        "StreamName",
    )
    .await;
    let (channels_token, channels_first) = mint_page_token(
        &router,
        "the signaling-channel listing",
        "/listSignalingChannels",
        &channels_request,
        "ChannelInfoList",
        "ChannelName",
    )
    .await;
    let (edge_token, edge_first) = mint_page_token(
        &router,
        "the edge-agent listing",
        "/listEdgeAgentConfigurations",
        &edge_request,
        "EdgeConfigs",
        "StreamName",
    )
    .await;

    // The stream listing and the edge-agent listing both stopped after `pt-alpha`, so
    // their tokens carry the same resume key: telling those two tokens apart is what the
    // marker, and only the marker, is there for.
    assert_eq!(
        (streams_first.as_slice(), edge_first.as_slice()),
        (
            ["pt-alpha".to_string()].as_slice(),
            ["pt-alpha".to_string()].as_slice()
        ),
        "the two listings must stop on the same resume key for this case to mean \
         anything, got {streams_first:?} and {edge_first:?}"
    );
    assert_ne!(
        streams_token, edge_token,
        "two listings resuming on one key must still mint different tokens, got \
         {streams_token:?} for both"
    );
    assert_eq!(
        channels_first,
        vec!["pt-channel-alpha".to_string()],
        "the signaling-channel listing stops on its own first key, got {channels_first:?}"
    );

    let listings: Vec<Listing> = vec![
        Listing {
            case: "the stream listing",
            path: "/listStreams",
            request: streams_request,
            list_member: "StreamInfoList",
            key_member: "StreamName",
            keys: vec!["pt-alpha", "pt-bravo"],
            minted: Some(streams_token),
        },
        Listing {
            case: "the signaling-channel listing",
            path: "/listSignalingChannels",
            request: channels_request,
            list_member: "ChannelInfoList",
            key_member: "ChannelName",
            keys: vec!["pt-channel-alpha", "pt-channel-bravo"],
            minted: Some(channels_token),
        },
        Listing {
            case: "the edge-agent listing",
            path: "/listEdgeAgentConfigurations",
            request: edge_request,
            list_member: "EdgeConfigs",
            key_member: "StreamName",
            keys: vec!["pt-alpha", "pt-bravo"],
            minted: Some(edge_token),
        },
        Listing {
            case: "the mapped-resource listing",
            path: "/describeMappedResourceConfiguration",
            request: mapped_request,
            list_member: "MappedResourceConfigurationList",
            key_member: "ARN",
            keys: vec![],
            minted: None,
        },
    ];

    for listing in &listings {
        let Listing {
            case,
            path,
            request,
            list_member,
            key_member,
            keys,
            minted,
        } = listing;
        // The modeled empty token is the start of the chain, on every listing.
        let (status, body) = call(&router, path, with_next_token(request, "")).await;
        assert_eq!(
            status, 200,
            "case {case:?}, the modeled empty token: got {status} with {body:?}"
        );
        assert_eq!(
            page_keys(&body, list_member, key_member),
            *keys,
            "case {case:?}, the modeled empty token: expected the listing from the \
             beginning, got {body:?}"
        );

        // A token this listing minted resumes it after the page that minted it.
        if let Some(token) = minted {
            let (status, body) = call(&router, path, with_next_token(request, token)).await;
            assert_eq!(
                status, 200,
                "case {case:?}, its own token: got {status} with {body:?}"
            );
            assert_eq!(
                page_keys(&body, list_member, key_member),
                keys[1..].to_vec(),
                "case {case:?}, its own token: expected the keys after the first page, \
                 got {body:?}"
            );
            assert!(
                body.get("NextToken")
                    .is_some_and(serde_json::Value::is_null),
                "case {case:?}, its own token: the drained listing carries no further \
                 token, got {body:?}"
            );
        }

        // A token another listing minted is no resume point here, whatever key it
        // carries: it is refused as an invalid argument.
        for other in &listings {
            let other_case = other.case;
            if other_case == *case {
                continue;
            }
            let Some(other_token) = other.minted.as_deref() else {
                continue;
            };
            let (status, body) = call(&router, path, with_next_token(request, other_token)).await;
            assert_eq!(
                status, 400,
                "case {case:?} fed {other_case:?}'s token: expected HTTP 400, got {status} \
                 with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidArgumentException",
                "case {case:?} fed {other_case:?}'s token: got {body:?}"
            );
            assert_eq!(
                message(&body),
                "The NextToken provided is not valid.",
                "case {case:?} fed {other_case:?}'s token: got {body:?}"
            );
        }
    }
}

/// `CurrentVersion` is an optimistic-concurrency check: a version that is not the
/// stored one refuses the delete and leaves the stream untouched; the stored one (or
/// no version at all) marks it for deletion.
#[tokio::test]
async fn delete_stream_checks_current_version_before_marking_the_record() {
    let router = harness();

    // A version that is not the stored one, in several shapes: all inside
    // `Version`'s modeled `@length` 1..64 and `^[a-zA-Z0-9]+$` pattern.
    let long_version = "z".repeat(64);
    let cases = ["bogus1", "A", long_version.as_str()];

    // One stream per row, so no row meets a record another row marked for deletion,
    // and all of them are created before the single wait for the activation span: the
    // version guard is only reached by a stream whose status allows a delete at all.
    let mut rows: Vec<(&str, String, String)> = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let name = format!("guarded-{index}");
        let arn = create_stream(&router, &name).await;
        rows.push((case, name, arn));
    }
    wait_for_activation();

    for (case, name, arn) in &rows {
        let (status, body) = call(
            &router,
            "/deleteStream",
            serde_json::json!({ "StreamARN": arn, "CurrentVersion": case }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "VersionMismatchException",
            "case {case:?}: got {body:?}"
        );

        let info = describe_stream(&router, name).await;
        assert_eq!(
            info.get("StreamARN").and_then(serde_json::Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: a refused delete must leave the stream intact, got {info:?}"
        );
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("ACTIVE"),
            "case {case:?}: a refused delete must not mark the stream, got {info:?}"
        );

        // The stored version does mark it for deletion. Passing it back in also proves
        // it satisfies `Version`'s pattern: one that did not would be refused at the
        // boundary.
        let stored = info
            .get("Version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no Version in {info:?}"))
            .to_string();
        assert_ne!(
            &stored, case,
            "case {case:?}: the row must differ from the stored version"
        );
        let (status, body) = call(
            &router,
            "/deleteStream",
            serde_json::json!({ "StreamARN": arn, "CurrentVersion": stored }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored version must delete, got {status} with {body:?}"
        );
        let info = describe_stream(&router, name).await;
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("DELETING"),
            "case {case:?}: an accepted delete marks the stream DELETING, got {info:?}"
        );
    }

    // No `CurrentVersion` at all: an unconditional delete.
    let arn = create_stream(&router, "unguarded").await;
    wait_for_activation();
    let (status, body) = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": arn }),
    )
    .await;
    assert_eq!(status, 200, "an unconditional delete: got {body:?}");

    // A stream already marked for deletion is present but not ACTIVE, so a second
    // delete is refused as in use rather than as absent.
    let (status, body) = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": arn }),
    )
    .await;
    assert_eq!(
        status, 400,
        "deleting a stream that is already DELETING: got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceInUseException",
        "deleting a stream that is already DELETING: got {body:?}"
    );

    // Once the deletion has fallen due, the same ARN resolves to nothing at all, and
    // THAT is the missing-resource refusal.
    wait_for_deletion();
    let (status, body) = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": arn }),
    )
    .await;
    assert_eq!(status, 404, "deleting a removed stream: got {body:?}");
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "deleting a removed stream: got {body:?}"
    );
}

/// `CreateStream` is documented as asynchronous, so the stream is returned in the
/// non-terminal `CREATING` status and the clock owes it `ACTIVE` after
/// [`kvs::state::STREAM_ACTIVATION_SPAN`]. A caller reading immediately sees the
/// transient status; one reading after the span sees `ACTIVE`, through either reader.
#[tokio::test]
async fn a_created_stream_reports_creating_until_the_clock_owes_it_active() {
    let router = harness();
    for name in ["async-1", "async-2"] {
        create_stream(&router, name).await;

        let info = describe_stream(&router, name).await;
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("CREATING"),
            "case {name:?}: a stream read inside its activation span is CREATING: {info:?}"
        );
    }

    let (status, body) = call(&router, "/listStreams", serde_json::json!({})).await;
    assert_eq!(status, 200, "ListStreams inside the span: {body:?}");
    for info in body
        .get("StreamInfoList")
        .and_then(serde_json::Value::as_array)
        .expect("ListStreams returns StreamInfoList")
    {
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("CREATING"),
            "ListStreams reports the same status DescribeStream does: {info:?}"
        );
    }

    wait_for_activation();

    for name in ["async-1", "async-2"] {
        let info = describe_stream(&router, name).await;
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("ACTIVE"),
            "case {name:?}: a stream past its activation span is ACTIVE: {info:?}"
        );
    }

    let (status, body) = call(&router, "/listStreams", serde_json::json!({})).await;
    assert_eq!(status, 200, "ListStreams after the span: {body:?}");
    for info in body
        .get("StreamInfoList")
        .and_then(serde_json::Value::as_array)
        .expect("ListStreams returns StreamInfoList")
    {
        assert_eq!(
            info.get("Status").and_then(serde_json::Value::as_str),
            Some("ACTIVE"),
            "ListStreams reports the same status DescribeStream does: {info:?}"
        );
    }
}

/// The stream index carries the emulator's own ceiling
/// ([`kvs::state::MAX_STREAMS`]): a create past it is refused with the error the
/// model declares for exactly this case, the store keeps exactly the accepted
/// streams, and a delete frees a slot again.
#[tokio::test]
async fn create_stream_refuses_a_create_past_the_stream_ceiling() {
    let router = harness();

    // Fill to the ceiling. Every create is a real HTTP call, so the count the
    // ceiling is checked against is the one the store actually holds.
    for index in 0..kvs::state::MAX_STREAMS {
        create_stream(&router, &format!("bound-{index:06}")).await;
    }

    // One past it, in several name shapes — the refusal is about the COUNT, not
    // about the name.
    for case in ["bound-overflow", "b", &"n".repeat(256)] {
        let (status, body) = call(
            &router,
            "/createStream",
            serde_json::json!({ "StreamName": case }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 past the ceiling, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "AccountStreamLimitExceededException",
            "case {case:?}: got {body:?}"
        );

        // A refused create persisted nothing.
        let (status, body) = call(
            &router,
            "/describeStream",
            serde_json::json!({ "StreamName": case }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must store no record, got {status} with {body:?}"
        );
    }

    // The store holds exactly the accepted streams: `MaxResults` is above the
    // ceiling, so one page is the whole index.
    let (status, body) = call(
        &router,
        "/listStreams",
        serde_json::json!({ "MaxResults": 10_000 }),
    )
    .await;
    assert_eq!(status, 200, "ListStreams at the ceiling: {body:?}");
    let listed = body
        .get("StreamInfoList")
        .and_then(serde_json::Value::as_array)
        .expect("ListStreams returns StreamInfoList")
        .len();
    assert_eq!(
        listed,
        kvs::state::MAX_STREAMS,
        "the store must hold exactly the accepted streams, got {listed}"
    );

    // Deleting one frees exactly one slot: the record is marked for deletion and the
    // slot comes back when its removal falls due, after which the next create
    // succeeds and the one after it is refused again. Only an `ACTIVE` stream can be
    // deleted, so the activation span is waited out rather than assumed to have
    // passed while the store filled.
    wait_for_activation();
    let doomed = describe_stream(&router, "bound-000000").await;
    assert_eq!(
        doomed.get("Status").and_then(serde_json::Value::as_str),
        Some("ACTIVE"),
        "the stream to be deleted must be ACTIVE, got {doomed:?}"
    );
    let arn = doomed
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .expect("the stored stream has an ARN")
        .to_string();
    let (status, body) = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": arn }),
    )
    .await;
    assert_eq!(status, 200, "freeing a slot: got {status} with {body:?}");
    wait_for_deletion();

    let (status, body) = call(
        &router,
        "/createStream",
        serde_json::json!({ "StreamName": "bound-reused" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a freed slot must accept one create, got {status} with {body:?}"
    );
    let (status, body) = call(
        &router,
        "/createStream",
        serde_json::json!({ "StreamName": "bound-reused-again" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "the slot is used up again, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "AccountStreamLimitExceededException",
        "the slot is used up again: got {body:?}"
    );
}

/// Reading does not change what a later caller sees: repeated reads of an unchanged
/// stream report the identical record, including its `Version`.
#[tokio::test]
async fn repeated_reads_of_an_unchanged_stream_are_identical() {
    let router = harness();
    create_stream(&router, "stable").await;
    wait_for_activation();

    let first = describe_stream(&router, "stable").await;
    for round in 1..=3 {
        let again = describe_stream(&router, "stable").await;
        assert_eq!(
            again, first,
            "case read {round}: a read must not change the record, expected {first:?}, got {again:?}"
        );
        let (status, body) = call(
            &router,
            "/getDataEndpoint",
            serde_json::json!({ "StreamName": "stable", "APIName": "GET_MEDIA" }),
        )
        .await;
        assert_eq!(status, 200, "case read {round}: GetDataEndpoint: {body:?}");
    }
}

// ---------------------------------------------------------------------------
// `UpdateStream`: the METADATA half of the stored stream record.
// ---------------------------------------------------------------------------

/// The `Message` member of a refusal body is read through the sibling suite's one
/// extractor ([`crate::stream_data_retention::error_message`]) rather than copied here.
use crate::stream_data_retention::error_message;

/// One member of a `StreamInfo` projection as text, or `None` when the record carries
/// none and the reader therefore projects none.
fn projected(info: &serde_json::Value, member: &str) -> Option<String> {
    info.get(member)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// Create the stream `name` carrying `metadata`, wait until the record reports `ACTIVE`,
/// and return its `StreamARN` and the `Version` the create minted.
///
/// A write of a stored stream record is served in `ACTIVE` only, and `CreateStream` is
/// "an asynchronous operation", so the CONDITION is polled for
/// ([`crate::stream_configuration::poll_until_active`]) rather than a stretch of the
/// clock waited out.
async fn create_active_stream(
    router: &MultiServiceRouter,
    name: &str,
    metadata: &serde_json::Value,
) -> (String, String) {
    let mut request = serde_json::json!({ "StreamName": name });
    if let (Some(target), Some(source)) = (request.as_object_mut(), metadata.as_object()) {
        for (member, value) in source {
            target.insert(member.clone(), value.clone());
        }
    }
    let (status, body) = call(router, "/createStream", request).await;
    assert_eq!(
        status, 200,
        "case create {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    crate::stream_configuration::poll_until_active(router, name).await;
    let info = describe_stream(router, name).await;
    let arn = projected(&info, "StreamARN")
        .unwrap_or_else(|| panic!("case create {name:?}: no StreamARN in {info:?}"));
    let version = projected(&info, "Version")
        .unwrap_or_else(|| panic!("case create {name:?}: no Version in {info:?}"));
    (arn, version)
}

/// One row of the metadata table: what the stream was created carrying, what the update
/// names, and which half of the identifier pair addresses the stream.
struct MetadataRow {
    case: &'static str,
    created_device: Option<String>,
    created_media: Option<String>,
    sent_device: Option<String>,
    sent_media: Option<String>,
    by_arn: bool,
}

/// One [`MetadataRow`], from the created and the sent `(DeviceName, MediaType)` pair.
fn metadata_row(
    case: &'static str,
    created: (Option<&str>, Option<&str>),
    sent: (Option<&str>, Option<&str>),
    by_arn: bool,
) -> MetadataRow {
    MetadataRow {
        case,
        created_device: created.0.map(str::to_string),
        created_media: created.1.map(str::to_string),
        sent_device: sent.0.map(str::to_string),
        sent_media: sent.1.map(str::to_string),
        by_arn,
    }
}

/// What one row's accepted update left in the store: the metadata the record must now
/// carry and the `Version` the update minted for it.
struct Updated {
    case: &'static str,
    name: String,
    device: Option<String>,
    media: Option<String>,
    version: String,
}

/// RULE: `UpdateStream` "updates stream metadata, such as the device name and the media
/// type" of the ONE stream its identifier pair resolves — each metadata member the
/// request carries replaces the stored one, a member it omits leaves the stored value
/// where it was, and the record leaves the call in `UPDATING` with a freshly minted
/// `Version`, because the operation "is an asynchronous operation" and "when you update a
/// stream, Kinesis Video Streams assigns a new version number".
///
/// The rows differ along what the rule generalises over: which members the update names
/// (both, each alone, neither), whether the stream had that metadata to begin with, the
/// value's shape and size (a multi-type `MediaType`, and the shortest and longest values
/// the modeled `@length 1..128` of each member admits), and which half of the identifier
/// pair addresses the stream. The member constraints are
/// `smithy_query(query="operation", operation="UpdateStream")`'s: `DeviceName` is
/// `@length 1..128` `@pattern ^[a-zA-Z0-9_.-]+$`, `MediaType` is `@length 1..128`
/// `@pattern ^[\w\-\.\+]+/[\w\-\.\+]+(,[\w\-\.\+]+/[\w\-\.\+]+)*$`.
#[tokio::test]
async fn update_stream_replaces_the_metadata_members_the_request_names() {
    let router = harness();

    // The longest values each member's modeled length admits, built here so the rows can
    // borrow them: 128 characters apiece.
    let longest_device = "d".repeat(128);
    let longest_media = format!("video/{}", "h".repeat(122));

    let rows = [
        metadata_row(
            "both members replaced, by name",
            (Some("camera_01"), Some("video/h264")),
            (Some("camera_02"), Some("video/h265")),
            false,
        ),
        metadata_row(
            "the device name alone, by ARN",
            (Some("camera_01"), Some("video/h264")),
            (Some("edge-device.01"), None),
            true,
        ),
        metadata_row(
            "the media type alone, as a list of types, by name",
            (Some("camera_01"), Some("video/h264")),
            (None, Some("video/h264,audio/aac")),
            false,
        ),
        metadata_row(
            "neither member, so only the version and the status move, by ARN",
            (Some("camera_01"), Some("video/h264")),
            (None, None),
            true,
        ),
        metadata_row(
            "metadata written onto a stream created without any, by name",
            (None, None),
            (Some("camera_07"), Some("video/h264")),
            false,
        ),
        metadata_row(
            "one member written onto a stream created without any, by ARN",
            (None, None),
            (None, Some("application/octet-stream")),
            true,
        ),
        metadata_row(
            "the shortest values the model admits, by name",
            (Some("camera_01"), Some("video/h264")),
            (Some("d"), Some("a/b")),
            false,
        ),
        metadata_row(
            "the longest values the model admits, by ARN",
            (Some("camera_01"), Some("video/h264")),
            (Some(longest_device.as_str()), Some(longest_media.as_str())),
            true,
        ),
    ];

    // Each row's record after its accepted update, so the settle below asserts the clock
    // changes nothing the write put there.
    let mut updated: Vec<Updated> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        // `StreamName`'s modeled pattern is ^[a-zA-Z0-9_.-]+$, so the row index names the
        // stream rather than the prose label.
        let name = format!("metadata-{index}");
        let mut created = serde_json::Map::new();
        if let Some(device) = &row.created_device {
            created.insert("DeviceName".to_string(), serde_json::json!(device));
        }
        if let Some(media) = &row.created_media {
            created.insert("MediaType".to_string(), serde_json::json!(media));
        }
        let (arn, minted) =
            create_active_stream(&router, &name, &serde_json::Value::Object(created)).await;

        let mut request = if row.by_arn {
            serde_json::json!({ "StreamARN": &arn })
        } else {
            serde_json::json!({ "StreamName": &name })
        };
        request["CurrentVersion"] = serde_json::json!(&minted);
        if let Some(device) = &row.sent_device {
            request["DeviceName"] = serde_json::json!(device);
        }
        if let Some(media) = &row.sent_media {
            request["MediaType"] = serde_json::json!(media);
        }

        let (status, body) = call(&router, "/updateStream", request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {body:?}",
            row.case
        );
        assert_eq!(
            body,
            serde_json::json!({}),
            "case {:?}: UpdateStreamOutput has no members, so the body is the empty \
             object, got {body:?}",
            row.case
        );

        // What the store must now hold: the named members replaced, the omitted ones as
        // the create left them.
        let expected_device = row.sent_device.clone().or_else(|| row.created_device.clone());
        let expected_media = row.sent_media.clone().or_else(|| row.created_media.clone());
        let after = describe_stream(&router, &name).await;
        assert_eq!(
            (projected(&after, "DeviceName"), projected(&after, "MediaType")),
            (expected_device.clone(), expected_media.clone()),
            "case {:?}: expected DeviceName {expected_device:?} and MediaType \
             {expected_media:?}, got {after:?}",
            row.case
        );
        assert_eq!(
            projected(&after, "Status"),
            Some("UPDATING".to_string()),
            "case {:?}: an asynchronous update leaves the record UPDATING, got {after:?}",
            row.case
        );
        let reminted = projected(&after, "Version")
            .unwrap_or_else(|| panic!("case {:?}: no Version in {after:?}", row.case));
        assert_ne!(
            reminted, minted,
            "case {:?}: an accepted update assigns a new version number, got {reminted:?} \
             for both",
            row.case
        );
        assert_eq!(
            projected(&after, "StreamARN"),
            Some(arn.clone()),
            "case {:?}: the update must not move the record's ARN, got {after:?}",
            row.case
        );
        updated.push(Updated {
            case: row.case,
            name,
            device: expected_device,
            media: expected_media,
            version: reminted,
        });
    }

    // The move back to `ACTIVE` the clock owes each record changes nothing the update
    // wrote: the metadata and the version it minted are what the reader reports once the
    // status has settled.
    for record in &updated {
        let case = record.case;
        crate::stream_configuration::poll_until_active(&router, &record.name).await;
        let settled = describe_stream(&router, &record.name).await;
        assert_eq!(
            (
                projected(&settled, "DeviceName"),
                projected(&settled, "MediaType"),
                projected(&settled, "Version")
            ),
            (
                record.device.clone(),
                record.media.clone(),
                Some(record.version.clone())
            ),
            "case {case:?}: the settled record must keep what the update wrote, got \
             {settled:?}"
        );
    }
}

/// RULE: the `Version` an accepted update mints is the token the NEXT update of that
/// record has to quote — "to make sure that you have the latest version of the stream
/// before updating it, you can specify the stream version", so the token the update
/// replaced is stale from that moment and is refused with HTTP 400
/// `VersionMismatchException`.
#[tokio::test]
async fn an_accepted_update_mints_the_version_the_next_update_must_quote() {
    let router = harness();
    let name = "metadata-chain";
    let (_arn, first) = create_active_stream(
        &router,
        name,
        &serde_json::json!({ "DeviceName": "camera_01", "MediaType": "video/h264" }),
    )
    .await;

    // The first update: the device name alone.
    let (status, body) = call(
        &router,
        "/updateStream",
        serde_json::json!({
            "StreamName": name, "CurrentVersion": &first, "DeviceName": "camera_02"
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the first update: expected HTTP 200, got {status} with {body:?}"
    );
    crate::stream_configuration::poll_until_active(&router, name).await;
    let after_first = describe_stream(&router, name).await;
    let second = projected(&after_first, "Version")
        .unwrap_or_else(|| panic!("case the first update: no Version in {after_first:?}"));
    assert_ne!(
        second, first,
        "case the first update: the update assigns a new version number, got {second:?} \
         for both"
    );

    // The token the first update replaced is stale: quoting it again is refused, and the
    // record keeps what the accepted update wrote.
    let (status, body) = call(
        &router,
        "/updateStream",
        serde_json::json!({
            "StreamName": name, "CurrentVersion": &first, "DeviceName": "camera_09"
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            error_message(&body).as_str()
        ),
        (
            400,
            "VersionMismatchException",
            "The provided stream version does not match the existing stream version."
        ),
        "case the replaced token: expected the version-mismatch refusal, got {status} \
         with {body:?}"
    );
    let refused = describe_stream(&router, name).await;
    assert_eq!(
        refused, after_first,
        "case the replaced token: a refused update must leave the record as it was, \
         expected {after_first:?}, got {refused:?}"
    );

    // The token the first update MINTED is served, and writes the other member while the
    // one the first update wrote stays put.
    let (status, body) = call(
        &router,
        "/updateStream",
        serde_json::json!({
            "StreamName": name, "CurrentVersion": &second, "MediaType": "video/h265"
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the minted token: expected HTTP 200, got {status} with {body:?}"
    );
    crate::stream_configuration::poll_until_active(&router, name).await;
    let after_second = describe_stream(&router, name).await;
    let third = projected(&after_second, "Version")
        .unwrap_or_else(|| panic!("case the minted token: no Version in {after_second:?}"));
    assert_eq!(
        (
            projected(&after_second, "DeviceName"),
            projected(&after_second, "MediaType")
        ),
        (
            Some("camera_02".to_string()),
            Some("video/h265".to_string())
        ),
        "case the minted token: expected the chain's two writes, got {after_second:?}"
    );
    assert!(
        third != second && third != first,
        "case the minted token: each accepted update mints its own version, got \
         {first:?}, {second:?} and {third:?}"
    );
}

/// RULE: every class `UpdateStream`'s model declares is answered as that class, and a
/// refused update writes nothing — a stale `CurrentVersion` is HTTP 400
/// `VersionMismatchException`, a pair that does not name exactly one identifier is HTTP
/// 400 `InvalidArgumentException`, and an identifier for no stored stream is HTTP 404
/// `ResourceNotFoundException`, each with the sentence this service words that class
/// with.
///
/// The rows differ along the rejected version's shape (one the stream never carried, and
/// the shortest and longest the modeled `Version` admits: `@length 1..64` `@pattern
/// ^[a-zA-Z0-9]+$`), along which way the pair misses its arity, along which identifier
/// form names the absent stream, and along which metadata members the refused request
/// carried.
#[tokio::test]
async fn update_stream_refuses_each_class_its_model_declares() {
    let router = harness();
    let name = "metadata-guarded";
    let (arn, live) = create_active_stream(
        &router,
        name,
        &serde_json::json!({ "DeviceName": "camera_01", "MediaType": "video/h264" }),
    )
    .await;
    let before = describe_stream(&router, name).await;
    let ghost_arn = "arn:aws:kinesisvideo:us-east-1:000000000000:stream/ghost/1700000000000";

    // (case, the request, the expected status, code and sentence)
    let rows: Vec<(&str, serde_json::Value, u16, &str, &str)> = vec![
        (
            "a version the stream never carried, by name",
            serde_json::json!({
                "StreamName": name, "CurrentVersion": "notthisversion1",
                "DeviceName": "camera_09"
            }),
            400,
            "VersionMismatchException",
            "The provided stream version does not match the existing stream version.",
        ),
        (
            "the shortest version the model admits, by ARN",
            serde_json::json!({
                "StreamARN": &arn, "CurrentVersion": "1", "MediaType": "video/h265"
            }),
            400,
            "VersionMismatchException",
            "The provided stream version does not match the existing stream version.",
        ),
        (
            "the longest version the model admits, by name",
            serde_json::json!({
                "StreamName": name, "CurrentVersion": "v".repeat(64)
            }),
            400,
            "VersionMismatchException",
            "The provided stream version does not match the existing stream version.",
        ),
        (
            "neither identifier",
            serde_json::json!({ "CurrentVersion": &live, "DeviceName": "camera_09" }),
            400,
            "InvalidArgumentException",
            "One of StreamName or StreamARN must be provided, but not both.",
        ),
        (
            "both identifiers, agreeing",
            serde_json::json!({
                "StreamName": name, "StreamARN": &arn, "CurrentVersion": &live,
                "MediaType": "video/h265"
            }),
            400,
            "InvalidArgumentException",
            "One of StreamName or StreamARN must be provided, but not both.",
        ),
        (
            "a name no stored stream carries",
            serde_json::json!({
                "StreamName": "no-such-stream", "CurrentVersion": &live,
                "DeviceName": "camera_09"
            }),
            404,
            "ResourceNotFoundException",
            "The requested stream is not found or not active.",
        ),
        (
            "an ARN no stored stream carries",
            serde_json::json!({
                "StreamARN": ghost_arn, "CurrentVersion": &live, "MediaType": "video/h265"
            }),
            404,
            "ResourceNotFoundException",
            "The requested stream is not found or not active.",
        ),
    ];

    for (case, request, expected_status, expected_code, expected_message) in &rows {
        let (status, body) = call(&router, "/updateStream", request.clone()).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (*expected_status, *expected_code, *expected_message),
            "case {case:?}: expected HTTP {expected_status} {expected_code} \
             {expected_message:?}, got {status} with {body:?}"
        );
        let after = describe_stream(&router, name).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must write nothing, expected {before:?}, got \
             {after:?}"
        );
    }
}

/// RULE: the status of the stream record gates this write as it gates every other write
/// of a stored stream — a record the store holds in any status other than `ACTIVE` is the
/// modeled `ResourceInUseException` (HTTP 400) with this service's non-active sentence,
/// and nothing of the record moves, not even for a request quoting its live token.
///
/// The rows are the two non-terminal statuses a stream record carries, and the gate is
/// read BEFORE the version guard, which is why each row quotes the token the reader
/// reports at that moment.
#[tokio::test]
async fn update_stream_is_served_only_while_the_record_is_active() {
    let router = harness();

    for (case, settle, delete) in [
        ("a record whose creation is still under way", false, false),
        ("a record already marked for deletion", true, true),
    ] {
        let name = format!(
            "metadata-gate-{}",
            if delete { "deleting" } else { "creating" }
        );
        let (status, body) = call(
            &router,
            "/createStream",
            serde_json::json!({
                "StreamName": &name, "DeviceName": "camera_01", "MediaType": "video/h264"
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStream: expected HTTP 200, got {status} with {body:?}"
        );
        if settle {
            crate::stream_configuration::poll_until_active(&router, &name).await;
        }
        if delete {
            let arn = projected(&describe_stream(&router, &name).await, "StreamARN")
                .unwrap_or_else(|| panic!("case {case:?}: the stored stream has no ARN"));
            let (status, body) = call(
                &router,
                "/deleteStream",
                serde_json::json!({ "StreamARN": &arn }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteStream: expected HTTP 200, got {status} with {body:?}"
            );
        }

        let before = describe_stream(&router, &name).await;
        let expected_status = if delete { "DELETING" } else { "CREATING" };
        assert_eq!(
            projected(&before, "Status"),
            Some(expected_status.to_string()),
            "case {case:?}: the row must drive the record into {expected_status}, got \
             {before:?}"
        );
        let live = projected(&before, "Version")
            .unwrap_or_else(|| panic!("case {case:?}: no Version in {before:?}"));

        let (status, body) = call(
            &router,
            "/updateStream",
            serde_json::json!({
                "StreamName": &name, "CurrentVersion": &live, "DeviceName": "camera_09",
                "MediaType": "video/h265"
            }),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (
                400,
                "ResourceInUseException",
                "The requested stream is not active."
            ),
            "case {case:?}: expected the in-use refusal, got {status} with {body:?}"
        );
        let after = describe_stream(&router, &name).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must leave the record as it was, expected \
             {before:?}, got {after:?}"
        );
    }
}

/// The regions the per-region cases below drive one request script through.
///
/// A record of this service belongs to the account AND region the call that created it
/// was scoped to, so the rows that span that rule differ in nothing but the region: one
/// of AWS's own commercial regions from each of three partitions of the globe, none of
/// them this file's default, so no row rides on the store's fallback region.
const SCOPED_REGIONS: &[&str] = &["us-east-1", "eu-west-2", "ap-southeast-1"];

/// POST one restJson1 call scoped to `region`: addressed at the host AWS publishes this
/// service at in that region, with a SigV4 credential scope naming it — which is where
/// the region a request is scoped to is read from.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    path: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let host = format!("kinesisvideo.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/kinesisvideo/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, parsed)
}

/// The region field of an ARN: the fourth of its colon-separated fields.
pub(crate) fn arn_region(arn: &str) -> &str {
    arn.split(':').nth(3).unwrap_or_default()
}

/// Create `name` in `region` and answer its `StreamARN`.
async fn create_stream_in(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let (status, body) = call_in(
        router,
        region,
        "/createStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region:?}/{name:?}: CreateStream: expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {region:?}/{name:?}: CreateStream returned no StreamARN: {body:?}")
        })
        .to_string()
}

/// The `StreamName`s `ListStreams` reports in `region`, sorted.
async fn listed_stream_names(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let (status, body) = call_in(router, region, "/listStreams", serde_json::json!({})).await;
    assert_eq!(
        status, 200,
        "case {region:?}: ListStreams: expected HTTP 200, got {status} with {body:?}"
    );
    let mut names: Vec<String> = body
        .get("StreamInfoList")
        .and_then(serde_json::Value::as_array)
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|info| info.get("StreamName").and_then(serde_json::Value::as_str))
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

/// RULE: a name identifies one stream per account and region, so a create under a name
/// another REGION already holds mints a distinct stream of the calling region, a second
/// create under a name THAT region holds is the conflict, and every reader — by name or
/// by ARN — resolves only among the records of the region the call is scoped to, so an
/// identifier of another region's record names nothing (HTTP 404
/// `ResourceNotFoundException`).
#[tokio::test]
async fn a_stream_name_identifies_one_record_per_region() {
    let router = harness();
    // Two names, so each region is read both where a name EXISTS in it and where it does
    // not: `SHARED` is created in every region of the table, `LOCAL` in the first alone.
    const SHARED: &str = "camera";
    const LOCAL: &str = "lobby_cam-01.west";

    let mut created: Vec<(&str, String)> = Vec::new();
    for region in SCOPED_REGIONS {
        let arn = create_stream_in(&router, region, SHARED).await;
        assert_eq!(
            arn_region(&arn),
            *region,
            "case {region:?}: the ARN's region field is the credential scope's, got {arn:?}"
        );
        created.push((region, arn));
    }
    let distinct: BTreeSet<&String> = created.iter().map(|(_, arn)| arn).collect();
    assert_eq!(
        distinct.len(),
        SCOPED_REGIONS.len(),
        "one name per region is one record per region, got {created:?}"
    );
    let local_arn = create_stream_in(&router, SCOPED_REGIONS[0], LOCAL).await;

    for (region, arn) in &created {
        // The name resolves, in this region, to the record this region holds under it.
        let (status, body) = call_in(
            &router,
            region,
            "/describeStream",
            serde_json::json!({ "StreamName": SHARED }),
        )
        .await;
        assert_eq!(
            (
                status,
                body.pointer("/StreamInfo/StreamARN")
                    .and_then(serde_json::Value::as_str)
            ),
            (200, Some(arn.as_str())),
            "case {region:?}: a name must resolve to the record of its own region, got \
             {status} with {body:?}"
        );

        // Every other region's ARN names nothing here, on every surface that takes one:
        // a read, the tagging surface keyed on a bare `ResourceARN`, and the delete.
        for (other, foreign) in created.iter().filter(|(other, _)| other != region) {
            for (path, request) in [
                (
                    "/describeStream",
                    serde_json::json!({ "StreamARN": foreign }),
                ),
                (
                    "/ListTagsForResource",
                    serde_json::json!({ "ResourceARN": foreign }),
                ),
                ("/deleteStream", serde_json::json!({ "StreamARN": foreign })),
            ] {
                let case = format!("{region:?} reading {other:?}'s ARN at {path}");
                let (status, body) = call_in(&router, region, path, request).await;
                assert_eq!(
                    (
                        status,
                        error_code(&body).as_str(),
                        error_message(&body).as_str()
                    ),
                    (
                        404,
                        "ResourceNotFoundException",
                        kvs::state::STREAM_NOT_FOUND_MESSAGE
                    ),
                    "case {case}: an ARN of another region names no stream here, got \
                     {status} with {body:?}"
                );
            }
        }

        // A name only the first region holds is found there and nowhere else.
        let (status, body) = call_in(
            &router,
            region,
            "/describeStream",
            serde_json::json!({ "StreamName": LOCAL }),
        )
        .await;
        if *region == SCOPED_REGIONS[0] {
            assert_eq!(
                (
                    status,
                    body.pointer("/StreamInfo/StreamARN")
                        .and_then(serde_json::Value::as_str)
                ),
                (200, Some(local_arn.as_str())),
                "case {region:?}: the region that created {LOCAL:?} holds it, got {status} \
                 with {body:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (404, "ResourceNotFoundException"),
                "case {region:?}: {LOCAL:?} was created in another region, got {status} with \
                 {body:?}"
            );
        }

        // A second create under the name THIS region holds is the conflict, and it names
        // the stream the request asked for.
        let (status, body) = call_in(
            &router,
            region,
            "/createStream",
            serde_json::json!({ "StreamName": SHARED }),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (
                400,
                "ResourceInUseException",
                format!("The stream {SHARED} already exists.").as_str()
            ),
            "case {region:?}: a name this region holds is in use, got {status} with {body:?}"
        );

        // The listing of a region is the records of that region alone.
        let mut expected = vec![SHARED.to_string()];
        if *region == SCOPED_REGIONS[0] {
            expected.push(LOCAL.to_string());
        }
        expected.sort();
        assert_eq!(
            listed_stream_names(&router, region).await,
            expected,
            "case {region:?}: ListStreams reports this region's streams alone"
        );
    }

    // None of the refused cross-region deletes above touched a record: each region still
    // holds the stream it created, under the ARN it was created with.
    for (region, arn) in &created {
        let (status, body) = call_in(
            &router,
            region,
            "/describeStream",
            serde_json::json!({ "StreamARN": arn }),
        )
        .await;
        assert_eq!(
            (
                status,
                body.pointer("/StreamInfo/StreamARN")
                    .and_then(serde_json::Value::as_str)
            ),
            (200, Some(arn.as_str())),
            "case {region:?}: a refused cross-region call leaves this region's record as it \
             was, got {status} with {body:?}"
        );
    }
}

/// RULE: the regions a store holds records for are bounded like every other index of it,
/// so once it holds records in [`kvs::state::MAX_REGIONS`] regions a create scoped to a
/// further one is refused with the limit error its own operation models (HTTP 400), while
/// a create in a region already held is served.
#[tokio::test]
async fn a_create_past_the_region_ceiling_is_refused_by_both_creates() {
    let router = harness();

    // One record in each of as many regions as the store holds. The region strings differ
    // only in their index, because the rule is about how MANY regions hold records.
    for index in 0..kvs::state::MAX_REGIONS {
        let region = format!("emulated-region-{index}");
        let arn = create_stream_in(&router, &region, "camera").await;
        assert_eq!(
            arn_region(&arn),
            region,
            "case {region:?}: the ARN's region field is the credential scope's, got {arn:?}"
        );
    }

    // A region already held still takes another record: the ceiling counts regions.
    let (status, body) = call_in(
        &router,
        "emulated-region-0",
        "/createStream",
        serde_json::json!({ "StreamName": "second-camera" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a region this store already holds takes another stream, got {status} with {body:?}"
    );

    // One region past the ceiling, on each create: the resource whose create was refused
    // is the one the error names, and no record of that region is left behind.
    let past = "emulated-region-past";
    for (operation, path, request, code, message) in [
        (
            "CreateStream",
            "/createStream",
            serde_json::json!({ "StreamName": "camera" }),
            "AccountStreamLimitExceededException",
            format!(
                "The number of streams created for the account is too high. This account \
                 already holds streams in {} regions; delete the streams of a region before \
                 creating one in another.",
                kvs::state::MAX_REGIONS
            ),
        ),
        (
            "CreateSignalingChannel",
            "/createSignalingChannel",
            serde_json::json!({ "ChannelName": "camera" }),
            "AccountChannelLimitExceededException",
            format!(
                "You have reached the maximum limit of active signaling channels for this \
                 Amazon Web Services account. This account already holds channels in {} \
                 regions; delete the channels of a region before creating one in another.",
                kvs::state::MAX_REGIONS
            ),
        ),
    ] {
        let (status, body) = call_in(&router, past, path, request).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (400, code, message.as_str()),
            "case {operation}: a create past the region ceiling is refused, got {status} \
             with {body:?}"
        );
        assert_eq!(
            listed_stream_names(&router, past).await,
            Vec::<String>::new(),
            "case {operation}: a refused create leaves the region holding nothing"
        );
    }
}

