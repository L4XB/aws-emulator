// SPDX-License-Identifier: CC0-1.0

//! The page-token ENVELOPE every paginated read of this service shares, driven end to end
//! over the wire (restJson1, signing name `scn`) through the same `MultiServiceRouter` the
//! emulator's front door uses — so every assertion here is about what a real client
//! observes.
//!
//! RULE under test: a continuation token of this service carries, inside itself, the list it
//! is a boundary for (its stamp), the query it was cut from (the values the caller addressed
//! the listing with) and the position in that query's order to resume at — hex-encoded, in
//! that order and with no other field — so a value presented back resumes the listing only
//! when it carries this listing's stamp, this request's query identity and a boundary of the
//! form this listing pages on; any other value is refused `ValidationException` (HTTP 400)
//! with the one sentence this service states for an unissued token.
//!
//! One rule, one computation: the five listings whose boundary is a resource key and the one
//! whose boundary is a creation position all read and write that envelope through
//! `crate::state::PageTokenEnvelope`. The tables below therefore span the LISTINGS — each
//! with its own stamp, its own number of query-identity fields and its own form of boundary
//! — so a drift in any one of them fails here.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    flow_execution_key, service_state, DataIntegrationFlowExecutionRecord,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The sentence a paginated read refuses a `nextToken` it did not issue with — fixed, and
/// echoing nothing of the request. Written out HERE rather than read from the crate: the
/// wording is the requirement, so a drift in the constant the handlers answer from fails
/// this suite instead of travelling with it.
const UNISSUED_TOKEN_SENTENCE: &str = "nextToken is not a pagination token this service issued";

/// A stamp NO listing of this service writes, for the row about a token stamped for a list
/// this service does not page.
const UNKNOWN_STAMP: &str = "scn:1:supply-plan:";

/// The namespace the dataset rows page over: one of the data lake's pre-defined namespaces,
/// so a dataset can be created in it without creating it first.
const NAMESPACE: &str = "default";

