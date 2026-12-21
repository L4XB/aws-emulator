// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the full-text search surface of S3 Vectors: the text search
//! configurations `UpdateMetadataConfiguration` and `CreateIndex` write, the backfill
//! status `GetIndex` reports for each one, and the `queryTexts` ranking
//! `QueryVectors` answers — all over the real `restJson1` wire through the router
//! production uses.
//!
//! The rules under test:
//!
//! * a text search configuration makes ONE metadata key full-text searchable, and the
//!   index reports it back with the language it was given and the status the service
//!   assigns: `BUILDING` while the analyzer backfills, `ACTIVE` once it serves queries;
//! * an update "adds or deletes text search configurations... Specify either add or
//!   delete, but not both. The vector index must be in ENHANCED mode";
//! * a query "returns matching vector keys from a vector index ranked by vector
//!   similarity, full-text relevance, or both", so a query text ranks the vectors by
//!   the relevance of the metadata they carry under the key it names, and a query that
//!   names neither subject is refused.
//!
//! Each table row states the case it covers and every assertion reports the actual
//! value.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vector_lifecycle::{
    before_classic_cutoff, call, error_code, expected_index_arn, field_list,
    given_bucket_created_at, message_of, ok, router, router_with_engine,
};

/// The bucket and index the cases that need only one pair run against.
const BUCKET: &str = "text-search-bucket";
/// See [`BUCKET`].
const INDEX: &str = "text-search-index";

/// The searchable metadata key the ranking cases search on.
const TITLE: &str = "title";

/// The two `AnalyzerStatus` values, from
/// `smithy_query(query="shape",shape="AnalyzerStatus")`: `BUILDING` is "being
/// backfilled and isn't yet serving queries", `ACTIVE` is "built and serving queries".
const BUILDING: &str = "BUILDING";
/// See [`BUILDING`].
const ACTIVE: &str = "ACTIVE";

/// Every value of the model's `LanguageCode` enum, from
/// `smithy_query(query="shape",shape="LanguageCode")`: the ten languages a text search
/// analyzer can be asked for. Written out here so the suite pins the set a client may
/// send rather than restating the implementation's own list.
const EVERY_LANGUAGE: [&str; 10] = ["de", "en", "es", "fr", "it", "ja", "ko", "nl", "pt", "zh"];

/// The greatest number of text search configurations one index carries, from the
/// `@length` of `MetadataConfiguration$textSearchConfigurations` (max 10).
const MAX_CONFIGURATIONS: usize = 10;

/// The sentence the service words the refusal of a request naming BOTH halves of the
/// update with, and the `fieldList` path it names: the empty string, because the fault is
/// the combination rather than either member. Both written out here rather than taken
/// from the crate so the suite pins what goes over the wire.
const BOTH_UPDATES: &str = "add and delete cannot both be specified";

/// See [`BOTH_UPDATES`]: the path of the one `fieldList` entry a refusal about the
/// request itself names.
const REQUEST_PATH: &str = "";

/// The sentence the service words the refusal of an `add` naming a metadata key the index
/// already makes searchable with — "specify no more than one configuration for each
/// metadata key" — and the dotted member path of the input list it names.
const ALREADY_CONFIGURED: &str =
    "A text search configuration already exists for the specified metadataKey";

/// See [`ALREADY_CONFIGURED`].
const ADD_CONFIGURATIONS_PATH: &str = "add.textSearchConfigurations";

/// The sentence the service words the refusal of a `delete` naming a metadata key the
/// index does not make searchable with — the other half of the pair
/// [`ALREADY_CONFIGURED`] states — and the dotted member path of the input list it names.
const NOT_CONFIGURED: &str =
    "A text search configuration does not exist for the specified metadataKey";

/// See [`NOT_CONFIGURED`].
const DELETE_CONFIGURATIONS_PATH: &str = "delete.textSearchConfigurations";

/// How long a case waits for an analyzer's backfill to be due before giving up. Far
/// longer than the span itself: the test polls for the CONDITION — the status the index
/// reports — so a slow or loaded host only means more polls.
const BACKFILL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The selector naming [`INDEX`] by its name pair.
fn index_selector() -> Value {
    json!({ "vectorBucketName": BUCKET, "indexName": INDEX })
}

/// A router holding an ENHANCED bucket and a one-dimensional index in it.
async fn fixture() -> MultiServiceRouter {
    let router = router();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;
    ok(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
        }),
    )
    .await;
    router
}

