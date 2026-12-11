// SPDX-License-Identifier: CC0-1.0

//! How LARGE an item a resolver may write through an `AMAZON_DYNAMODB` data source, driven over
//! the socket the API publishes and read back through the table's own service.
//!
//! The rule these cases assert, one level above the recorded case (one versioned APPSYNC_JS put
//! sized a few hundred bytes under DynamoDB's item limit, which has to be stored):
//!
//! > The only size ceiling on a write a resolver builds for an `AMAZON_DYNAMODB` data source is
//! > the CALLED service's own per-item limit — 400 KB, counted as the attribute names plus the
//! > attribute values of the whole item, the `_version` and `_lastChangedAt` a versioned data
//! > source injects included. An item under it is written and answered whatever its size; an
//! > item over it is refused BY that service, so the field reports that service's own class
//! > (`DynamoDB:DynamoDbException`) and sentence inside the envelope the relayed call is
//! > reported in, with the field nulled and nothing stored under its key. No ceiling of the
//! > resolver runtime — of the value a half builds, or of the answer it returns — gates such a
//! > write.
//!
//! The rows span what the rule generalises over: the SIZE of the item, from a few bytes up to
//! and past the limit — one of them sized just past the ceiling a value of the runtime used to
//! be held to, one at the headroom AWS's versioned-data-sources guide advises leaving for the
//! injected metadata, one exactly AT the limit (legal on its own, which the same item written
//! DIRECTLY through DynamoDB proves, and which only the injected metadata pushes over) and one
//! past it on its own.
//!
//! Two services have to agree for any of it to hold — DynamoDB holds the table and the limit,
//! IAM the data source's role — so every write is read back through DynamoDB's OWN reader: an
//! item that did not reach that service cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_dynamodb_conditional_and_delta_log::create_table;
use crate::graphql_api_iam_realtime_dynamodb_flow::{create_role, dynamodb, emulator};
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, post_graphql, GraphqlApi, REGION,
};

/// The base table every resolver of this suite writes, and its one key attribute.
const TABLE: &str = "appsync-sized-crates";
const KEY_ATTRIBUTE: &str = "id";

/// The delta sync table the versioned data source logs its accepted writes to, and the two
/// attributes such a log is keyed by.
const DELTA_TABLE: &str = "appsync-sized-crates-delta";
const DELTA_PARTITION_KEY: &str = "ds_pk";
const DELTA_SORT_KEY: &str = "ds_sk";

/// The name of the versioned `AMAZON_DYNAMODB` data source every resolver is bound to, and how
/// long its log and its tombstones are retained, in minutes
/// (`DeltaSyncConfig$baseTableTTL`/`deltaSyncTableTTL`): the suite's own choice, long enough
/// that nothing it writes is reapable while a case reads it.
const DATA_SOURCE: &str = "crates";
const RETENTION_MINUTES: i64 = 60;

/// The `runtime` every resolver of this suite is defined under. Source: `AppSyncRuntime`'s own
/// values (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The attribute the resolver fills, and the mutation field it is written through.
const PAYLOAD_ATTRIBUTE: &str = "cargo";
const FIELD: &str = "pack";

/// The system attributes a versioned data source owns on every item it writes.
const VERSION_ATTRIBUTE: &str = "_version";
const LAST_CHANGED_AT_ATTRIBUTE: &str = "_lastChangedAt";

/// The limit that governs this path: "the maximum item size in DynamoDB is 400 KB", counted
/// over "the length of its attribute name … plus the length of the attribute value" for every
/// attribute of the item (the DynamoDB Developer Guide's service quotas, "Item sizes", the same
/// bound that service's own writers hold an item to).
const ITEM_LIMIT: usize = 400 * 1024;

/// The headroom AWS's versioned-data-sources guide advises leaving under that limit for the
/// `_version` and `_lastChangedAt` AppSync injects (about 500 bytes plus the size of the key):
/// the distance from the limit the recorded put is sized at.
const ADVISED_HEADROOM: usize = 600;

/// The ceiling a value built inside the resolver runtime used to be held to, which is no bound
/// of this path at all: a row is sized just past it, because an item of that size is well
/// inside the limit above and has to be written.
const RUNTIME_VALUE_CEILING: usize = 256 * 1024;

/// The `errorType` a refusal the CALLED service answered is reported under: that service, and
/// the class of the exception its client raised — its BASE exception, because that service's
/// model declares no error of its own for a request it could not accept.
const REFUSED_ERROR_TYPE: &str = "DynamoDB:DynamoDbException";