/// The flow whose runs the flow-execution rows page over.
const FLOW: &str = "flow-one";

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
    /// The SAME engine the service was built from, so a case can record a flow RUN the way
    /// the flow running records one — the model binds no operation that starts one.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service (`scn`),
        // which is how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// One listing request: `path` with `query` appended verbatim.
    async fn list(&self, path: &str, query: &str) -> (u16, Value) {
        self.send("GET", &format!("{path}?{query}"), None).await
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self, name: &str) -> String {
        let (status, body) = self
            .send("POST", "/api/instance", Some(json!({ "instanceName": name })))
            .await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// One namespace of `instance_id`, created through `CreateDataLakeNamespace`.
    async fn given_namespace(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeNamespace {name:?} expected 200, got {status} with {body}"
        );
    }

    /// One dataset of `NAMESPACE`, created through `CreateDataLakeDataset`.
    async fn given_dataset(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "SimSchema",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                    }
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeDataset {name:?} expected 200, got {status} with {body}"
        );
    }

    /// One flow of `instance_id`, created through `CreateDataIntegrationFlow` with the
    /// smallest definition the model admits: one S3 source, no transformation, an S3 target.
    async fn given_flow(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/data-integration/instance/{instance_id}/data-integration-flows/{name}"
                ),
                Some(json!({
                    "sources": [{
                        "sourceType": "S3",
                        "sourceName": "orders",
                        "s3Source": { "bucketName": "supply-landing", "prefix": "orders/" },
                    }],
                    "transformation": { "transformationType": "NONE" },
                    "target": {
                        "targetType": "S3",
                        "s3Target": { "bucketName": "supply-exports", "prefix": "orders/" },
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataIntegrationFlow {name:?} expected 200, got {status} with {body}"
        );
    }

    /// One event of `instance_id`, recorded through `SendDataIntegrationEvent`.
    async fn given_event(&self, instance_id: &str, group: &str) {
        let (status, body) = self
            .send(
                "POST",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-events"
                ),
                Some(json!({
                    "eventType": "scn.data.shipment",
                    "eventGroupId": group,
                    "data": json!({ "id": group }).to_string(),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "SendDataIntegrationEvent {group:?} expected 200, got {status} with {body}"
        );
    }

    /// One settled run of [`FLOW`], recorded in the shared store as the flow running records
    /// one: no operation of the model starts a run, so the store is the only producer a test
    /// of the LISTING has.
    fn given_flow_execution(&self, instance_id: &str, execution_id: &str) {
        let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let record = DataIntegrationFlowExecutionRecord {
            instance_id: instance_id.to_string(),
            flow_name: FLOW.to_string(),
            execution_id: execution_id.to_string(),
            // A value of the modelled `DataIntegrationFlowExecutionStatus` enum, for a run
            // that has already settled — so no later read is owed a transition.
            status: Some("SUCCEEDED".to_string()),
            source_info: None,
            message: None,
            start_time: Some(started),
            end_time: Some(started + Duration::from_secs(90)),
            output_metadata: None,
            settle_due: None,
        };
        service_state(&*self.engine)
            .expect("the supplychain store is reachable on this engine")
            .lock()
            .flow_executions
            .insert(flow_execution_key(instance_id, FLOW, execution_id), record);
    }
}

/// What the LAST field of a listing's payload is.
#[derive(Debug, Clone, Copy)]
enum Boundary {
    /// The key of the entry the resumed page starts at, as that entry reports it — the form
    /// the five resource listings page on.
    Key,
    /// The creation POSITION the resumed page starts at, which no entry reports: a decimal
    /// number the store assigns.
    Position,
}

/// One paginated listing of this service: where it is addressed, what it answers with, and
/// the three things its page token's payload is made of.
struct Listing {
    case: &'static str,
    path: String,
    /// The member of a success body carrying the page.
    items: &'static str,
    /// The member of an entry carrying the key the listing orders by.
    key: &'static str,
    /// The stamp every token of this listing begins with.
    stamp: &'static str,
    /// The query-identity fields its payload carries between the stamp and the boundary.
    identity: Vec<String>,
    boundary: Boundary,
    /// A boundary of a form this listing's own resume key cannot have.
    unmodelled_boundary: &'static str,
}

/// Every paginated listing of this service, each addressed to `instance`.
///
/// The stamps are the ones the handlers write (`src/ops/list_*.rs`); `scn:3:instance:` is the
/// instance listing's third token format, the one that names the FILTERED query the page was
/// cut from ahead of the creation position it resumes at.
fn listings(instance: &str) -> Vec<Listing> {
    vec![
        Listing {
            case: "ListInstances",
            path: "/api/instance".to_string(),
            items: "instances",
            key: "instanceId",
            stamp: "scn:3:instance:",
            // The identity of the filtered query the page was cut from. Every row here lists
            // with no filter, which is a query of its own and has its own identity.
            identity: vec![crate::instance_lifecycle::query_identity(&[], &[])],
            boundary: Boundary::Position,
            unmodelled_boundary: "not-a-position",
        },
        Listing {
            case: "ListDataLakeNamespaces",
            path: format!("/api/datalake/instance/{instance}/namespaces"),
            items: "namespaces",
            key: "name",
            stamp: "scn:1:namespace:",
            identity: vec![instance.to_string()],
            boundary: Boundary::Key,
            // `DataLakeNamespaceName` is `^[a-z0-9_]+$`, which admits no uppercase.
            unmodelled_boundary: "Token_2",
        },
        Listing {
            case: "ListDataLakeDatasets",
            path: format!("/api/datalake/instance/{instance}/namespaces/{NAMESPACE}/datasets"),
            items: "datasets",
            key: "name",
            stamp: "scn:1:data-lake-dataset:",
            identity: vec![instance.to_string(), NAMESPACE.to_string()],
            boundary: Boundary::Key,
            // `DataLakeDatasetName` is `^[a-z0-9_]+$` too.
            unmodelled_boundary: "Dataset-Two",
        },
        Listing {
            case: "ListDataIntegrationFlows",
            path: format!("/api/data-integration/instance/{instance}/data-integration-flows"),
            items: "flows",
            key: "name",
            stamp: "scn:1:data-integration-flow:",
            identity: vec![instance.to_string()],
            boundary: Boundary::Key,
            // `DataIntegrationFlowName` is `^[A-Za-z0-9-]+$`, which admits no underscore.
            unmodelled_boundary: "flow_two",
        },
        Listing {
            case: "ListDataIntegrationFlowExecutions",
            path: format!(
                "/api-data/data-integration/instance/{instance}/data-integration-flows/{FLOW}/\
                 executions"
            ),
            items: "flowExecutions",
            key: "executionId",
            stamp: "scn:1:data-integration-flow-execution:",
            identity: vec![instance.to_string(), FLOW.to_string()],
            boundary: Boundary::Key,
            // An `executionId` is a lowercase hyphenated hex UUID.
            unmodelled_boundary: "nope",
        },
        Listing {
            case: "ListDataIntegrationEvents",
            path: format!("/api-data/data-integration/instance/{instance}/data-integration-events"),
            items: "events",
            key: "eventId",
            stamp: "scn:1:data-integration-event:",
            // The second field is the `eventType` filter in force, empty for a request that
            // named none.
            identity: vec![instance.to_string(), String::new()],
            boundary: Boundary::Key,
            // An `eventId` is a lowercase hyphenated hex UUID.
            unmodelled_boundary: "nope",
        },
    ]
}

/// An `executionId` of the modelled `UUID` form for `index`, built so that ascending `index`
/// is ascending id.
fn execution_id(index: u64) -> String {
    format!("{index:08x}-0000-4000-8000-{index:012x}")
}

/// Two entries in every listing of this service, for the one instance returned — plus a
/// second instance, which is what gives the instance listing its second entry and every
/// other listing a query identity that is not its own.
async fn given_two_of_everything(emulator: &Emulator) -> (String, String) {
    let instance = emulator.given_instance("page-token-host").await;
    let other = emulator.given_instance("other-page-token-host").await;
    for suffix in ["one", "two"] {
        emulator
            .given_namespace(&instance, &format!("token_{suffix}"))
            .await;
        emulator
            .given_dataset(&instance, &format!("dataset_{suffix}"))
            .await;
        emulator
            .given_flow(&instance, &format!("flow-{suffix}"))
            .await;
        emulator
            .given_event(&instance, &format!("group-{suffix}"))
            .await;
    }
    for index in 1..=2 {
        emulator.given_flow_execution(&instance, &execution_id(index));
    }
    (instance, other)
}

/// The `key` member of every entry of one page, in the order answered.
fn page_keys(case: &str, listing: &Listing, body: &Value) -> Vec<String> {
    body.get(listing.items)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer carries no `{}` list: {body}",
                listing.items
            )
        })
        .iter()
        .map(|entry| {
            entry
                .get(listing.key)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: an entry carries no `{}`: {entry}",
                        listing.key
                    )
                })
                .to_string()
        })
        .collect()
}

