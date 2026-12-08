// SPDX-License-Identifier: CC0-1.0

//! The second request line each dataset LISTING of this control plane is addressed by, end
//! to end over HTTP.
//!
//! RULE: a dataset listing is a read of the collection it lists, so it is served at the
//! collection's own read — `GET <collection>` — exactly as it is at the `POST
//! <collection>/list` route this crate's model snapshot binds, with the page members a GET
//! carries in its query (`maxResults`, `nextToken`) taken as the modelled request takes
//! them. One operation, two request lines, one answer.
//!
//! Every row goes over the wire through the same router a client reaches, and each
//! collection read is compared against the modelled route's own answer for the same store,
//! so nothing here asserts a page this service does not already compute. The rows span what
//! the rule generalises over: which listing is addressed (all three — the account's
//! datasets, one dataset's versions, one dataset's examples, i.e. a route with no label and
//! routes with one), how many items the collection holds, whether the read is paged, and
//! whether the dataset the read names is one the account holds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "eu-west-1";

/// `DatasetSchemaType`'s value these datasets are created under
/// (`smithy_query(query="shape", shape="DatasetSchemaType")`).
const PREDEFINED: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";

/// How long a poll waits for a clock-owed transition before it gives up: generous, so the
/// wait never depends on how fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One request to this control plane: the credential scope names `bedrock-agentcore`, the
/// signing name this endpoint shares with its data-plane sibling.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `restJson1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// An example of an AgentCore evaluation dataset: a scenario with an input turn.
fn scenario(id: &str) -> Value {
    json!({"scenario_id": id, "input": format!("ask about {id}")})
}