/// The text search configurations GetIndex reports for `selector`, as
/// (metadataKey, language, status) triples in the order reported.
async fn reported_configurations(
    router: &MultiServiceRouter,
    selector: &Value,
) -> Vec<(String, Option<String>, Option<String>)> {
    let body = ok(router, "GetIndex", selector).await;
    body["index"]["metadataConfiguration"]["textSearchConfigurations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|configuration| {
            (
                configuration["metadataKey"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                configuration["language"].as_str().map(str::to_string),
                configuration["status"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// Poll GetIndex until every text search configuration it reports is `ACTIVE`, or the
/// deadline passes. Waits for the CONDITION rather than for a span, and never asserts
/// on how long it took.
async fn await_active(router: &MultiServiceRouter, case: &str, selector: &Value) {
    let giving_up = Instant::now() + BACKFILL_DEADLINE;
    loop {
        let reported = reported_configurations(router, selector).await;
        let statuses: Vec<Option<String>> = reported
            .iter()
            .map(|(_, _, status)| status.clone())
            .collect();
        if !reported.is_empty()
            && statuses
                .iter()
                .all(|status| status.as_deref() == Some(ACTIVE))
        {
            return;
        }
        assert!(
            Instant::now() < giving_up,
            "case {case:?}: every analyzer must end up {ACTIVE}, still {statuses:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Add text search configurations to [`INDEX`], asserting the update succeeded, and
/// report the `indexArn` it answered.
async fn add(router: &MultiServiceRouter, configurations: &Value) -> String {
    let mut request = index_selector();
    request["add"] = json!({ "textSearchConfigurations": configurations });
    ok(router, "UpdateMetadataConfiguration", &request).await["indexArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One add/read row: the case, the configurations the request carries, and the
/// (metadataKey, language) pairs the index must report back.
type AddRow = (&'static str, Value, Vec<(String, Option<String>)>);

/// One expected (metadataKey, language) pair.
fn pair(metadata_key: &str, language: Option<&str>) -> (String, Option<String>) {
    (metadata_key.to_string(), language.map(str::to_string))
}

/// A metadata key at the top of `MetadataKey`'s modelled `length 1..63`.
fn longest_key() -> String {
    format!("k{}", "0".repeat(62))
}

/// However a text search configuration is spelled, the index reports the key it names
/// and the language it was given — and nothing else: the `status` is the SERVICE's
/// answer about the analyzer ("this field is returned by GetIndex"), so a status the
/// request carried is not echoed back.
///
/// The rows differ along everything the shape takes: how many configurations one
/// request carries, whether each names a language, the bounds of `MetadataKey`'s
/// modelled `length 1..63`, and a request that names a status of its own.
#[tokio::test]
async fn an_added_configuration_is_reported_with_the_status_the_service_assigns() {
    let rows: Vec<AddRow> = vec![
        (
            "one key with a language",
            json!([{ "metadataKey": TITLE, "language": "en" }]),
            vec![pair(TITLE, Some("en"))],
        ),
        (
            "one key with no language, which is the default standard analyzer",
            json!([{ "metadataKey": "summary" }]),
            vec![pair("summary", None)],
        ),
        (
            "two keys at once, one of them with a language",
            json!([
                { "metadataKey": "author", "language": "fr" },
                { "metadataKey": "abstract" },
            ]),
            vec![pair("abstract", None), pair("author", Some("fr"))],
        ),
        (
            "a key at each end of MetadataKey's modelled length range",
            json!([{ "metadataKey": "k" }, { "metadataKey": longest_key() }]),
            vec![pair("k", None), pair(&longest_key(), None)],
        ),
        (
            "a request that names a status of its own",
            json!([{ "metadataKey": TITLE, "language": "de", "status": ACTIVE }]),
            vec![pair(TITLE, Some("de"))],
        ),
    ];

    for (case, configurations, expected) in rows {
        let router = fixture().await;
        let arn = add(&router, &configurations).await;
        assert_eq!(
            arn,
            expected_index_arn(BUCKET, INDEX),
            "case {case:?}: the update must answer the index's own stored ARN"
        );

        let mut reported = reported_configurations(&router, &index_selector()).await;
        reported.sort_by(|left, right| left.0.cmp(&right.0));
        let actual_pairs: Vec<(String, Option<String>)> = reported
            .iter()
            .map(|(key, language, _)| (key.clone(), language.clone()))
            .collect();
        assert_eq!(
            actual_pairs, expected,
            "case {case:?}: the index must report the keys and languages it was given"
        );
        // The analyzer has just been asked for, so it is backfilling: the status is the
        // service's, whatever the request said.
        for (key, _, status) in &reported {
            assert_eq!(
                status.as_deref(),
                Some(BUILDING),
                "case {case:?}: the analyzer for {key:?} must start out {BUILDING}"
            );
        }

        // And it ends up serving queries, without anything asking it to.
        await_active(&router, case, &index_selector()).await;
    }
}

/// Every language the model's `LanguageCode` enum holds is accepted and reported back
/// against the key it was given for, up to the greatest number of configurations one
/// index carries.
#[tokio::test]
async fn every_modelled_language_is_accepted_and_reported() {
    let router = fixture().await;
    assert_eq!(
        EVERY_LANGUAGE.len(),
        MAX_CONFIGURATIONS,
        "the catalogue is as wide as the bound on one index's configurations"
    );
    let configurations: Vec<Value> = EVERY_LANGUAGE
        .iter()
        .map(|language| json!({ "metadataKey": format!("key-{language}"), "language": language }))
        .collect();
    add(&router, &json!(configurations)).await;

    let mut reported = reported_configurations(&router, &index_selector()).await;
    reported.sort_by(|left, right| left.0.cmp(&right.0));
    let expected: Vec<(String, Option<String>)> = {
        let mut pairs: Vec<(String, Option<String>)> = EVERY_LANGUAGE
            .iter()
            .map(|language| (format!("key-{language}"), Some((*language).to_string())))
            .collect();
        pairs.sort();
        pairs
    };
    assert_eq!(
        reported
            .iter()
            .map(|(key, language, _)| (key.clone(), language.clone()))
            .collect::<Vec<(String, Option<String>)>>(),
        expected,
        "every modelled language must be reported against its own key"
    );
}

/// A delete stops making the keys it names searchable and leaves every other
/// configuration alone; a delete naming a key the index does not make searchable
/// identifies no configuration to delete, so it is refused and the index is left as it
/// was.
#[tokio::test]
async fn a_delete_removes_only_the_keys_it_names() {
    let router = fixture().await;
    add(
        &router,
        &json!([
            { "metadataKey": TITLE, "language": "en" },
            { "metadataKey": "summary" },
            { "metadataKey": "author", "language": "pt" },
        ]),
    )
    .await;

    // (case, the keys the delete names, the status it answers, the keys the index must
    //  report afterwards)
    let rows: Vec<(&str, Value, u16, Vec<&str>)> = vec![
        (
            "a key the index makes searchable",
            json!([{ "metadataKey": "summary" }]),
            200,
            vec!["author", TITLE],
        ),
        (
            "the same key again, which the index no longer makes searchable",
            json!([{ "metadataKey": "summary" }]),
            400,
            vec!["author", TITLE],
        ),
        (
            "a key the index never made searchable",
            json!([{ "metadataKey": "never-configured" }]),
            400,
            vec!["author", TITLE],
        ),
        (
            "one searchable key beside one the index does not carry",
            json!([{ "metadataKey": TITLE }, { "metadataKey": "summary" }]),
            400,
            vec!["author", TITLE],
        ),
        (
            "two keys at once, both searchable",
            json!([{ "metadataKey": TITLE }, { "metadataKey": "author" }]),
            200,
            Vec::new(),
        ),
    ];

    for (case, keys, expected, remaining) in rows {
        let mut request = index_selector();
        request["delete"] = json!({ "textSearchConfigurations": keys });
        let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} {body}"
        );
        if expected == 200 {
            assert_eq!(
                body["indexArn"].as_str().unwrap_or_default(),
                expected_index_arn(BUCKET, INDEX),
                "case {case:?}: the update must answer the index's own stored ARN"
            );
        } else {
            assert_eq!(
                (
                    error_code(&body).as_str(),
                    message_of(&body).as_str(),
                    field_list(&body).as_slice()
                ),
                (
                    "ValidationException",
                    NOT_CONFIGURED,
                    [(
                        DELETE_CONFIGURATIONS_PATH.to_string(),
                        NOT_CONFIGURED.to_string()
                    )]
                    .as_slice()
                ),
                "case {case:?}: expected the modelled refusal naming the delete list, got {body}"
            );
        }
        let mut reported: Vec<String> = reported_configurations(&router, &index_selector())
            .await
            .into_iter()
            .map(|(key, _, _)| key)
            .collect();
        reported.sort();
        assert_eq!(
            reported,
            remaining
                .iter()
                .map(|key| (*key).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: only the keys an accepted delete named may be gone"
        );
    }
}

/// A CreateIndex that carries text search configurations creates them with the rest of
/// the index: the same keys, languages and service-assigned status a later update
/// would have written.
#[tokio::test]
async fn a_create_index_writes_the_configurations_it_carries() {
    let router = router();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;
    ok(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "dataType": "float32",
            "dimension": 2,
            "distanceMetric": "cosine",
            "metadataConfiguration": {
                "nonFilterableMetadataKeys": ["summary"],
                "textSearchConfigurations": [
                    { "metadataKey": TITLE, "language": "en" },
                    { "metadataKey": "summary" },
                ],
            },
        }),
    )
    .await;

    let body = ok(&router, "GetIndex", &index_selector()).await;
    assert_eq!(
        body["index"]["metadataConfiguration"]["nonFilterableMetadataKeys"],
        json!(["summary"]),
        "the non-filterable keys must be reported beside the searchable ones, got {body}"
    );
    let mut reported = reported_configurations(&router, &index_selector()).await;
    reported.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        reported,
        vec![
            (
                "summary".to_string(),
                None,
                Some(BUILDING.to_string())
            ),
            (
                TITLE.to_string(),
                Some("en".to_string()),
                Some(BUILDING.to_string())
            ),
        ],
        "a created index must report the configurations it was created with"
    );

    // The key the create made searchable is searchable once its analyzer is built: the
    // same capability an update's key gets, reached through the create.
    await_active(&router, "created with configurations", &index_selector()).await;
}

/// The three vectors the ranking cases search over: each carries a `title` to match on
/// and sits at a different distance from the query vector `[0.0]`.
///
/// `v-sailing` is the nearest by distance and carries the rare term; `v-dragons`
/// carries the shared term only; `v-cookbook` carries neither and is the farthest.
async fn with_vectors() -> MultiServiceRouter {
    let router = fixture().await;
    ok(
        &router,
        "PutVectors",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "vectors": [
                { "key": "v-sailing", "data": { "float32": [1.0] },
                  "metadata": { TITLE: "a quiet novel about sailing" } },
                { "key": "v-dragons", "data": { "float32": [2.0] },
                  "metadata": { TITLE: "a novel about dragons" } },
                { "key": "v-cookbook", "data": { "float32": [3.0] },
                  "metadata": { TITLE: "a cookbook" } },
            ],
        }),
    )
    .await;
    add(&router, &json!([{ "metadataKey": TITLE, "language": "en" }])).await;
    await_active(&router, "ranking fixture", &index_selector()).await;
    router
}

/// One query row: the case, the request, and the keys the query must report in order.
type QueryRow = (&'static str, Value, Vec<&'static str>);

/// A query text ranks the vectors by the relevance of the metadata they carry under the
/// key it names; a query vector ranks them by distance; a query that names both reports
/// the vectors either ranking puts first. A text query reports MATCHES, so a vector no
/// query text matched is not a result.
#[tokio::test]
async fn a_query_is_ranked_by_what_it_names() {
    let router = with_vectors().await;
    let rows: Vec<QueryRow> = vec![
        (
            "a rare term, which one title carries",
            json!({ "topK": 3, "queryTexts": [{ "text": "sailing", "metadataKey": TITLE }] }),
            vec!["v-sailing"],
        ),
        (
            "a term two titles carry",
            json!({ "topK": 3, "queryTexts": [{ "text": "novel", "metadataKey": TITLE }] }),
            vec!["v-dragons", "v-sailing"],
        ),
        (
            "a term no title carries",
            json!({ "topK": 3, "queryTexts": [{ "text": "umbrella", "metadataKey": TITLE }] }),
            Vec::new(),
        ),
        (
            "two query texts on the same key",
            json!({ "topK": 3, "queryTexts": [
                { "text": "sailing", "metadataKey": TITLE },
                { "text": "dragons", "metadataKey": TITLE },
            ] }),
            vec!["v-dragons", "v-sailing"],
        ),
        (
            "a topK narrower than the matches",
            json!({ "topK": 1, "queryTexts": [{ "text": "novel", "metadataKey": TITLE }] }),
            vec!["v-dragons"],
        ),
        (
            "a vector alone, which ranks by distance",
            json!({ "topK": 3, "queryVector": { "float32": [0.0] } }),
            vec!["v-sailing", "v-dragons", "v-cookbook"],
        ),
        (
            "a vector and a text together",
            json!({ "topK": 3, "queryVector": { "float32": [0.0] },
                    "queryTexts": [{ "text": "dragons", "metadataKey": TITLE }] }),
            vec!["v-dragons", "v-sailing", "v-cookbook"],
        ),
        (
            "a text query narrowed by a metadata filter",
            json!({ "topK": 3, "queryTexts": [{ "text": "novel", "metadataKey": TITLE }],
                    "filter": { TITLE: "a novel about dragons" } }),
            vec!["v-dragons"],
        ),
    ];

    for (case, body, expected) in rows {
        let mut request = index_selector();
        for (member, value) in body.as_object().expect("the row is an object") {
            request[member] = value.clone();
        }
        let answered = ok(&router, "QueryVectors", &request).await;
        let keys: Vec<String> = answered["vectors"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|vector| vector["key"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            keys,
            expected
                .iter()
                .map(|key| (*key).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected that ranking, got {answered}"
        );
    }
}

/// `returnScores` is what puts the scores in the response, and each member of them is
/// the one the query has: a relevance per searchable key queried and a fused score for
/// a text query, the distance for a query that named a vector.
#[tokio::test]
async fn the_scores_reported_are_the_ones_the_query_has() {
    let router = with_vectors().await;
    let mut request = index_selector();
    request["topK"] = json!(3);
    request["queryTexts"] = json!([{ "text": "sailing", "metadataKey": TITLE }]);

    // Off by default: the member is absent unless the query asked for it.
    let silent = ok(&router, "QueryVectors", &request).await;
    assert_eq!(
        silent["vectors"][0]["scores"],
        Value::Null,
        "scores must be absent unless the query asked for them, got {silent}"
    );

    request["returnScores"] = json!(true);
    let text_only = ok(&router, "QueryVectors", &request).await;
    let scores = text_only["vectors"][0]["scores"].clone();
    let relevance = scores["bm25Scores"][0]["score"].as_f64().unwrap_or(-1.0);
    assert_eq!(
        scores["bm25Scores"][0]["metadataKey"].as_str(),
        Some(TITLE),
        "a relevance must be reported against the key it was computed for, got {scores}"
    );
    assert!(
        relevance > 0.0,
        "case \"a matching text\": the relevance must be positive, got {scores}"
    );
    assert!(
        scores["fused"].as_f64().unwrap_or(-1.0) > 0.0,
        "case \"a matching text\": a text query must carry the score it was ranked by, \
         got {scores}"
    );
    assert_eq!(
        scores["vectorDistance"],
        Value::Null,
        "case \"a matching text\": a query that named no vector has no distance, got {scores}"
    );

    // With a query vector, the distance is reported too — under `scores` whether or not
    // `returnDistance` asked for the top-level member.
    request["queryVector"] = json!({ "float32": [0.0] });
    let hybrid = ok(&router, "QueryVectors", &request).await;
    let scores = hybrid["vectors"][0]["scores"].clone();
    assert!(
        scores["vectorDistance"].as_f64().is_some() && scores["fused"].as_f64().is_some(),
        "case \"a vector and a text\": both halves must be reported, got {scores}"
    );
    assert_eq!(
        hybrid["vectors"][0]["distance"],
        Value::Null,
        "case \"a vector and a text\": the top-level distance is returnDistance's, got {hybrid}"
    );
    request["returnDistance"] = json!(true);
    let both = ok(&router, "QueryVectors", &request).await;
    assert_eq!(
        both["vectors"][0]["distance"], both["vectors"][0]["scores"]["vectorDistance"],
        "the two places a distance is reported must agree, got {both}"
    );
}

/// One query text is bounded by the model: `QueryText$text` targets `QueryTextString`,
/// `@length` 1..1024 (`smithy_query(query="shape",shape="QueryText,QueryTextString")`), so
/// a text AT each published bound is served and one past either bound is refused before
/// the handler runs — which is what keeps the tokens a query contributes to the scoring
/// capped by the model rather than by the request's own size
/// (`crate::state::text_search::MAX_QUERY_TEXT_BYTES`).
#[tokio::test]
async fn a_query_text_is_bounded_at_its_modelled_length() {
    let router = with_vectors().await;
    // (case, the text, the status the service answers)
    let rows: Vec<(&str, String, u16)> = vec![
        ("at the bottom of the range", "a".to_string(), 200),
        (
            "at the top of the range",
            "a".repeat(service_com_amazonaws_s3vectors_s3vectors::state::text_search::MAX_QUERY_TEXT_BYTES),
            200,
        ),
        (
            "one character past the top",
            "a".repeat(
                service_com_amazonaws_s3vectors_s3vectors::state::text_search::MAX_QUERY_TEXT_BYTES
                    + 1,
            ),
            400,
        ),
        ("under the bottom of the range", String::new(), 400),
    ];

    for (case, text, expected) in rows {
        let mut request = index_selector();
        request["topK"] = json!(1);
        request["queryTexts"] = json!([{ "text": text, "metadataKey": TITLE }]);
        let (status, body) = call(&router, "QueryVectors", &request).await;
        assert_eq!(
            status,
            expected,
            "case {case:?} ({} characters): expected HTTP {expected}, got {status} {body}",
            text.chars().count()
        );
        if expected != 200 {
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: a text outside the modelled range is the modelled refusal, \
                 got {body}"
            );
        }
    }
}

/// One refusal row: the case, the operation, the request, the status and error code it
/// must answer, and the `fieldList` paths the body names.
type RefusalRow = (
    &'static str,
    &'static str,
    Value,
    u16,
    &'static str,
    Vec<&'static str>,
);

/// Every refusal of this surface: the rules the model cannot express, each answered as
/// the modelled 400 or 404 — and none of them leaves the index changed.
#[tokio::test]
async fn a_request_outside_the_rules_is_refused() {
    let router = fixture().await;
    add(&router, &json!([{ "metadataKey": TITLE, "language": "en" }])).await;

    // (case, operation, request, status, error code, the fieldList paths it names)
    let rows: Vec<RefusalRow> = vec![
        (
            "an update naming neither add nor delete",
            "UpdateMetadataConfiguration",
            index_selector(),
            400,
            "ValidationException",
            vec![REQUEST_PATH],
        ),
        (
            "an update naming both add and delete",
            "UpdateMetadataConfiguration",
            json!({
                "vectorBucketName": BUCKET,
                "indexName": INDEX,
                "add": { "textSearchConfigurations": [{ "metadataKey": "summary" }] },
                "delete": { "textSearchConfigurations": [{ "metadataKey": TITLE }] },
            }),
            400,
            "ValidationException",
            vec![REQUEST_PATH],
        ),
        (
            "an update of an index this bucket does not hold",
            "UpdateMetadataConfiguration",
            json!({
                "vectorBucketName": BUCKET,
                "indexName": "absent-index",
                "add": { "textSearchConfigurations": [{ "metadataKey": "summary" }] },
            }),
            404,
            "NotFoundException",
            Vec::new(),
        ),
        (
            "a query naming neither a vector nor any text",
            "QueryVectors",
            json!({ "vectorBucketName": BUCKET, "indexName": INDEX, "topK": 1 }),
            400,
            "ValidationException",
            Vec::new(),
        ),
        (
            "a query text naming a key the index does not make searchable",
            "QueryVectors",
            json!({ "vectorBucketName": BUCKET, "indexName": INDEX, "topK": 1,
                    "queryTexts": [{ "text": "sailing", "metadataKey": "summary" }] }),
            400,
            "ValidationException",
            vec!["queryTexts"],
        ),
    ];

    for (case, operation, request, status, code, paths) in rows {
        let (actual, body) = call(&router, operation, &request).await;
        assert_eq!(
            (actual, error_code(&body).as_str()),
            (status, code),
            "case {case:?}: expected {status} {code}, got {actual} {body}"
        );
        assert!(
            !message_of(&body).is_empty(),
            "case {case:?}: a refusal must say what was wrong, got {body}"
        );
        assert_eq!(
            field_list(&body)
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<String>>(),
            paths
                .iter()
                .map(|path| (*path).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected exactly those fieldList paths, got {body}"
        );
    }

    // Nothing above changed the one configuration the index carries.
    let reported: Vec<String> = reported_configurations(&router, &index_selector())
        .await
        .into_iter()
        .map(|(key, _, _)| key)
        .collect();
    assert_eq!(
        reported,
        vec![TITLE.to_string()],
        "a refused request must leave the index's configurations alone"
    );

    // Once the analyzer is built, a query on it is served.
    await_active(&router, "refusal suite", &index_selector()).await;
    let served = ok(
        &router,
        "QueryVectors",
        &json!({ "vectorBucketName": BUCKET, "indexName": INDEX, "topK": 1,
                 "queryTexts": [{ "text": "sailing", "metadataKey": TITLE }] }),
    )
    .await;
    assert!(
        served["vectors"].is_array(),
        "an ACTIVE analyzer must serve the query, got {served}"
    );
}

/// A query on a searchable key whose analyzer is still backfilling is refused: `BUILDING`
/// means it "isn't yet serving queries", so the query is not answered from a corpus the
/// analyzer has not read. Once the backfill is due the same query is served.
///
/// The refusal is asserted on the FIRST call after the add, so the assertion does not race
/// the backfill window, and the serving half waits for the status rather than for a span.
#[tokio::test]
async fn a_query_on_a_backfilling_analyzer_is_refused_until_it_is_active() {
    let router = fixture().await;
    let query = json!({ "vectorBucketName": BUCKET, "indexName": INDEX, "topK": 1,
                        "queryTexts": [{ "text": "sailing", "metadataKey": TITLE }] });

    add(&router, &json!([{ "metadataKey": TITLE, "language": "en" }])).await;
    let (status, body) = call(&router, "QueryVectors", &query).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "a {BUILDING} analyzer must refuse the query, got {status} {body}"
    );
    assert_eq!(
        field_list(&body)
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<String>>(),
        vec!["queryTexts".to_string()],
        "the refusal must name the input it is about, got {body}"
    );
    assert!(
        !message_of(&body).is_empty(),
        "a refusal must say what was wrong, got {body}"
    );

    await_active(&router, "backfilled analyzer", &index_selector()).await;
    let served = ok(&router, "QueryVectors", &query).await;
    assert!(
        served["vectors"].is_array(),
        "an {ACTIVE} analyzer must serve the same query, got {served}"
    );
}

/// An update is refused when the index is not in `ENHANCED` mode — "the vector index
/// must be in ENHANCED mode" — and when it would leave the index carrying more
/// configurations than the model's bound allows.
#[tokio::test]
async fn an_update_is_refused_outside_the_index_state_it_needs() {
    let (router, engine) = router_with_engine();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;
    // A bucket created before the date the model publishes for CLASSIC, so that mode is
    // open to its indexes and to its default (`crate::vector_lifecycle`).
    given_bucket_created_at(&engine, BUCKET, before_classic_cutoff());
    // A bucket whose default is CLASSIC gives the index it creates that mode: the modes
    // are `smithy_query(query="shape",shape="IndexMode")`'s two values.
    ok(
        &router,
        "PutVectorBucketDefaultIndexMode",
        &json!({ "vectorBucketName": BUCKET, "defaultIndexMode": "CLASSIC" }),
    )
    .await;
    ok(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
        }),
    )
    .await;

    let mut request = index_selector();
    request["add"] = json!({ "textSearchConfigurations": [{ "metadataKey": TITLE }] });
    let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "a CLASSIC index must refuse a text search configuration, got {status} {body}"
    );
    assert!(
        reported_configurations(&router, &index_selector())
            .await
            .is_empty(),
        "a refused update must leave the index with no configurations"
    );

    // The same rule on the CREATE path: an index that would be created CLASSIC cannot be
    // created with searchable keys either, and nothing is left behind when it is refused.
    let (status, body) = call(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": "classic-with-text",
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
            "metadataConfiguration": {
                "textSearchConfigurations": [{ "metadataKey": TITLE }],
            },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "a CLASSIC index must refuse being created with searchable keys, got {status} {body}"
    );
    let (status, body) = call(
        &router,
        "GetIndex",
        &json!({ "vectorBucketName": BUCKET, "indexName": "classic-with-text" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "NotFoundException"),
        "a refused create must leave no index behind, got {status} {body}"
    );

    // An ENHANCED index takes the bound's worth of configurations and refuses one more.
    ok(
        &router,
        "PutVectorBucketDefaultIndexMode",
        &json!({ "vectorBucketName": BUCKET, "defaultIndexMode": "ENHANCED" }),
    )
    .await;
    ok(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": "enhanced-index",
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
        }),
    )
    .await;
    let enhanced = json!({ "vectorBucketName": BUCKET, "indexName": "enhanced-index" });
    let full: Vec<Value> = (0..MAX_CONFIGURATIONS)
        .map(|index| json!({ "metadataKey": format!("key-{index}") }))
        .collect();
    let mut request = enhanced.clone();
    request["add"] = json!({ "textSearchConfigurations": full });
    ok(&router, "UpdateMetadataConfiguration", &request).await;
    assert_eq!(
        reported_configurations(&router, &enhanced).await.len(),
        MAX_CONFIGURATIONS,
        "the bound's worth of configurations must be accepted"
    );

    // One more key crosses the bound, and so does re-adding a key the index already
    // carries: a key carries at most one configuration, and one it already has is not
    // re-configurable through `add`.
    let mut request = enhanced.clone();
    request["add"] = json!({ "textSearchConfigurations": [{ "metadataKey": "one-too-many" }] });
    let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "a configuration past the bound must be refused, got {status} {body}"
    );
    assert_eq!(
        field_list(&body)
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<String>>(),
        vec![ADD_CONFIGURATIONS_PATH.to_string()],
        "the refusal must name the input list it is about, got {body}"
    );
    let mut request = enhanced.clone();
    request["add"] =
        json!({ "textSearchConfigurations": [{ "metadataKey": "key-0", "language": "es" }] });
    let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            message_of(&body).as_str()
        ),
        (400, "ValidationException", ALREADY_CONFIGURED),
        "re-adding a key the index already carries must be refused, got {status} {body}"
    );
    assert_eq!(
        field_list(&body),
        vec![(
            ADD_CONFIGURATIONS_PATH.to_string(),
            ALREADY_CONFIGURED.to_string()
        )],
        "the refusal must name the input list it is about, got {body}"
    );
    let languages: Vec<Option<String>> = reported_configurations(&router, &enhanced)
        .await
        .into_iter()
        .filter(|(key, _, _)| key == "key-0")
        .map(|(_, language, _)| language)
        .collect();
    assert_eq!(
        languages,
        vec![None],
        "a refused add must leave the stored configuration as it was"
    );
}