/// The `nextToken` a success body carries, if any.
fn next_token(body: &Value) -> Option<String> {
    body.get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The error code of a refusal envelope (restJson1 renders it in `__type`).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no `__type`: {body}"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal envelope carries.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no `message`: {body}"))
        .to_string()
}

/// The payload a token carries, hex-decoded — the form every listing of this service renders
/// its tokens in, so a value that is not that rendering fails the case here.
fn payload_of(case: &str, token: &str) -> String {
    let bytes = ::hex::decode(token)
        .unwrap_or_else(|error| panic!("case {case:?}: the token is not hex ({error}): {token}"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the token's bytes are no text ({error})"))
}

/// A token of the form `listing` issues: the stamp, then `identity`, then `boundary`, all
/// hex-encoded.
fn token_of(stamp: &str, identity: &[String], boundary: &str) -> String {
    let mut payload = String::from(stamp);
    for field in identity {
        payload.push_str(field);
        payload.push(':');
    }
    payload.push_str(boundary);
    ::hex::encode(payload.as_bytes())
}

/// RULE: a page of a listing hands back a token carrying this listing's stamp, this query's
/// identity and the boundary to resume at — and presenting it back reports the rest of the
/// listing, from exactly where the page stopped.
#[tokio::test]
async fn every_listing_issues_and_resumes_a_page_token_in_the_shared_envelope() {
    let emulator = Emulator::new();
    let (instance, _other) = given_two_of_everything(&emulator).await;

    for listing in listings(&instance) {
        let case = listing.case;

        // What the listing holds, read in one page, which is the order a resumed page has to
        // agree with.
        let (status, body) = emulator.list(&listing.path, "maxResults=20").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the whole listing expected 200, got {status} with {body}"
        );
        let whole = page_keys(case, &listing, &body);
        assert!(
            whole.len() >= 2,
            "case {case:?}: the fixture must give this listing more than one page of one, got \
             {whole:?}"
        );
        assert!(
            next_token(&body).is_none(),
            "case {case:?}: a listing that fits in one page carries no nextToken, got {body}"
        );

        // A page of one, which stops with a token naming the entry after it.
        let (status, body) = emulator.list(&listing.path, "maxResults=1").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first page expected 200, got {status} with {body}"
        );
        assert_eq!(
            page_keys(case, &listing, &body),
            whole[..1].to_vec(),
            "case {case:?}: the first page must be the start of the listing, got {body}"
        );
        let token = next_token(&body)
            .unwrap_or_else(|| panic!("case {case:?}: the first page carried no nextToken: {body}"));

        // The token's own payload: the stamp, this query's identity fields, and the boundary
        // — in that order, with no field beside them.
        let payload = payload_of(case, &token);
        let fields = payload.strip_prefix(listing.stamp).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the token must carry this listing's stamp {:?}, got {payload:?}",
                listing.stamp
            )
        });
        match listing.boundary {
            Boundary::Key => assert_eq!(
                fields,
                listing
                    .identity
                    .iter()
                    .cloned()
                    .chain(std::iter::once(whole[1].clone()))
                    .collect::<Vec<String>>()
                    .join(":"),
                "case {case:?}: expected this query's identity and the next entry's key, got \
                 {fields:?}"
            ),
            Boundary::Position => {
                // The identity fields come first, in the order the listing writes them; a
                // creation position is what follows them, and no entry reports it.
                let prefix = format!("{}:", listing.identity.join(":"));
                let position = fields.strip_prefix(&prefix).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected this query's identity {prefix:?} behind the \
                         stamp, got {fields:?}"
                    )
                });
                assert!(
                    position.parse::<u64>().is_ok(),
                    "case {case:?}: expected a creation position behind the query identity, got \
                     {position:?}"
                );
            }
        }

        // Presenting it back reports the rest, from where the page stopped.
        let (status, body) = emulator
            .list(&listing.path, &format!("maxResults=20&nextToken={token}"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: resuming expected 200, got {status} with {body}"
        );
        assert_eq!(
            page_keys(case, &listing, &body),
            whole[1..].to_vec(),
            "case {case:?}: resuming must report the rest of the listing, got {body}"
        );
        assert!(
            next_token(&body).is_none(),
            "case {case:?}: the last page carries no nextToken, got {body}"
        );
    }
}