/// Create a dataset holding `examples` inline, wait for the status the clock owes it, and
/// answer its `datasetId`.
async fn create_dataset(router: &MultiServiceRouter, name: &str, examples: Vec<Value>) -> String {
    let (status, created) = send(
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
        status, 202,
        "case {name}: the dataset must be created, got {status} with {created}"
    );
    let dataset_id = created["datasetId"]
        .as_str()
        .expect("a create answers the dataset's id")
        .to_string();

    let started = Instant::now();
    loop {
        let (status, read) = send(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {name}: the dataset must be readable, got {status} with {read}"
        );
        if settled(&read) {
            return dataset_id;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {name}: the dataset never settled within {POLL_DEADLINE:?}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a dataset read reports a status the clock owes nothing more on — neither of the
/// two transient ones a create and a version publish
/// (`smithy_query(query="shape", shape="DatasetStatus")`).
fn settled(read: &Value) -> bool {
    read["status"] != json!("CREATING") && read["status"] != json!("UPDATING")
}

/// Read `dataset_id` until it reports a settled status, so the next write of it is one its
/// state allows. Waits for the CONDITION, not for a span.
async fn poll_until_settled(router: &MultiServiceRouter, dataset_id: &str) {
    let started = Instant::now();
    loop {
        let (status, read) = send(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {dataset_id}: the dataset must be readable, got {status} with {read}"
        );
        if settled(&read) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {dataset_id}: the dataset never settled within {POLL_DEADLINE:?}, last read \
             {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Publish one numbered version of `dataset_id`, waiting for the dataset to settle again so
/// the next write of it is one its state allows.
async fn create_version(router: &MultiServiceRouter, dataset_id: &str) {
    let (status, created) = send(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/versions"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "a version of {dataset_id} must be created, got {status} with {created}"
    );
    poll_until_settled(router, dataset_id).await;
}

/// One listing of this service: the collection a client reads, the modelled route the same
/// listing is bound to, and the output member holding the page.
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

/// The three listings, over a store holding two datasets, two versions of the first and two
/// examples in each.
async fn stocked_emulator() -> (MultiServiceRouter, Vec<Listing>) {
    let router = router();
    let first = create_dataset(
        &router,
        "CollectionReadFirst",
        vec![scenario("s1"), scenario("s2")],
    )
    .await;
    create_dataset(
        &router,
        "CollectionReadSecond",
        vec![scenario("s3"), scenario("s4")],
    )
    .await;
    // Two versions, so a version listing has a page to split as well.
    create_version(&router, &first).await;
    create_version(&router, &first).await;

    let listings = vec![
        Listing {
            case: "the account's datasets",
            collection: "/datasets".to_string(),
            items: "datasets",
        },
        Listing {
            case: "one dataset's versions",
            collection: format!("/datasets/{first}/versions"),
            items: "versions",
        },
        Listing {
            case: "one dataset's examples",
            collection: format!("/datasets/{first}/examples"),
            items: "examples",
        },
    ];
    (router, listings)
}

#[tokio::test]
async fn every_listing_answers_its_collection_read_exactly_as_its_modelled_route() {
    let (router, listings) = stocked_emulator().await;

    for listing in &listings {
        let case = listing.case;
        let (modelled_status, modelled) =
            send(&router, "POST", &listing.modelled(), Some(&json!({}))).await;
        assert_eq!(
            modelled_status, 200,
            "case {case:?}: the modelled listing must be served, got {modelled_status} with \
             {modelled}"
        );
        let page = modelled[listing.items]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the modelled page is a list: {modelled}"));
        assert!(
            page.len() >= 2,
            "case {case:?}: the collection holds what was created, got {} item(s) in {modelled}",
            page.len()
        );

        // Rows: the collection read as a client addresses it, and the same read with the
        // trailing slash a client may send — the same collection either way.
        for (form, uri) in [
            ("as addressed", listing.collection.clone()),
            ("with a trailing slash", format!("{}/", listing.collection)),
        ] {
            let (status, read) = send(&router, "GET", &uri, None).await;
            assert_eq!(
                status, 200,
                "case {case:?} {form}: the collection read must be served, got {status} with \
                 {read}"
            );
            assert_eq!(
                read, modelled,
                "case {case:?} {form}: the collection read must answer the modelled page \
                 {modelled}, got {read}"
            );
        }
    }
}

#[tokio::test]
async fn a_collection_read_pages_with_the_members_it_carries_in_its_query() {
    let (router, listings) = stocked_emulator().await;

    for listing in &listings {
        let case = listing.case;
        let (status, first) = send(
            &router,
            "GET",
            &format!("{}?maxResults=1", listing.collection),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a paged collection read must be served, got {status} with {first}"
        );
        let page = first[listing.items]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the page is a list: {first}"));
        assert_eq!(
            page.len(),
            1,
            "case {case:?}: maxResults=1 must bound the page at one item, got {first}"
        );
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a bounded page that left items behind carries a token: {first}")
            })
            .to_string();

        // The token a collection read answered is the token a collection read resumes from,
        // and the second page holds the next item rather than the first one again.
        let (status, second) = send(
            &router,
            "GET",
            &format!(
                "{}?maxResults=1&nextToken={}",
                listing.collection,
                token.replace('/', "%2F")
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the resumed collection read must be served, got {status} with \
             {second}"
        );
        let next = second[listing.items]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the resumed page is a list: {second}"));
        assert_eq!(
            next.len(),
            1,
            "case {case:?}: the resumed page holds one item too, got {second}"
        );
        assert_ne!(
            next[0], page[0],
            "case {case:?}: the resumed page must start after the first, got {second}"
        );

        // The same two pages the modelled route answers for the same query.
        let (status, modelled) = send(
            &router,
            "POST",
            &listing.modelled(),
            Some(&json!({"maxResults": 1})),
        )
        .await;
        assert_eq!(
            (status, modelled.clone()),
            (200, first.clone()),
            "case {case:?}: the modelled route answers the same bounded page, got {status} with \
             {modelled}"
        );
    }
}

#[tokio::test]
async fn a_collection_read_of_a_dataset_nothing_holds_is_refused_as_the_modelled_route_is() {
    let router = router();

    // Rows: both labelled listings, for a dataset id inside the member's modelled format
    // that names nothing in the account.
    let absent = "no-such-dataset";
    for collection in [
        format!("/datasets/{absent}/versions"),
        format!("/datasets/{absent}/examples"),
    ] {
        let (modelled_status, modelled) = send(
            &router,
            "POST",
            &format!("{collection}/list"),
            Some(&json!({})),
        )
        .await;
        assert_eq!(
            (modelled_status, error_code(&modelled).as_str()),
            (404, "ResourceNotFoundException"),
            "case {collection:?}: the modelled listing refuses an absent dataset, got \
             {modelled_status} with {modelled}"
        );

        let (status, refused) = send(&router, "GET", &collection, None).await;
        assert_eq!(
            (status, refused),
            (modelled_status, modelled.clone()),
            "case {collection:?}: the collection read must be refused exactly as the modelled \
             route is, got {status}"
        );
    }
}
