// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `QueryVectorsInput$queryMode`: the mode a query asks to be
//! processed in, held against the mode the vector index it names carries, over the real
//! `restJson1` wire through the router production uses.
//!
//! The rule under test: a query naming a processing mode the index it names cannot
//! process it in is refused as a client error naming that input member, and no search
//! runs — `queryMode` is "the mode to use to process the query. If you don't specify a
//! query mode, the operation uses the mode that's currently configured for the vector
//! index", and of its two values `CLASSIC` "applies metadata filters during the vector
//! search. You can't specify CLASSIC for an ENHANCED index"
//! (`smithy_query(query="operation",operation="QueryVectors")`). Every other pairing of
//! the modes, and a query that names none, is served.
//!
//! Each table row states the case it covers and every assertion reports the actual value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vector_lifecycle::{
    before_classic_cutoff, call, call_reporting_errortype, error_code, field_list,
    given_bucket_created_at, message_of, ok, router_with_engine,
};

/// Every value of the model's `IndexMode` enum, which `queryMode` targets, from
/// `smithy_query(query="shape",shape="IndexMode")`.
const CLASSIC: &str = "CLASSIC";
/// See [`CLASSIC`].
const ENHANCED: &str = "ENHANCED";

/// The sentence the service words the refusal of a `CLASSIC` query against an `ENHANCED`
/// index with: the message a client reads, written out here rather than taken from the
/// crate so the suite pins what goes over the wire.
const CLASSIC_ON_ENHANCED: &str = "queryMode cannot be CLASSIC when indexMode is ENHANCED";

/// The input member that refusal is about, as the model spells it: the `path` of the one
/// `fieldList` entry it carries.
const QUERY_MODE_PATH: &str = "queryMode";

/// The bucket every case in this suite runs against.
const BUCKET: &str = "query-mode-bucket";

/// A router holding one vector bucket and, in it, one index per mode: an index whose
/// `indexMode` is `ENHANCED` and one whose `indexMode` is `CLASSIC`, each carrying the
/// same three one-dimensional vectors, so a case differs only in the modes it pairs.
///
/// The bucket is recorded as created before the date the model publishes for `CLASSIC`,
/// which is what makes that mode open to its indexes (`crate::vector_lifecycle`), and each
/// index inherits the bucket default in force when it was created.
async fn fixture() -> MultiServiceRouter {
    let (router, engine) = router_with_engine();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;
    given_bucket_created_at(&engine, BUCKET, before_classic_cutoff());

    for (mode, index) in [(ENHANCED, index_of(ENHANCED)), (CLASSIC, index_of(CLASSIC))] {
        ok(
            &router,
            "PutVectorBucketDefaultIndexMode",
            &json!({ "vectorBucketName": BUCKET, "defaultIndexMode": mode }),
        )
        .await;
        ok(
            &router,
            "CreateIndex",
            &json!({
                "vectorBucketName": BUCKET,
                "indexName": index,
                "dataType": "float32",
                "dimension": 1,
                "distanceMetric": "euclidean",
            }),
        )
        .await;
        let reported = ok(
            &router,
            "GetIndex",
            &json!({ "vectorBucketName": BUCKET, "indexName": index }),
        )
        .await;
        assert_eq!(
            reported["index"]["indexMode"].as_str(),
            Some(mode),
            "the fixture's {index:?} must carry indexMode {mode:?}, got {reported}"
        );
        ok(
            &router,
            "PutVectors",
            &json!({
                "vectorBucketName": BUCKET,
                "indexName": index,
                "vectors": [
                    { "key": "v-near", "data": { "float32": [0.0] } },
                    { "key": "v-mid", "data": { "float32": [1.0] } },
                    { "key": "v-far", "data": { "float32": [9.0] } },
                ],
            }),
        )
        .await;
    }
    router
}

/// The index of this fixture that carries `mode`.
fn index_of(mode: &str) -> String {
    format!("idx-{}", mode.to_ascii_lowercase())
}

/// A query of the index carrying `index_mode`, naming `query_mode` when the row has one.
fn query(index_mode: &str, query_mode: Option<&str>) -> Value {
    let mut request = json!({
        "vectorBucketName": BUCKET,
        "indexName": index_of(index_mode),
        "topK": 2,
        "queryVector": { "float32": [0.0] },
    });
    if let Some(mode) = query_mode {
        request["queryMode"] = json!(mode);
    }
    request
}