/// An `add` naming a metadata key the index already makes full-text searchable is
/// refused — "specify no more than one configuration for each metadata key" — whatever
/// else the request names, and the configuration it named keeps the language and the
/// analyzer status it already had: a refused add rebuilds nothing.
///
/// The rows differ along what the add carries beside the duplicate: how many keys, where
/// the duplicate sits in the list, whether it restates the stored language or names a
/// different one, and whether it also names keys the index does not carry.
#[tokio::test]
async fn an_add_naming_a_key_the_index_already_carries_is_refused() {
    let router = fixture().await;
    add(&router, &json!([{ "metadataKey": TITLE, "language": "en" }])).await;
    // The analyzer the first add asked for finishes backfilling, so the status a refused
    // add must not disturb is the serving one.
    await_active(&router, "the stored configuration", &index_selector()).await;

    // (case, the configurations the add names)
    let rows: Vec<(&str, Value)> = vec![
        (
            "the stored key with the language it already has",
            json!([{ "metadataKey": TITLE, "language": "en" }]),
        ),
        (
            "the stored key with a different language",
            json!([{ "metadataKey": TITLE, "language": "fr" }]),
        ),
        (
            "the stored key with no language at all",
            json!([{ "metadataKey": TITLE }]),
        ),
        (
            "the stored key first, beside a key the index does not carry",
            json!([{ "metadataKey": TITLE }, { "metadataKey": "summary" }]),
        ),
        (
            "the stored key last, beside two keys the index does not carry",
            json!([
                { "metadataKey": "summary" },
                { "metadataKey": "author", "language": "pt" },
                { "metadataKey": TITLE, "language": "de" },
            ]),
        ),
        (
            "one key the index does not carry, named twice in the same request",
            json!([
                { "metadataKey": "summary", "language": "en" },
                { "metadataKey": "summary" },
            ]),
        ),
        (
            "a key named twice beside one the index does not carry",
            json!([
                { "metadataKey": "author" },
                { "metadataKey": "summary" },
                { "metadataKey": "author", "language": "fr" },
            ]),
        ),
    ];

    for (case, configurations) in rows {
        let mut request = index_selector();
        request["add"] = json!({ "textSearchConfigurations": configurations });
        let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message_of(&body).as_str()
            ),
            (400, "ValidationException", ALREADY_CONFIGURED),
            "case {case:?}: expected the modelled refusal, got {status} {body}"
        );
        assert_eq!(
            field_list(&body),
            vec![(
                ADD_CONFIGURATIONS_PATH.to_string(),
                ALREADY_CONFIGURED.to_string()
            )],
            "case {case:?}: the refusal must name the input list it is about, got {body}"
        );
        // Nothing the refused request named was written, and the configuration it
        // duplicated still serves queries with the language it was given.
        assert_eq!(
            reported_configurations(&router, &index_selector()).await,
            vec![(
                TITLE.to_string(),
                Some("en".to_string()),
                Some(ACTIVE.to_string())
            )],
            "case {case:?}: a refused add must leave the index exactly as it was"
        );
    }

    // The rule is about what the index CARRIES: once the key is deleted, the same add is
    // accepted and the key is searchable again.
    let mut request = index_selector();
    request["delete"] = json!({ "textSearchConfigurations": [{ "metadataKey": TITLE }] });
    ok(&router, "UpdateMetadataConfiguration", &request).await;
    add(&router, &json!([{ "metadataKey": TITLE, "language": "fr" }])).await;
    assert_eq!(
        reported_configurations(&router, &index_selector())
            .await
            .into_iter()
            .map(|(key, language, _)| (key, language))
            .collect::<Vec<(String, Option<String>)>>(),
        vec![(TITLE.to_string(), Some("fr".to_string()))],
        "a key the index no longer carries must be addable again"
    );

    // The same rule on the CREATE path, which declares the same list: an index cannot be
    // created naming one metadata key twice either, and nothing is left behind.
    let created = crate::vector_lifecycle::router();
    ok(
        &created,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;
    let create = json!({
        "vectorBucketName": BUCKET,
        "indexName": "idx-duplicate",
        "dataType": "float32",
        "dimension": 1,
        "distanceMetric": "euclidean",
        "metadataConfiguration": {
            "textSearchConfigurations": [
                { "metadataKey": TITLE, "language": "en" },
                { "metadataKey": TITLE },
            ],
        },
    });
    let (status, body) = call(&created, "CreateIndex", &create).await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            message_of(&body).as_str()
        ),
        (400, "ValidationException", ALREADY_CONFIGURED),
        "a create naming one key twice must be refused, got {status} {body}"
    );
    assert_eq!(
        field_list(&body),
        vec![(
            "metadataConfiguration.textSearchConfigurations".to_string(),
            ALREADY_CONFIGURED.to_string()
        )],
        "the refusal must name the input list it is about, got {body}"
    );
    let (status, body) = call(
        &created,
        "GetIndex",
        &json!({ "vectorBucketName": BUCKET, "indexName": "idx-duplicate" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "NotFoundException"),
        "a refused create must leave no index behind, got {status} {body}"
    );
}

