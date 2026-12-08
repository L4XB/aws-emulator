// SPDX-License-Identifier: CC0-1.0

//! The AgentCore CONTROL plane's three dataset LISTINGS, through the front door that has to
//! tell two services sharing one SigV4 signing name apart.
//!
//! RULE: a request addressed at a dataset listing of this control plane is claimed and
//! answered by the control plane — at either of the two request lines each listing is
//! addressed by (the modelled `POST <collection>/list` and the `GET <collection>` a REST
//! client of this endpoint builds) and whatever else the emulator booted. The router's own
//! transport refusals — `404 UnknownService`, whose code no AWS model carries, and `500
//! AmbiguousService` — are never the answer for a route one of the two AgentCore planes
//! owns, and a `/datasets/…` route the DATA plane owns still goes to the data plane.
//!
//! The control plane (`AmazonBedrockAgentCoreControl`, endpointPrefix
//! `bedrock-agentcore-control`) and the data plane (`AmazonBedrockAgentCore`, endpointPrefix
//! `bedrock-agentcore`) share the signing name `bedrock-agentcore`, which is the routing key
//! the router resolves from a signed request's credential scope — so both planes see one key
//! and only the ROUTE separates them, including inside the `/datasets` path space the two
//! models both publish (the data plane owns `/datasets/{datasetId}/generations`). That is the
//! dimension this suite adds to the control plane's own dataset suites, which mount that
//! plane alone: whether the sibling is mounted beside it may not change who answers a
//! listing, and a listing must be answered in an emulator that booted the control plane
//! ALONE just as in one that booted both.
//!
//! Rows span what the rule generalises over: which listing is addressed (the account's
//! datasets, one dataset's versions, one dataset's examples — a collection with no label and
//! two under a labelled one), the request line, which plane owns the route, how many AgentCore
//! services the emulator booted, and the endpoint host (its own, the sibling's, a bare
//! emulator address) — on a signed request the credential scope resolves the key, so the host
//! cannot separate the planes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{MultiServiceRouter, Service};

type Control =
    service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService<
        engine::InMemoryEngine,
    >;
type Data = service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService<
    engine::InMemoryEngine,
>;

/// The region every request here signs for.
const REGION: &str = "us-west-2";

/// `DatasetSchemaType`'s value these datasets are created under
/// (`smithy_query(query="shape", shape="DatasetSchemaType")`).
const PREDEFINED: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";

/// The version a dataset read resolves to when the request names none — `DatasetVersion`'s
/// own `DRAFT` (`smithy_query(query="operation", operation="ListDatasetExamples")`).
const DRAFT: &str = "DRAFT";

/// How long a poll waits for a clock-owed transition before it gives up: generous, so the
/// wait never depends on how fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The two routing failures no row may see, by the code each carries.
const UNKNOWN_SERVICE: &str = "UnknownService";
const AMBIGUOUS_SERVICE: &str = "AmbiguousService";

/// How a claim row names the service that must claim it. `Both` and `Neither` are the two
/// routing failures: `Both` is the router's `500 AmbiguousService`, `Neither` its `404
/// UnknownService`.
const OWNER_CONTROL: &str = "bedrock-agentcore-control";
const OWNER_DATA: &str = "bedrock-agentcore";
const OWNER_BOTH: &str = "both (the router answers 500 AmbiguousService)";
const OWNER_NEITHER: &str = "neither (the router answers 404 UnknownService)";

/// Which AgentCore services an emulator of this suite booted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mounted {
    /// The configuration the report was filed against: the control plane is the only
    /// AgentCore service in the run.
    ControlPlaneAlone,
    /// Both planes, as `core/router/src/lib.rs` mounts them.
    BothPlanes,
}

impl Mounted {
    fn case(self) -> &'static str {
        match self {
            Self::ControlPlaneAlone => "the control plane alone",
            Self::BothPlanes => "both AgentCore planes",
        }
    }
}

/// A SigV4 `Authorization` header whose credential scope names the signing name both planes
/// share. The signature is never checked: these routers run with request authentication off.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// The two services that share the signing name, over one engine.
fn both_services() -> (Control, Data) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    (Control::new(Arc::clone(&engine)), Data::new(engine))
}

/// An emulator holding the AgentCore services `mounted` names.
fn router_with(mounted: Mounted) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(Control::new(Arc::clone(&engine)));
    if mounted == Mounted::BothPlanes {
        router.register_service(Data::new(engine));
    }
    router
}

/// The request parts the router hands to `Service::can_handle`.
fn parts(method: &str, host: &str, uri: &str) -> http::request::Parts {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::new())
        .expect("the test request is well formed");
    request.into_parts().0
}

/// Which service claims a request, as one of the four `OWNER_*` outcomes.
fn claimant(control: &Control, data: &Data, parts: &http::request::Parts) -> &'static str {
    match (control.can_handle(parts), data.can_handle(parts)) {
        (true, false) => OWNER_CONTROL,
        (false, true) => OWNER_DATA,
        (true, true) => OWNER_BOTH,
        (false, false) => OWNER_NEITHER,
    }
}