/// RULE: a value that is not a token THIS listing issued for THIS query names no boundary, so
/// it is refused with the one sentence this service states for an unissued token rather than
/// honoured as a silently truncated or restarted page.
#[tokio::test]
async fn every_listing_refuses_a_token_the_shared_envelope_did_not_issue() {
    let emulator = Emulator::new();
    let (instance, other) = given_two_of_everything(&emulator).await;
    let all = listings(&instance);
    let stamps: Vec<&str> = all.iter().map(|listing| listing.stamp).collect();

    for (index, listing) in all.iter().enumerate() {
        let case = listing.case;

        // The boundary this listing would itself have issued: the key of the second entry,
        // or — where the boundary is a position no entry reports — the first position.
        let (status, body) = emulator.list(&listing.path, "maxResults=20").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the whole listing expected 200, got {status} with {body}"
        );
        let whole = page_keys(case, listing, &body);
        let boundary = match listing.boundary {
            Boundary::Key => whole[1].clone(),
            Boundary::Position => "1".to_string(),
        };

        // The stamp of ANOTHER listing of this service, which names no boundary here.
        let sibling_stamp = stamps[(index + 1) % stamps.len()];
        // This query's identity with the addressed instance swapped for another the account
        // holds: a token of the same listing, cut from a query that is not this one.
        let foreign_identity: Vec<String> = listing
            .identity
            .iter()
            .enumerate()
            .map(|(field, value)| {
                if field == 0 {
                    other.clone()
                } else {
                    value.clone()
                }
            })
            .collect();

        // Rows differ along HOW the value fails to be a token this listing issued for this
        // query: not the rendering at all, bytes that are no text, text carrying no stamp, a
        // stamp no listing writes, another listing's stamp, a boundary of a form this
        // listing's resume key cannot have, and a field too many behind the stamp.
        let mut rows: Vec<(String, String)> = vec![
            (
                "not the hex rendering a listing issues".to_string(),
                "zz-not-hex".to_string(),
            ),
            (
                "hex over bytes that are no text".to_string(),
                "deadbeef".to_string(),
            ),
            (
                "hex over text carrying no stamp".to_string(),
                ::hex::encode(&boundary),
            ),
            (
                "a stamp no listing of this service writes".to_string(),
                token_of(UNKNOWN_STAMP, &listing.identity, &boundary),
            ),
            (
                format!("the stamp of another listing ({sibling_stamp})"),
                token_of(sibling_stamp, &listing.identity, &boundary),
            ),
            (
                "a boundary of a form this listing cannot have issued".to_string(),
                token_of(listing.stamp, &listing.identity, listing.unmodelled_boundary),
            ),
            (
                "a field too many behind the stamp".to_string(),
                token_of(
                    listing.stamp,
                    &listing.identity,
                    &format!("{boundary}:{boundary}"),
                ),
            ),
        ];
        if !listing.identity.is_empty() {
            rows.push((
                "the stamp over another query's identity".to_string(),
                token_of(listing.stamp, &foreign_identity, &boundary),
            ));
        }

        for (row, token) in rows {
            let row = format!("{case} / {row}");
            let (status, body) = emulator
                .list(&listing.path, &format!("nextToken={token}"))
                .await;
            assert_eq!(
                status, 400,
                "case {row:?}: expected HTTP 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&row, &body),
                "ValidationException",
                "case {row:?}: expected the modelled ValidationException, got {body}"
            );
            assert_eq!(
                error_message(&row, &body),
                UNISSUED_TOKEN_SENTENCE,
                "case {row:?}: expected the one unissued-token sentence, got {body}"
            );
        }

        // The control: the boundary this listing itself issues IS honoured, so the rows above
        // are refused for carrying the wrong thing and not because the envelope refuses
        // everything.
        let honoured = token_of(listing.stamp, &listing.identity, &boundary);
        let (status, body) = emulator
            .list(&listing.path, &format!("nextToken={honoured}"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} / the boundary this listing issues: expected 200, got {status} with \
             {body}"
        );
    }
}