/// "Specify either add or delete, but not both": each half of that rule is refused as the
/// modelled `ValidationException` about the REQUEST — one `fieldList` entry whose path is
/// the empty string, because the fault is which members were named together rather than
/// anything wrong with one of them — and neither request changes the index.
#[tokio::test]
async fn an_update_must_name_exactly_one_of_add_and_delete() {
    let router = fixture().await;
    add(&router, &json!([{ "metadataKey": TITLE, "language": "en" }])).await;

    let both = json!({ "textSearchConfigurations": [{ "metadataKey": "summary" }] });
    let delete = json!({ "textSearchConfigurations": [{ "metadataKey": TITLE }] });
    // (case, the request, the sentence it must answer)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "both halves named",
            {
                let mut request = index_selector();
                request["add"] = both.clone();
                request["delete"] = delete.clone();
                request
            },
            Some(BOTH_UPDATES),
        ),
        (
            "both halves named, the add carrying no configuration at all",
            {
                let mut request = index_selector();
                request["add"] = json!({ "textSearchConfigurations": [] });
                request["delete"] = delete;
                request
            },
            Some(BOTH_UPDATES),
        ),
        // The other half of the rule: a request naming neither says nothing to update.
        // AWS publishes no sentence for it, so what is pinned is the rule the sentence
        // states — both members named, one of them required — and the refusal's shape.
        ("neither half named", index_selector(), None),
    ];

    for (case, request, sentence) in rows {
        let (status, body) = call(&router, "UpdateMetadataConfiguration", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal, got {status} {body}"
        );
        let message = message_of(&body);
        match sentence {
            Some(sentence) => assert_eq!(
                message, sentence,
                "case {case:?}: expected the refusal's sentence, got {body}"
            ),
            None => assert!(
                message != BOTH_UPDATES
                    && message.contains("add")
                    && message.contains("delete"),
                "case {case:?}: a refusal must state the rule in its own words, naming both \
                 input members, got {body}"
            ),
        }
        assert_eq!(
            field_list(&body),
            vec![(REQUEST_PATH.to_string(), message)],
            "case {case:?}: the refusal must name the request itself in fieldList, got {body}"
        );
        assert_eq!(
            reported_configurations(&router, &index_selector())
                .await
                .into_iter()
                .map(|(key, _, _)| key)
                .collect::<Vec<String>>(),
            vec![TITLE.to_string()],
            "case {case:?}: a refused update must leave the index alone"
        );
    }
}

