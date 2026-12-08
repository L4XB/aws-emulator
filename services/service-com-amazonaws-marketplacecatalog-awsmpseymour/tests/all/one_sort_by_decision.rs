// SPDX-License-Identifier: CC0-1.0

//! One `Sort$SortBy` rule, shared by every list this service serves, end to end over HTTP.
//!
//! THE RULE: `Sort$SortBy` names an attribute the list being called orders its page by,
//! and the member's own doc publishes the attributes each list supports, marking one of
//! them the default ("For `ListEntities`, supported attributes include `LastModifiedDate`
//! (default) and `EntityId`. In addition to `LastModifiedDate` and `EntityId`, each
//! `EntityType` might support additional fields", "For `ListChangeSets`, supported
//! attributes include `StartTime` and `EndTime`" —
//! `smithy_query(query="shape", shape="Sort")`). So a request naming one of the attributes
//! that list publishes is ordered on it, a request naming none is ordered on the first
//! attribute that list publishes, and a request naming anything else names no attribute
//! that list can order by and carries the service's own modelled `ValidationException`
//! with its 422.
//!
//! Both lists make that one decision, so the tables below drive it through `ListChangeSets`
//! and through `ListEntities` — over each published attribute, over the absent member, and
//! over values the list does not publish, including values the OTHER list (or another
//! entity type) publishes, which is where a per-list set is the only thing that can tell
//! them apart.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `ChangeStatus` values a change set's run has ENDED in: of the five the model
/// publishes (`smithy_query(query="shape", shape="ChangeStatus")` reports `APPLYING`,
/// `CANCELLED`, `FAILED`, `PREPARING`, `SUCCEEDED`), the three that are not a run still
/// under way.
const ENDED: &[&str] = &["CANCELLED", "FAILED", "SUCCEEDED"];

/// How long the fixture keeps looking before it calls a run stuck: generous room over the
/// spans the service publishes, so a loaded or slow machine still reaches the end of a run
/// that is progressing.
const END_OF_RUN_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a change set that is still running.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The attributes `Sort$SortBy` publishes for `ListChangeSets`, the default first, from the
/// member's own doc ("supported attributes include `StartTime` and `EndTime`").
const CHANGE_SET_ATTRIBUTES: &[&str] = &["StartTime", "EndTime"];

/// The attributes `Sort$SortBy` publishes for every `ListEntities`, the default first
/// ("`LastModifiedDate` (default) and `EntityId`").
const ENTITY_ATTRIBUTES: &[&str] = &["LastModifiedDate", "EntityId"];

/// The additional fields an `AmiProduct` supports, from
/// `smithy_query(query="shape", shape="AmiProductSortBy")`
/// (`["EntityId", "LastModifiedDate", "ProductTitle", "Visibility"]`).
const AMI_PRODUCT_SORT_BY: &[&str] = &[
    "EntityId",
    "LastModifiedDate",
    "ProductTitle",
    "Visibility",
];

/// The additional fields an `Offer` supports, from
/// `smithy_query(query="shape", shape="OfferSortBy")` — a set no other type publishes, so
/// a member of it is an attribute `ListEntities` of another type does NOT order by.
const OFFER_SORT_BY: &[&str] = &[
    "EntityId",
    "Name",
    "ProductId",
    "ResaleAuthorizationId",
    "SubsidiaryAuthorizationId",
    "ReleaseDate",
    "AvailabilityEndDate",
    "BuyerAccounts",
    "State",
    "Targeting",
    "LastModifiedDate",
    "OfferSetId",
    "TargetAgreementId",
    "TargetAgreementIntent",
    "CreatedBySource",
];

