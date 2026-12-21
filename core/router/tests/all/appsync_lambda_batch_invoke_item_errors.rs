// SPDX-License-Identifier: CC0-1.0

//! An AppSync GraphQL API whose batched Lambda resolver answers a LIST its siblings are read
//! from — one element each, or a list whose length misses the batch altogether — end to end over
//! the real `MultiServiceRouter`, with AppSync, Lambda, IAM and CloudFormation mounted on one
//! engine.
//!
//! RULE — each element of a batched (`BatchInvoke`) Lambda answer is the ANSWER of the one
//! sibling it belongs to: an element reporting an error of its own item (`errorMessage`, with
//! `errorType` naming its class) is the one sibling that did not resolve, reported as exactly one
//! GraphQL error of that sibling's own path carrying the element's own class and sentence, while
//! every OTHER sibling of the same invocation resolves from its own element as though nothing had
//! failed — through the step's own definition, which is handed the element as its `ctx.result`,
//! or, where the step carries no definition, from the `data` the per-item envelope carries. The
//! answer is HTTP 200 either way.
//!
//! RULE — that reading is only possible where the answer MATCHES THE BATCH IN SIZE AND ORDER, so
//! an answer whose length is anything other than the number of resolutions the invocation merged
//! resolves NO sibling of it: every merged field is null, and each is reported as one error of
//! its own path whose class is the one a Lambda invocation that could not be made carries and
//! whose sentence states the size the answer had to be and the size it was — the two sizes being
//! the only part of it that is not fixed text.
//!
//! Three services have to agree for the rules to hold — Lambda runs the function, IAM holds the
//! data source's service role, and AppSync publishes the endpoint, merges the resolutions and
//! applies the answer — so this is the suite that can pin them.
//!
//! The rows span what the rules generalise over: the FORM the batched definition is written in
//! (APPSYNC_JS code, VTL mapping templates, and no definition at all — the Direct Lambda
//! resolver), how many siblings one invocation merges, WHICH of them failed (the first, one in
//! the middle, the last, none of them, and every one of them), and — for the length rule — how
//! the answer's length misses the batch's (one fewer, one more, and nothing at all).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// How a suite of this target drives those services, how a handler written out here comes to be
// invocable, and how a data source's service role comes to exist: this target's ONE reading of
// each, asked rather than copied.
use crate::appsync_lambda_data_source_and_authorizer::{
    allowing, appsync_ok, create_function, create_role,
};

/// The path a GraphQL API's `GRAPHQL` endpoint serves.
const GRAPHQL_PATH: &str = "/graphql";

/// How long a case waits for a transition the clock owes, and how often it looks again. Both are
/// generous: what is under test is the transition, never how fast this host reaches it.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The data sources every resolver here resolves against: the function, and the one that is "no
/// data source" at all, which the parent list resolves against.
const DATA_SOURCE: &str = "handler";
const LOCAL_DATA_SOURCE: &str = "local";

/// "The maximum batching size for a resolver" (`Resolver$maxBatchSize`) every batched resolver
/// here configures: past every row's sibling count, so each row is ONE invocation.
const MAX_BATCH_SIZE: i32 = 10;

/// The class the handler reports for the item a row asks it to fail.
const ITEM_ERROR_TYPE: &str = "ItemNotFound";

/// The marker in an id that asks the handler to fail that item.
const FAILING_MARKER: &str = "fail";

/// The markers in an id that ask the handler to answer the WHOLE batch with a list of the wrong
/// length: one element short of the batch, one past it, and no element at all.
const SHORT_MARKER: &str = "short";
const EXTRA_MARKER: &str = "extra";
const EMPTY_MARKER: &str = "nothing";

/// The class AppSync reports an invocation of a Lambda data source it could not make under, which
/// is the class an answer that resolved no sibling of its batch is reported with.
const INVOCATION_ERROR_TYPE: &str = "Lambda:IllegalArgument";

/// The schema every API of this suite is created with: a list field taking the ids its parents
/// are made of, and one batched child field per definition form.
const SCHEMA: &str = "type Detail {\n  forId: String\n  batchLen: Int\n}\n\
                      \n\
                      type Post {\n  id: String\n  detail: Detail\n  \
                      vtlDetail: Detail\n  directDetail: Detail\n}\n\
                      \n\
                      type Query {\n  posts(ids: [ID!]!): [Post]\n}\n";