/// The sentence DynamoDB refuses an oversized item with, and the clause the relayed call is
/// reported in: which service answered, with what status, and under which request id — the id
/// itself is that one call's own and is the only part that varies.
const ITEM_SIZE_EXCEEDED: &str = "Item size has exceeded the maximum allowed size";
const RELAYED_CLAUSE: &str = " (Service: DynamoDb, Status Code: 400, Request ID: ";

/// The first version a versioned write stamps onto the item it creates.
const FIRST_VERSION: i64 = 1;

/// The schema every API of this suite is created with: the mutation is asked for a FILL rather
/// than for the payload itself, so a case drives it with a size and the request half builds the
/// attribute of that size inside the runtime.
const SCHEMA: &str = "schema { query: Query mutation: Mutation }\n\
     \n\
     type Crate {\n  id: ID!\n  _version: Int\n  _lastChangedAt: Float\n}\n\
     \n\
     type Query {\n  noop: String\n}\n\
     \n\
     type Mutation {\n  pack(id: ID!, fill: Int!): Crate\n}\n";

/// The resolver every case drives: its request half builds the item with the DynamoDB helper
/// module AppSync publishes, and its response half re-raises what the data source answered —
/// its sentence and its class — so a refusal the called service made is the error of the field.
const CODE: &str = "import { util } from '@aws-appsync/utils';\n\
     import { put } from '@aws-appsync/utils/dynamodb';\n\
     \n\
     export function request(ctx) {\n  \
     const filled = 'q'.repeat(ctx.args.fill);\n  \
     return put({ key: { id: ctx.args.id }, item: { cargo: filled } });\n}\n\
     \n\
     export function response(ctx) {\n  \
     if (ctx.error) {\n    util.error(ctx.error.message, ctx.error.type);\n  }\n  \
     return ctx.result;\n}\n";

/// The selection every case makes of the item it wrote.
const SELECTION: &str = "{ id _version _lastChangedAt }";

/// One case: what it is called, how many bytes the item would occupy BEFORE the versioned
/// metadata is injected, and whether the called service accepts an item of that size once that
/// metadata is on it.
struct Row<'a> {
    case: &'a str,
    item_bytes: usize,
    stored: bool,
}

/// RULE: an item under the called service's per-item limit is written whatever its size, and one
/// over it is refused by that service — never by a ceiling of the resolver runtime.
#[tokio::test]
async fn only_the_called_services_item_limit_bounds_a_resolvers_write() {
    let suite = setup("sizes").await;
    // Every row is sized by the DISTANCE from the limit, so what each case states is the rule's
    // own term rather than a recorded number.
    let rows = [
        Row {
            case: "a few bytes",
            item_bytes: 64,
            stored: true,
        },
        Row {
            case: "just past the ceiling a runtime value used to be held to",
            item_bytes: RUNTIME_VALUE_CEILING + 1,
            stored: true,
        },
        Row {
            case: "the headroom the guide advises left under the limit",
            item_bytes: ITEM_LIMIT - ADVISED_HEADROOM,
            stored: true,
        },
        Row {
            case: "exactly at the limit, which the injected metadata pushes past it",
            item_bytes: ITEM_LIMIT,
            stored: false,
        },
        Row {
            case: "past the limit on its own",
            item_bytes: ITEM_LIMIT + 1,
            stored: false,
        },
    ];

    let document =
        format!("mutation P($id: ID!, $n: Int!) {{ {FIELD}(id: $id, fill: $n) {SELECTION} }}");
    for (at, row) in rows.iter().enumerate() {
        let Row {
            case,
            item_bytes,
            stored,
        } = row;
        // Every id is the same length, so one fill states one item size whichever key it is
        // written under.
        let id = format!("crate-{at}");
        let fill = fill_for(*item_bytes, &id);
        let body = posted(
            &suite.api,
            case,
            &document,
            json!({"id": &id, "n": fill}),
        )
        .await;
        if *stored {
            assert_eq!(
                (errors(&body), body["data"][FIELD][VERSION_ATTRIBUTE].as_i64()),
                (Vec::<Value>::new(), Some(FIRST_VERSION)),
                "case {case:?}: an item of {item_bytes} bytes is inside the limit and must be \
                 written as the item's first version, got {body}"
            );
            let held = stored_row(&suite.router, &id).await;
            assert_eq!(
                (
                    held[VERSION_ATTRIBUTE]["N"].as_str(),
                    held[LAST_CHANGED_AT_ATTRIBUTE]["N"].is_string(),
                    held[PAYLOAD_ATTRIBUTE]["S"].as_str().map(str::len),
                ),
                (
                    Some(FIRST_VERSION.to_string().as_str()),
                    true,
                    Some(fill_as_usize(fill)),
                ),
                "case {case:?}: expected the stored item at version {FIRST_VERSION} with its \
                 moment of change and the whole payload, got {held}"
            );
            assert_eq!(
                logged(&suite.router, &id).await.len(),
                1,
                "case {case:?}: an accepted write appends one record to the delta log"
            );
            continue;
        }
        refused(case, &body);
        assert_eq!(
            stored_row(&suite.router, &id).await,
            Value::Null,
            "case {case:?}: a refused write stores nothing under its key"
        );
        assert_eq!(
            logged(&suite.router, &id).await,
            Vec::<Value>::new(),
            "case {case:?}: a refused write appends no record to the delta log"
        );
    }
}