/// The titles the fixture's AMI products are created with: distinct, and deliberately NOT
/// in alphabetical order, so a page ordered by `ProductTitle` is a different page from one
/// ordered by the attribute `Sort$SortBy` publishes as the `ListEntities` default.
const TITLES: &[&str] = &["charlie", "alpha", "delta"];

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The string at `pointer`, or the empty string when the member is absent.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The value of `member` on each item of the page at `pointer`: the page as an ORDER,
    /// which is what two sort attributes answer differently.
    fn order(&self, pointer: &str, member: &str) -> Vec<String> {
        self.list(pointer)
            .iter()
            .map(|item| {
                item.get(member)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Look again at change set `id` until its run has ENDED, which is the condition the
/// fixture waits on — never for a fixed span.
async fn await_the_end_of_the_run(router: &MultiServiceRouter, id: &str) {
    let deadline = std::time::Instant::now() + END_OF_RUN_DEADLINE;
    loop {
        let described = call(
            router,
            "GET",
            &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={id}"),
            None,
        )
        .await;
        let status = described.text("/Status");
        if ENDED.contains(&status.as_str()) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "change set {id:?} never ended its run: last status {status:?} with {:?}",
            described.body
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// A catalog holding one AMI product per entry of [`TITLES`], each created by a change set
/// of its own and applied before the next one starts — so the entities and the change sets
/// are in the order the titles are listed in, whatever the machine's speed.
async fn catalog_with_the_fixture_entities(router: &MultiServiceRouter) {
    for title in TITLES {
        let started = call(
            router,
            "POST",
            "/StartChangeSet",
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [{
                    "ChangeType": "CreateProduct",
                    "Entity": {"Type": "AmiProduct@1.0"},
                    "DetailsDocument": {"ProductTitle": title},
                }],
            })),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "the fixture's create of {title:?} must answer 200, got {} with {:?}",
            started.status, started.body
        );
        await_the_end_of_the_run(router, &started.text("/ChangeSetId")).await;
    }
}

/// One list under test: what it publishes for `Sort$SortBy`, and how to read its page.
struct ListCase {
    /// What the row is, named in every assertion.
    name: &'static str,
    /// The path the list is called at.
    uri: &'static str,
    /// The request, without a `Sort`.
    request: Value,
    /// Where the page it answers lives in the body.
    pointer: &'static str,
    /// The member of a page item that identifies it.
    identifier: &'static str,
    /// The attributes this list publishes, the DEFAULT first.
    published: Vec<&'static str>,
    /// Attributes this list does not publish.
    outside: Vec<&'static str>,
    /// An attribute whose page the fixture makes a DIFFERENT page from the default
    /// attribute's, or `None` for a list whose type the fixture holds nothing of.
    discriminator: Option<&'static str>,
}

/// Every attribute a `ListEntities` of `entity_type` orders by: the two every type carries,
/// then that type's own fields — the rule `Sort$SortBy` states in words ("In addition to
/// `LastModifiedDate` and `EntityId`, each `EntityType` might support additional fields").
fn entity_attributes(own_fields: &[&'static str]) -> Vec<&'static str> {
    let mut attributes = ENTITY_ATTRIBUTES.to_vec();
    attributes.extend(
        own_fields
            .iter()
            .copied()
            .filter(|field| !ENTITY_ATTRIBUTES.contains(field)),
    );
    attributes
}

/// The lists this service serves, each with the attributes it publishes.
fn cases() -> Vec<ListCase> {
    vec![
        ListCase {
            name: "ListChangeSets",
            uri: "/ListChangeSets",
            request: json!({"Catalog": CATALOG}),
            pointer: "/ChangeSetSummaryList",
            identifier: "ChangeSetId",
            published: CHANGE_SET_ATTRIBUTES.to_vec(),
            // The attributes the OTHER list publishes, which this one does not.
            outside: vec!["LastModifiedDate", "EntityId", "ProductTitle"],
            discriminator: None,
        },
        ListCase {
            name: "ListEntities of AmiProduct",
            uri: "/ListEntities",
            request: json!({"Catalog": CATALOG, "EntityType": "AmiProduct"}),
            pointer: "/EntitySummaryList",
            identifier: "EntityId",
            published: entity_attributes(AMI_PRODUCT_SORT_BY),
            // A `ListChangeSets` attribute, and a field only `OfferSortBy` names.
            outside: vec!["StartTime", "EndTime", "ProductId"],
            discriminator: Some("ProductTitle"),
        },
        ListCase {
            name: "ListEntities of Offer",
            uri: "/ListEntities",
            request: json!({"Catalog": CATALOG, "EntityType": "Offer"}),
            pointer: "/EntitySummaryList",
            identifier: "EntityId",
            published: entity_attributes(OFFER_SORT_BY),
            // A field only `AmiProductSortBy` names, and a `ListChangeSets` attribute.
            outside: vec!["ProductTitle", "StartTime"],
            discriminator: None,
        },
        ListCase {
            // `Seller` is one of the types `ListEntitiesRequest$EntityType` enumerates in
            // prose and the model declares no sort shape for, so it publishes the two
            // attributes every type carries and nothing else.
            name: "ListEntities of Seller",
            uri: "/ListEntities",
            request: json!({"Catalog": CATALOG, "EntityType": "Seller"}),
            pointer: "/EntitySummaryList",
            identifier: "EntityId",
            published: ENTITY_ATTRIBUTES.to_vec(),
            outside: vec!["ProductTitle", "Visibility", "StartTime"],
            discriminator: None,
        },
    ]
}

/// RULE, accepted half: every attribute a list publishes for `Sort$SortBy` orders a page
/// of that list.
#[tokio::test]
async fn every_attribute_a_list_publishes_orders_its_page() {
    let router = emulator();
    catalog_with_the_fixture_entities(&router).await;

    for list in cases() {
        for sort_by in &list.published {
            let case = format!("{} / Sort.SortBy {sort_by}", list.name);
            let mut body = list.request.clone();
            body["Sort"] = json!({"SortBy": sort_by});
            let answer = call(&router, "POST", list.uri, Some(body)).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: an attribute the list publishes must answer a page, got {} \
                 with {:?}",
                answer.status, answer.body
            );
        }
    }
}

/// RULE, defaulted half: a request naming no `Sort$SortBy` is ordered on the FIRST
/// attribute the list publishes — the same page that attribute answers when the request
/// names it, and (where the catalog holds entities of the type) a different page from the
/// one another published attribute answers.
#[tokio::test]
async fn an_absent_sort_by_orders_on_the_first_attribute_the_list_publishes() {
    let router = emulator();
    catalog_with_the_fixture_entities(&router).await;

    for list in cases() {
        let default = *list
            .published
            .first()
            .expect("every list under test publishes an attribute");
        let absent = call(&router, "POST", list.uri, Some(list.request.clone())).await;
        assert_eq!(
            absent.status, 200,
            "case {:?}: a request naming no SortBy must answer a page, got {} with {:?}",
            list.name, absent.status, absent.body
        );
        let mut named = list.request.clone();
        named["Sort"] = json!({"SortBy": default});
        let explicit = call(&router, "POST", list.uri, Some(named)).await;
        let (absent_order, explicit_order) = (
            absent.order(list.pointer, list.identifier),
            explicit.order(list.pointer, list.identifier),
        );
        assert_eq!(
            absent_order, explicit_order,
            "case {:?}: an absent SortBy must read as {default:?}, the first attribute the \
             list publishes, got {absent_order:?} against {explicit_order:?}",
            list.name
        );

        let Some(other) = list.discriminator else {
            continue;
        };
        let mut differently = list.request.clone();
        differently["Sort"] = json!({"SortBy": other});
        let other_order = call(&router, "POST", list.uri, Some(differently))
            .await
            .order(list.pointer, list.identifier);
        assert_ne!(
            absent_order, other_order,
            "case {:?}: ordering on {other:?} must be a different page from the default \
             {default:?}, got {other_order:?} for both",
            list.name
        );
    }
}

/// RULE, refused half: a `Sort$SortBy` outside the attributes the list publishes — even one
/// another list, or another entity type, publishes — carries the service's own modelled
/// `ValidationException`, its 422 and its one sentence, in every list.
#[tokio::test]
async fn an_attribute_a_list_does_not_publish_is_the_one_refusal() {
    let router = emulator();

    for list in cases() {
        for sort_by in &list.outside {
            let case = format!("{} / Sort.SortBy {sort_by}", list.name);
            let mut body = list.request.clone();
            body["Sort"] = json!({"SortBy": sort_by});
            let answer = call(&router, "POST", list.uri, Some(body)).await;
            assert_eq!(
                (answer.status, answer.error_code()),
                (422, "ValidationException"),
                "case {case:?}: an attribute the list does not publish must carry the \
                 modelled ValidationException and its 422, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            assert_eq!(
                answer.text("/Message"),
                format!("[Requested sort by '{sort_by}' is invalid. It should be one of '[]'.]"),
                "case {case:?}: expected the service's own sentence, got {:?}",
                answer.body
            );
        }
    }
}