/// The handler every resolver of this suite invokes.
///
/// It answers from the EVENT alone: a batched invocation is a LIST of one event per merged
/// resolution, and each element of the answer is the per-item envelope AppSync documents —
/// `data`, beside the `errorMessage`/`errorType` an item that failed is reported under, which an
/// item that did not fail carries as nulls. The id of the item an event is about is the one the
/// payload a definition rendered names, or — for a Direct Lambda resolver, whose event is the
/// field's whole context document — the `id` of the parent the field is being resolved for. The
/// `batchLen` each item's data carries is the LENGTH of the event list, so it is what proves how
/// many resolutions one invocation merged.
///
/// Where one of the batch's own events carries a LENGTH marker, the handler answers that whole
/// invocation with a list of the wrong length instead — one element short of the batch, one past
/// it, or no element at all — which is how an answer that cannot be read one element per sibling
/// is produced.
const BATCH_HANDLER: &str = r#"
def _for_id(item):
    item = item or {}
    if "forId" in item:
        return item["forId"]
    return ((item.get("source") or {}).get("id"))


def _answered(item, size):
    for_id = _for_id(item)
    if "fail" in str(for_id):
        return {
            "data": None,
            "errorMessage": "item " + str(for_id) + " could not be read",
            "errorType": "ItemNotFound",
        }
    return {
        "data": {"forId": for_id, "batchLen": size},
        "errorMessage": None,
        "errorType": None,
    }


def _shaped(event, answers):
    markers = " ".join(str(_for_id(item)) for item in event)
    if "short" in markers:
        return answers[:-1]
    if "extra" in markers:
        return answers + answers[-1:]
    if "nothing" in markers:
        return []
    return answers


def handler(event, context):
    if isinstance(event, list):
        return _shaped(event, [_answered(item, len(event)) for item in event])
    return [_answered(event, 1)]
"#;

/// The parent list's definition: it ends its own request half with the parents the document's
/// `ids` argument names, so no data source stands between the document and the batched children.
const PARENTS_CODE: &str = "export function request(ctx) {\n  \
                            runtime.earlyReturn(ctx.args.ids.map((id) => ({id})));\n}\n\
                            export function response(ctx) {\n  return ctx.result;\n}\n";

/// The APPSYNC_JS form of a batched child: its payload is the parent it is resolved FOR, so one
/// invocation carries one payload per sibling parent, and its response half renders the field
/// from the element the invocation answered for it — the `data` the per-item envelope carries.
const CHILD_CODE: &str = "export function request(ctx) {\n  \
                          return {operation: 'BatchInvoke', \
                          payload: {forId: ctx.source.id}};\n}\n\
                          export function response(ctx) {\n  return ctx.result.data;\n}\n";

/// The same definition written as VTL MAPPING TEMPLATES, which is the other form a definition
/// takes. Source for the request object's members: the request object of a Lambda data source
/// (`version`, `operation`, `payload`) in the AppSync resolver mapping-template reference.
const CHILD_REQUEST_TEMPLATE: &str = r#"{"version": "2018-05-29", "operation": "BatchInvoke", "payload": {"forId": $util.toJson($ctx.source.id)}}"#;
const CHILD_RESPONSE_TEMPLATE: &str = "$util.toJson($ctx.result.data)";

/// The whole emulator over ONE engine, exactly as `core/router/src/lib.rs` assembles it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // Request authentication is off in this target: what a graded call pins is what the endpoint
    // ANSWERS, never signature verification.
    router.set_request_authentication(false);
    router
}

/// One created GraphQL API: where it is served, and a live API key.
struct Api {
    /// The URL the API publishes for its `GRAPHQL` endpoint, which is what a client POSTs to.
    graphql_uri: String,
    api_key: String,
}