/// RULE, the half of it the case above cannot show on its own: the item sized exactly AT the
/// limit is one the called service STORES when nothing is injected into it, so what refuses the
/// resolver's write of that item is the metadata the versioned data source adds and not the
/// size the resolver asked for.
#[tokio::test]
async fn the_item_only_the_injected_metadata_pushes_over_is_legal_on_its_own() {
    let suite = setup("directly").await;
    let case = "the same item written directly through the table's own service";
    let id = "direct-00";
    let fill = fill_for(ITEM_LIMIT, id);
    dynamodb(
        &suite.router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {
                KEY_ATTRIBUTE: {"S": id},
                PAYLOAD_ATTRIBUTE: {"S": "q".repeat(fill_as_usize(fill))},
            },
        }),
    )
    .await;
    let held = stored_row(&suite.router, id).await;
    assert_eq!(
        held[PAYLOAD_ATTRIBUTE]["S"].as_str().map(str::len),
        Some(fill_as_usize(fill)),
        "case {case:?}: an item of {ITEM_LIMIT} bytes is stored whole by the table's own writer"
    );

    // The very same size, through the versioned resolver: the `_version` and `_lastChangedAt`
    // it injects take the item past the limit, and the refusal is the called service's.
    let through = posted(
        &suite.api,
        case,
        &format!("mutation P($id: ID!, $n: Int!) {{ {FIELD}(id: $id, fill: $n) {SELECTION} }}"),
        json!({"id": "direct-01", "n": fill}),
    )
    .await;
    refused(
        "the same item written through the versioned data source",
        &through,
    );
}

/// Assert that `body` reports exactly the refusal the CALLED service answered: one field error
/// carrying that service's class and its own sentence inside the relayed clause, with the field
/// nulled.
fn refused(case: &str, body: &Value) {
    let reported = errors(body);
    assert_eq!(
        (reported.len(), body["data"][FIELD].clone()),
        (1, Value::Null),
        "case {case:?}: an item over the limit is refused as one field error with the field \
         nulled, got {body}"
    );
    let error = &reported[0];
    assert_eq!(
        error["errorType"].as_str(),
        Some(REFUSED_ERROR_TYPE),
        "case {case:?}: expected the class the called service's client raises, got {error}"
    );
    let message = error["message"].as_str().unwrap_or_default();
    let stated = format!("{ITEM_SIZE_EXCEEDED}{RELAYED_CLAUSE}");
    assert!(
        message.starts_with(&stated),
        "case {case:?}: expected the message to open with {stated:?}, got {message:?}"
    );
    // Everything past that clause is the relayed call's own identifier, which is a per-run
    // value: what the case pins is that one was reported at all.
    assert!(
        message
            .strip_prefix(&stated)
            .and_then(|past| past.chars().next())
            .is_some_and(|read| read.is_ascii_alphanumeric()),
        "case {case:?}: expected the relayed call's request id after {stated:?}, got {message:?}"
    );
    assert_eq!(
        error["path"].as_array().map(Vec::as_slice),
        Some([json!(FIELD)].as_slice()),
        "case {case:?}: expected the error at the field that was resolved, got {error}"
    );
}