/// One answer from the emulator: its HTTP status, the `restJson1` error code in `__type`
/// (the empty string when the answer carries none) and the parsed body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, String, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header("authorization", authorization());
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    (status, code, parsed)
}

/// An example of an AgentCore evaluation dataset: a scenario with an input turn.
fn scenario(id: &str) -> Value {
    json!({"scenario_id": id, "input": format!("ask about {id}")})
}

/// Whether a dataset read reports a status the clock owes nothing more on — neither of the
/// two transient ones a create and a version publish carry
/// (`smithy_query(query="shape", shape="DatasetStatus")`).
fn settled(read: &Value) -> bool {
    read["status"] != json!("CREATING") && read["status"] != json!("UPDATING")
}

/// Read `dataset_id` until it reports a settled status. Waits for the CONDITION, not for a
/// span.
async fn poll_until_settled(router: &MultiServiceRouter, case: &str, dataset_id: &str) {
    let started = Instant::now();
    loop {
        let (status, code, read) =
            send(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: the dataset must be readable, got {status} {code:?} with {read}"
        );
        if settled(&read) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: the dataset never settled within {POLL_DEADLINE:?}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a dataset holding `examples` inline, wait for the status the clock owes it, and
/// answer its `datasetId`.
async fn create_dataset(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    examples: Vec<Value>,
) -> String {
    let (status, code, created) = send(
        router,
        "POST",
        "/datasets",
        Some(&json!({
            "datasetName": name,
            "schemaType": PREDEFINED,
            "source": {"inlineExamples": {"examples": examples}},
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (202, ""),
        "case {case:?}: the dataset must be created, got {status} {code:?} with {created}"
    );
    let dataset_id = created["datasetId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create answers the dataset's id: {created}"))
        .to_string();
    poll_until_settled(router, case, &dataset_id).await;
    dataset_id
}

/// Publish one numbered version of `dataset_id`, waiting for the dataset to settle again so
/// a later write of it is one its state allows.
async fn create_version(router: &MultiServiceRouter, case: &str, dataset_id: &str) {
    let (status, code, created) = send(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/versions"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (202, ""),
        "case {case:?}: a version must be published, got {status} {code:?} with {created}"
    );
    poll_until_settled(router, case, dataset_id).await;
}

/// One listing of this control plane: the collection a client reads and the output member
/// holding the page.
struct Listing {
    case: &'static str,
    collection: String,
    items: &'static str,
}

impl Listing {
    /// The modelled listing route: the collection's own path with the trailing `list`
    /// segment the model binds.
    fn modelled(&self) -> String {
        format!("{}/list", self.collection)
    }
}

/// The three listings of the dataset `dataset_id` holds.
fn listings(dataset_id: &str) -> [Listing; 3] {
    [
        Listing {
            case: "the account's datasets",
            collection: "/datasets".to_string(),
            items: "datasets",
        },
        Listing {
            case: "one dataset's versions",
            collection: format!("/datasets/{dataset_id}/versions"),
            items: "versions",
        },
        Listing {
            case: "one dataset's examples",
            collection: format!("/datasets/{dataset_id}/examples"),
            items: "examples",
        },
    ]
}

/// The `scenario_id` of every example a page of a listing reports.
fn listed_scenarios(page: &[Value]) -> Vec<String> {
    page.iter()
        .filter_map(|example| example["scenario_id"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn exactly_one_agentcore_plane_claims_each_dataset_request_line() {
    let (control, data) = both_services();

    // (case, method, uri, the plane that must claim it)
    //
    // Every route is read off the two models' `@http` bindings as each crate's
    // `OPERATIONS.md` lists them: the control plane binds `POST /datasets/list`, `POST
    // /datasets/{datasetId}/versions/list` and `POST /datasets/{datasetId}/examples/list`
    // (and `POST|GET|PUT|DELETE /datasets…` beside them), while the data plane binds
    // `/datasets/{datasetId}/generations…` in the same path space. The `GET <collection>`
    // line of each listing is the second address that listing is reached at.
    let rows: [(&str, &str, String, &str); 13] = [
        (
            "ListDatasets, the modelled route",
            "POST",
            "/datasets/list".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasets, the collection read",
            "GET",
            "/datasets".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasets, the collection read with a trailing slash",
            "GET",
            "/datasets/".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetVersions, the modelled route",
            "POST",
            "/datasets/probe-0123456789/versions/list".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetVersions, the collection read",
            "GET",
            "/datasets/probe-0123456789/versions".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetExamples, the modelled route",
            "POST",
            "/datasets/probe-0123456789/examples/list".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetExamples, the collection read",
            "GET",
            "/datasets/probe-0123456789/examples".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetExamples, the collection read carrying its page members in the query",
            "GET",
            "/datasets/probe-0123456789/examples?maxResults=1&datasetVersion=DRAFT".to_string(),
            OWNER_CONTROL,
        ),
        (
            "CreateDataset, the neighbouring write of the same collection",
            "POST",
            "/datasets".to_string(),
            OWNER_CONTROL,
        ),
        (
            "GetDataset, the neighbouring read",
            "GET",
            "/datasets/probe-0123456789".to_string(),
            OWNER_CONTROL,
        ),
        (
            "ListDatasetGenerations, the data plane's own collection in the same path space",
            "GET",
            "/datasets/probe-0123456789/generations".to_string(),
            OWNER_DATA,
        ),
        (
            "StartDatasetGeneration, the data plane's write there",
            "POST",
            "/datasets/probe-0123456789/generations".to_string(),
            OWNER_DATA,
        ),
        (
            "a path neither model binds under the shared first segment",
            "GET",
            "/datasets/probe-0123456789/examples/extra".to_string(),
            OWNER_NEITHER,
        ),
    ];

    // The host a request carries: its own endpoint, the sibling's, and a bare emulator
    // address. A signed request's routing key comes from its credential scope, so none of
    // the three may change who claims the request.
    let hosts = [
        "bedrock-agentcore-control.us-west-2.amazonaws.com",
        "bedrock-agentcore.us-west-2.amazonaws.com",
        "localhost:9297",
    ];

    for (case, method, uri, expected) in rows {
        for host in hosts {
            let actual = claimant(&control, &data, &parts(method, host, &uri));
            assert_eq!(
                actual, expected,
                "case {case:?} ({method} {uri} to host {host}): expected it to be claimed by \
                 {expected}, got {actual}"
            );
        }
    }
}

#[tokio::test]
async fn every_dataset_listing_is_served_at_both_request_lines_whatever_else_is_mounted() {
    for mounted in [Mounted::ControlPlaneAlone, Mounted::BothPlanes] {
        let router = router_with(mounted);
        let fixture = mounted.case();
        let name = "DatasetListingsAcrossPlanes";
        let dataset = create_dataset(
            &router,
            fixture,
            name,
            vec![scenario("s1"), scenario("s2")],
        )
        .await;
        // One published version, so the version listing has a page of its own.
        create_version(&router, fixture, &dataset).await;

        for listing in listings(&dataset) {
            // Rows: the modelled request line, and the collection read a REST client of
            // this endpoint builds for the same listing.
            let lines: [(&str, &str, String, Option<Value>); 2] = [
                (
                    "the modelled route",
                    "POST",
                    listing.modelled(),
                    Some(json!({})),
                ),
                (
                    "the collection read",
                    "GET",
                    listing.collection.clone(),
                    None,
                ),
            ];
            for (line, method, uri, body) in lines {
                let case = format!("{fixture}, {}, {line}", listing.case);
                let (status, code, page) = send(&router, method, &uri, body.as_ref()).await;
                assert!(
                    code != UNKNOWN_SERVICE && code != AMBIGUOUS_SERVICE,
                    "case {case:?} ({method} {uri}): the listing must reach the control plane \
                     rather than a router-level refusal, got {status} {code:?} with {page}"
                );
                assert_eq!(
                    (status, code.as_str()),
                    (200, ""),
                    "case {case:?} ({method} {uri}): expected the modelled page, got {status} \
                     {code:?} with {page}"
                );
                let items = page[listing.items].as_array().unwrap_or_else(|| {
                    panic!("case {case:?}: the page's {} member is a list: {page}", listing.items)
                });

                // The page is the one the store holds, not an empty or canned list.
                match listing.items {
                    "datasets" => {
                        let listed: Vec<&str> = items
                            .iter()
                            .filter_map(|summary| summary["datasetId"].as_str())
                            .collect();
                        assert_eq!(
                            listed,
                            vec![dataset.as_str()],
                            "case {case:?}: the account's one dataset must be listed, got {page}"
                        );
                        assert_eq!(
                            (items[0]["datasetName"].as_str(), items[0]["exampleCount"].clone()),
                            (Some(name), json!(2)),
                            "case {case:?}: the summary must report the created dataset, got \
                             {page}"
                        );
                    }
                    "versions" => {
                        let listed: Vec<&str> = items
                            .iter()
                            .filter_map(|summary| summary["datasetVersion"].as_str())
                            .collect();
                        assert_eq!(
                            listed,
                            vec!["1"],
                            "case {case:?}: the one published version must be listed, got {page}"
                        );
                        assert_eq!(
                            items[0]["exampleCount"],
                            json!(2),
                            "case {case:?}: the version snapshots both examples, got {page}"
                        );
                    }
                    _ => {
                        assert_eq!(
                            listed_scenarios(items),
                            vec!["s1".to_string(), "s2".to_string()],
                            "case {case:?}: the examples the dataset was created with must be \
                             listed, got {page}"
                        );
                        // `datasetArn`, `datasetId` and `datasetVersion` are all @required
                        // on this listing's output
                        // (`smithy_query(query="operation",
                        // operation="ListDatasetExamples")`).
                        assert_eq!(
                            (
                                page["datasetId"].as_str(),
                                page["datasetVersion"].as_str(),
                                page["datasetArn"].as_str().unwrap_or_default().ends_with(
                                    &format!("dataset/{dataset}")
                                ),
                            ),
                            (Some(dataset.as_str()), Some(DRAFT), true),
                            "case {case:?}: the page must name the dataset it read, got {page}"
                        );
                    }
                }
            }
        }
    }
}