/// Create one API with [`SCHEMA`], the `AWS_LAMBDA` data source that invokes `function_arn` under
/// `role_arn`, the local data source the parent list resolves against, and one batched child
/// resolver per definition form.
async fn create_api(
    router: &MultiServiceRouter,
    name: &str,
    function_arn: &str,
    role_arn: &str,
) -> Api {
    let created = appsync_ok(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": name, "authenticationType": "API_KEY"})),
    )
    .await;
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql_uri = api["uris"]["GRAPHQL"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        graphql_uri.ends_with(GRAPHQL_PATH) && graphql_uri.contains("127.0.0.1:"),
        "setup: uris.GRAPHQL must be a URL this emulator serves, got {graphql_uri:?}"
    );
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/schemacreation"),
        Some(json!({"definition": ::aws_smithy_types::base64::encode(SCHEMA)})),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let settled = appsync_ok(
            router,
            "GET",
            &format!("/v1/apis/{api_id}/schemacreation"),
            None,
        )
        .await;
        if settled["status"].as_str() == Some("SUCCESS") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the schema creation must be performed, last read {settled}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AWS_LAMBDA",
            "serviceRoleArn": role_arn,
            "lambdaConfig": {"lambdaFunctionArn": function_arn},
        })),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": LOCAL_DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "posts",
            "kind": "UNIT",
            "dataSourceName": LOCAL_DATA_SOURCE,
            "code": PARENTS_CODE,
            "runtime": {"name": "APPSYNC_JS", "runtimeVersion": "1.0.0"},
        })),
    )
    .await;
    // One batched child per definition FORM: APPSYNC_JS code, VTL mapping templates, and the
    // Direct Lambda resolver, which carries no definition at all.
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Post/resolvers"),
        Some(json!({
            "fieldName": "detail",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "maxBatchSize": MAX_BATCH_SIZE,
            "code": CHILD_CODE,
            "runtime": {"name": "APPSYNC_JS", "runtimeVersion": "1.0.0"},
        })),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Post/resolvers"),
        Some(json!({
            "fieldName": "vtlDetail",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "maxBatchSize": MAX_BATCH_SIZE,
            "requestMappingTemplate": CHILD_REQUEST_TEMPLATE,
            "responseMappingTemplate": CHILD_RESPONSE_TEMPLATE,
        })),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Post/resolvers"),
        Some(json!({
            "fieldName": "directDetail",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "maxBatchSize": MAX_BATCH_SIZE,
        })),
    )
    .await;
    let key = appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    Api {
        graphql_uri,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// POST one GraphQL document to the URL the API PUBLISHED, as a client does, carrying the API's
/// own key: the host, the port and the path all come from `uris.GRAPHQL` rather than from
/// anything this suite knows.
async fn post_published(case: &str, api: &Api, body: &Value) -> (u16, Value) {
    crate::appsync_lambda_data_source_and_authorizer::post_published_uri(
        case,
        &api.graphql_uri,
        body,
        &[("x-api-key", api.api_key.clone())],
    )
    .await
}

/// The `errors` a result reports, as the `(errorType, message, path)` each entry states.
fn reported_errors(answered: &Value) -> Vec<(String, String, Value)> {
    answered["errors"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["errorType"].as_str().unwrap_or_default().to_string(),
                        entry["message"].as_str().unwrap_or_default().to_string(),
                        entry["path"].clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The ids one row's parents are made of, and which of those items the handler fails: the rows
/// differ along how many siblings one invocation merges and WHERE among them the failing item
/// sits.
const ROWS: &[(&str, &[&str])] = &[
    ("two siblings, the second item failing", &["p-one", "fail-two"]),
    ("two siblings, the first item failing", &["fail-one", "p-two"]),
    (
        "four siblings, one item in the middle failing",
        &["p-one", "p-two", "fail-three", "p-four"],
    ),
    (
        "four siblings, the last item failing",
        &["p-one", "p-two", "p-three", "fail-four"],
    ),
    (
        "three siblings, no item failing",
        &["p-one", "p-two", "p-three"],
    ),
    (
        "three siblings, every item failing",
        &["fail-one", "fail-two", "fail-three"],
    ),
];

/// The batched child field each definition FORM is written for, and what a failing assertion
/// calls that form.
const FORMS: [(&str, &str); 3] = [
    ("a definition written in APPSYNC_JS code", "detail"),
    ("a definition written in mapping templates", "vtlDetail"),
    ("no definition at all, a Direct Lambda resolver", "directDetail"),
];

/// RULE: a per-element error of a batched Lambda answer isolates the sibling whose element
/// reported it — that sibling alone resolves to nothing and is reported as one error of its own
/// path, carrying the element's own class and sentence, and every other sibling of the invocation
/// resolves from its own element.
#[tokio::test]
async fn a_batch_item_error_isolates_the_sibling_whose_element_reported_it() {
    let router = build_router();
    let function = create_function(&router, "batch-item-errors-handler", BATCH_HANDLER).await;
    let role = create_role(
        &router,
        "appsync-batch-item-errors",
        &allowing("lambda:InvokeFunction"),
    )
    .await;
    let api = create_api(&router, "batch-item-errors", &function, &role).await;

    for (form, field) in FORMS {
        for (row, ids) in ROWS {
            let case = format!("{form}: {row}");
            let case = case.as_str();
            let query = format!(
                "query Batched($ids: [ID!]!) {{ posts(ids: $ids) \
                 {{ id {field} {{ forId batchLen }} }} }}"
            );
            let (status, answered) =
                post_published(case, &api, &json!({"query": query, "variables": {"ids": ids}}))
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {answered}"
            );
            // Every sibling of one invocation: the item that failed resolves to nothing, and
            // each other resolves from its own element, whose `batchLen` is the length of the
            // one event list all of them travelled in.
            let merged = i64::try_from(ids.len()).unwrap_or_default();
            let expected: Vec<Value> = ids
                .iter()
                .map(|id| match id.contains(FAILING_MARKER) {
                    true => json!({"id": id, field: null}),
                    false => json!({"id": id, field: {"forId": id, "batchLen": merged}}),
                })
                .collect();
            assert_eq!(
                answered["data"],
                json!({"posts": expected}),
                "case {case:?}: expected every sibling but the failing one to resolve from its \
                 own element of one invocation, got {answered}"
            );
            // One error per element that reported one, on that element's own sibling's path,
            // with the class and the sentence the element itself carried.
            let expected_errors: Vec<(String, String, Value)> = ids
                .iter()
                .enumerate()
                .filter(|(_, id)| id.contains(FAILING_MARKER))
                .map(|(at, id)| {
                    (
                        ITEM_ERROR_TYPE.to_string(),
                        format!("item {id} could not be read"),
                        json!(["posts", at, field]),
                    )
                })
                .collect();
            let reported = reported_errors(&answered);
            assert_eq!(
                reported, expected_errors,
                "case {case:?}: expected one error per failing item, on its own sibling's path, \
                 got {reported:?} in {answered}"
            );
        }
    }
}

/// The rows a batched answer of the WRONG LENGTH is pinned over: what a failing assertion calls
/// the row, the ids its parents are made of (one of them carrying the marker that shapes the
/// answer), and the length the handler answers that batch with. They differ along how the
/// answer's length misses the batch's — one fewer, one more, and nothing at all — and along the
/// batch's own size.
const LENGTH_ROWS: &[(&str, &[&str], usize)] = &[
    (
        "three siblings answered with one element fewer",
        &["p-one", "p-two", "short-three"],
        2,
    ),
    (
        "two siblings answered with one element more",
        &["extra-one", "p-two"],
        3,
    ),
    (
        "four siblings answered with no element at all",
        &["nothing-one", "p-two", "p-three", "p-four"],
        0,
    ),
];

/// The sentence AppSync states a batched answer whose length misses the batch with, of which only
/// the two sizes are not fixed text: `expected` is the number of resolutions the invocation
/// merged and `answered` is the length of the list the function returned. Source for the wording:
/// AppSync's Lambda-resolver batching guide
/// (<https://docs.aws.amazon.com/appsync/latest/devguide/tutorial-lambda-resolvers.html>).
fn size_and_order_message(expected: usize, answered: usize) -> String {
    format!(
        "Response from Lambda for Batch invocation must match in size and order the given input \
         batch. Expected list of size {expected} but got a list of size {answered} instead."
    )
}

/// RULE: a batched Lambda answer has to match the batch IN SIZE AND ORDER, so an answer of any
/// other length resolves no sibling of the invocation: every merged field is null and each is
/// reported as one error of its own path, under the class a Lambda invocation that could not be
/// made carries, stating the size the answer had to be and the size it was.
#[tokio::test]
async fn a_batched_answer_of_the_wrong_length_fails_every_sibling_with_both_sizes() {
    let router = build_router();
    let function = create_function(&router, "batch-length-handler", BATCH_HANDLER).await;
    let role = create_role(
        &router,
        "appsync-batch-length",
        &allowing("lambda:InvokeFunction"),
    )
    .await;
    let api = create_api(&router, "batch-length", &function, &role).await;

    for (form, field) in FORMS {
        for (row, ids, answered_length) in LENGTH_ROWS {
            let case = format!("{form}: {row}");
            let case = case.as_str();
            assert!(
                ids.iter().any(|id| id.contains(SHORT_MARKER)
                    || id.contains(EXTRA_MARKER)
                    || id.contains(EMPTY_MARKER)),
                "case {case:?}: the row must carry a marker that shapes the answer, got {ids:?}"
            );
            let query = format!(
                "query Batched($ids: [ID!]!) {{ posts(ids: $ids) \
                 {{ id {field} {{ forId batchLen }} }} }}"
            );
            let (status, answered) =
                post_published(case, &api, &json!({"query": query, "variables": {"ids": ids}}))
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {answered}"
            );
            // No sibling of the invocation resolved: the parents themselves are still reported,
            // and the batched field of every one of them is null.
            let expected: Vec<Value> = ids
                .iter()
                .map(|id| json!({"id": id, field: null}))
                .collect();
            assert_eq!(
                answered["data"],
                json!({"posts": expected}),
                "case {case:?}: expected every batched sibling to resolve to null, got {answered}"
            );
            // One error per merged sibling, on that sibling's own path, each stating the size the
            // answer had to be (the batch) and the size it was.
            let message = size_and_order_message(ids.len(), *answered_length);
            let expected_errors: Vec<(String, String, Value)> = (0..ids.len())
                .map(|at| {
                    (
                        INVOCATION_ERROR_TYPE.to_string(),
                        message.clone(),
                        json!(["posts", at, field]),
                    )
                })
                .collect();
            let reported = reported_errors(&answered);
            assert_eq!(
                reported, expected_errors,
                "case {case:?}: expected one error per merged sibling naming both sizes, got \
                 {reported:?} in {answered}"
            );
        }
    }
}