/// How long a `cargo` of an item `item_bytes` long is: the item's bytes are its attribute names
/// plus its attribute values, so what is left for the payload is that size less the key
/// attribute and the payload's own name.
fn fill_for(item_bytes: usize, id: &str) -> i64 {
    let named = KEY_ATTRIBUTE.len() + id.len() + PAYLOAD_ATTRIBUTE.len();
    i64::try_from(item_bytes.saturating_sub(named)).unwrap_or(i64::MAX)
}

/// The same count as a length, for the assertions that compare it against what was stored.
fn fill_as_usize(fill: i64) -> usize {
    usize::try_from(fill).unwrap_or(0)
}

/// POST one GraphQL document to the address the API published, as a client does, and answer the
/// document it was served — asserting it was answered 200, whatever it carries.
async fn posted(api: &GraphqlApi, case: &str, query: &str, variables: Value) -> Value {
    let (status, body) = post_graphql(
        case,
        api,
        &json!({"query": query, "variables": variables}),
        &[("x-api-key", api.api_key.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {body}"
    );
    body
}

/// The errors one answer reports, which is the empty list for an answer that reports none.
fn errors(body: &Value) -> Vec<Value> {
    body["errors"].as_array().cloned().unwrap_or_default()
}

/// The item the BASE table holds for `id`, through DynamoDB's own reader — so a write that did
/// not reach that service cannot pass.
async fn stored_row(router: &MultiServiceRouter, id: &str) -> Value {
    let read = dynamodb(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {KEY_ATTRIBUTE: {"S": id}},
            "ConsistentRead": true,
        }),
    )
    .await;
    read["Item"].clone()
}

/// The records the delta LOG holds about the item `id`, read through DynamoDB's own reader.
async fn logged(router: &MultiServiceRouter, id: &str) -> Vec<Value> {
    let read = dynamodb(
        router,
        "Scan",
        json!({"TableName": DELTA_TABLE, "ConsistentRead": true}),
    )
    .await;
    read["Items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|record| {
            record[DELTA_SORT_KEY]["S"]
                .as_str()
                .is_some_and(|within| within.contains(id))
        })
        .collect()
}

/// Everything one case drives: the router the services are mounted on and the API whose socket
/// the cases POST to.
struct Suite {
    router: MultiServiceRouter,
    api: GraphqlApi,
}

/// Mount the services, create the two tables and the role, create the API with its versioned
/// data source and its resolver, and answer what a case drives.
async fn setup(name: &str) -> Suite {
    let router = emulator();
    create_table(&router, TABLE, &[(KEY_ATTRIBUTE, "HASH")]).await;
    create_table(
        &router,
        DELTA_TABLE,
        &[(DELTA_PARTITION_KEY, "HASH"), (DELTA_SORT_KEY, "RANGE")],
    )
    .await;
    // Both tables of the topology, so one role admits the write and the record it logs.
    let role = create_role(&router, &format!("appsync-sized-{name}-role"), "*").await;
    let api = create_api(&router, name, &role).await;
    Suite { router, api }
}

/// Create the `API_KEY` API with [`SCHEMA`], the VERSIONED data source reached under `role_arn`
/// and the one resolver every case drives, and answer what a case drives it through.
async fn create_api(router: &MultiServiceRouter, name: &str, role_arn: &str) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": format!("sized-crates-{name}"),
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AMAZON_DYNAMODB",
            "serviceRoleArn": role_arn,
            "dynamodbConfig": {
                "tableName": TABLE,
                "awsRegion": REGION,
                // "Set to TRUE to use Conflict Detection and Resolution with this data source"
                // (`DynamodbDataSourceConfig$versioned`), which is what injects the two system
                // attributes the item is then weighed with.
                "versioned": true,
                "deltaSyncConfig": {
                    "baseTableTTL": RETENTION_MINUTES,
                    "deltaSyncTableName": DELTA_TABLE,
                    "deltaSyncTableTTL": RETENTION_MINUTES,
                },
            },
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Mutation/resolvers"),
        Some(json!({
            "fieldName": FIELD,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": CODE,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            // "Detect conflicts based on object versions" beside the handler that "resolve[s]
            // conflicts by rejecting mutations when versions don't match the latest version at
            // the server" (`smithy_query(query="shape",shape="ConflictDetectionType,ConflictHandlerType")`).
            "syncConfig": {
                "conflictDetection": "VERSION",
                "conflictHandler": "OPTIMISTIC_CONCURRENCY",
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Mutation.{FIELD} must answer 200, got {resolver}"
    );
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