/// Whenever an index reports a metadata configuration, BOTH of that structure's members
/// are on the wire: each is declared `@default []`
/// (`smithy_query(query="shape",shape="MetadataConfiguration")`), so the one the index
/// declares nothing for is reported as the empty list rather than omitted — a client
/// reading either list finds a list. An index declaring neither kind of key reports no
/// configuration at all, which is the member the model leaves optional.
///
/// The rows differ along which of the two kinds of keys the index was given, and by which
/// path they were written: on the create, and by a later update.
#[tokio::test]
async fn every_reported_metadata_configuration_carries_both_defaulted_lists() {
    // (case, the index's name, its metadataConfiguration at create, the keys a later add
    //  makes searchable, the two lists GetIndex must report)
    type ConfigurationRow = (
        &'static str,
        &'static str,
        Option<Value>,
        Option<Value>,
        Value,
        Value,
    );
    let rows: Vec<ConfigurationRow> = vec![
        (
            "searchable keys added by an update, no non-filterable keys",
            "idx-searchable",
            None,
            Some(json!([{ "metadataKey": TITLE, "language": "en" }])),
            json!([]),
            json!([TITLE]),
        ),
        (
            "non-filterable keys declared at create, nothing searchable",
            "idx-nonfilterable",
            Some(json!({ "nonFilterableMetadataKeys": ["note", "source"] })),
            None,
            json!(["note", "source"]),
            json!([]),
        ),
        (
            "both kinds declared at create",
            "idx-both",
            Some(json!({
                "nonFilterableMetadataKeys": ["note"],
                "textSearchConfigurations": [{ "metadataKey": TITLE }],
            })),
            None,
            json!(["note"]),
            json!([TITLE]),
        ),
        (
            "an empty non-filterable list at create",
            "idx-empty",
            Some(json!({ "nonFilterableMetadataKeys": [] })),
            None,
            json!([]),
            json!([]),
        ),
        (
            "non-filterable keys at create and searchable keys by a later update",
            "idx-grown",
            Some(json!({ "nonFilterableMetadataKeys": ["note"] })),
            Some(json!([{ "metadataKey": TITLE }])),
            json!(["note"]),
            json!([TITLE]),
        ),
    ];

    let router = router();
    ok(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await;

    for (case, index, configuration, added, non_filterable, searchable) in rows {
        let mut create = json!({
            "vectorBucketName": BUCKET,
            "indexName": index,
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
        });
        if let Some(configuration) = configuration {
            create["metadataConfiguration"] = configuration;
        }
        ok(&router, "CreateIndex", &create).await;
        let selector = json!({ "vectorBucketName": BUCKET, "indexName": index });
        if let Some(added) = added {
            let mut request = selector.clone();
            request["add"] = json!({ "textSearchConfigurations": added });
            ok(&router, "UpdateMetadataConfiguration", &request).await;
        }

        let reported = ok(&router, "GetIndex", &selector).await["index"]
            ["metadataConfiguration"]
            .clone();
        assert_eq!(
            reported["nonFilterableMetadataKeys"], non_filterable,
            "case {case:?}: the non-filterable keys must be reported as the modelled \
             list, got {reported}"
        );
        assert_eq!(
            reported["textSearchConfigurations"]
                .as_array()
                .map(|configurations| configurations
                    .iter()
                    .map(|configuration| configuration["metadataKey"].clone())
                    .collect::<Vec<Value>>())
                .map(Value::Array)
                .unwrap_or(Value::Null),
            searchable,
            "case {case:?}: the searchable keys must be reported as the modelled list, \
             got {reported}"
        );
    }

    // An index declaring neither kind of key reports no configuration structure at all:
    // `Index$metadataConfiguration` is neither required nor defaulted.
    ok(
        &router,
        "CreateIndex",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": "idx-plain",
            "dataType": "float32",
            "dimension": 1,
            "distanceMetric": "euclidean",
        }),
    )
    .await;
    let plain = ok(
        &router,
        "GetIndex",
        &json!({ "vectorBucketName": BUCKET, "indexName": "idx-plain" }),
    )
    .await;
    assert_eq!(
        plain["index"].get("metadataConfiguration"),
        None,
        "an index declaring neither kind of key must report no configuration, got {plain}"
    );
}