/// A query is refused exactly when it asks an index to process it in a mode that index
/// cannot — `CLASSIC` against an `ENHANCED` index — and then no search runs: the body
/// carries the modelled `ValidationException`, its sentence and one `fieldList` entry
/// naming `queryMode`, and no results at all. Every other pairing of the modelled modes,
/// and a query naming none, is served.
#[tokio::test]
async fn a_query_is_refused_exactly_the_mode_its_index_cannot_process_it_in() {
    let router = fixture().await;

    // (case, the index's mode, the mode the query names, the status it answers)
    let rows: Vec<(&str, &str, Option<&str>, u16)> = vec![
        (
            "CLASSIC asked of an ENHANCED index",
            ENHANCED,
            Some(CLASSIC),
            400,
        ),
        (
            "ENHANCED asked of an ENHANCED index",
            ENHANCED,
            Some(ENHANCED),
            200,
        ),
        ("no mode asked of an ENHANCED index", ENHANCED, None, 200),
        (
            "CLASSIC asked of a CLASSIC index",
            CLASSIC,
            Some(CLASSIC),
            200,
        ),
        (
            "ENHANCED asked of a CLASSIC index",
            CLASSIC,
            Some(ENHANCED),
            200,
        ),
        ("no mode asked of a CLASSIC index", CLASSIC, None, 200),
    ];

    for (case, index_mode, query_mode, expected) in rows {
        let (status, errortype, body) = call_reporting_errortype(
            &router,
            "POST",
            "/QueryVectors",
            Some(&query(index_mode, query_mode)),
        )
        .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} {body}"
        );
        if expected == 200 {
            assert_eq!(
                body["vectors"]
                    .as_array()
                    .map(|vectors| vectors.len())
                    .unwrap_or_default(),
                2,
                "case {case:?}: the query must be ranked and answered, got {body}"
            );
            continue;
        }
        assert_eq!(
            error_code(&body).as_str(),
            "ValidationException",
            "case {case:?}: expected the modelled client error, got {body}"
        );
        assert_eq!(
            errortype.as_deref(),
            Some("ValidationException"),
            "case {case:?}: the error shape must be named in x-amzn-errortype, got {errortype:?}"
        );
        assert_eq!(
            message_of(&body),
            CLASSIC_ON_ENHANCED,
            "case {case:?}: expected the refusal's sentence, got {body}"
        );
        assert_eq!(
            field_list(&body),
            vec![(
                QUERY_MODE_PATH.to_string(),
                CLASSIC_ON_ENHANCED.to_string()
            )],
            "case {case:?}: the refusal must name queryMode in fieldList, got {body}"
        );
        assert!(
            body.get("vectors").is_none(),
            "case {case:?}: a refused query must report no results, got {body}"
        );
    }
}

/// The refusal is about the mode the query asks for and nothing else: it stands however
/// the query is otherwise shaped — whatever it is ranked by, whether it filters, and
/// whichever accepted form names the index — and it leaves the index servable by the
/// very same query without the mode.
#[tokio::test]
async fn the_refusal_stands_however_the_rest_of_the_query_is_shaped() {
    let router = fixture().await;
    let base = query(ENHANCED, Some(CLASSIC));

    // (case, the members the row adds to the refused query)
    let rows: Vec<(&str, Value)> = vec![
        ("the smallest query that names a vector", json!({})),
        (
            "a query that also asks for its distances and metadata",
            json!({ "returnDistance": true, "returnMetadata": true }),
        ),
        (
            "a query that also filters on metadata",
            json!({ "filter": { "genre": "fiction" } }),
        ),
        (
            "a query naming the index by its ARN instead of its name pair",
            json!({
                "vectorBucketName": Value::Null,
                "indexName": Value::Null,
                "indexArn": crate::vector_lifecycle::expected_index_arn(BUCKET, &index_of(ENHANCED)),
            }),
        ),
        ("a query asking for one result", json!({ "topK": 1 })),
    ];

    for (case, extra) in rows {
        let mut request = base.clone();
        for (member, value) in extra.as_object().expect("the row names members") {
            if value.is_null() {
                request.as_object_mut().expect("an object").remove(member);
            } else {
                request[member] = value.clone();
            }
        }
        let (status, body) = call(&router, "QueryVectors", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message_of(&body).as_str()),
            (400, "ValidationException", CLASSIC_ON_ENHANCED),
            "case {case:?}: expected the modelled refusal, got {status} {body}"
        );
        assert_eq!(
            field_list(&body),
            vec![(
                QUERY_MODE_PATH.to_string(),
                CLASSIC_ON_ENHANCED.to_string()
            )],
            "case {case:?}: the refusal must name queryMode in fieldList, got {body}"
        );
    }

    // The same index answers the same query once the inadmissible mode is gone.
    let served = ok(&router, "QueryVectors", &query(ENHANCED, None)).await;
    assert_eq!(
        served["vectors"]
            .as_array()
            .map(|vectors| vectors.len())
            .unwrap_or_default(),
        2,
        "the refusals must have left the index servable, got {served}"
    );
}
