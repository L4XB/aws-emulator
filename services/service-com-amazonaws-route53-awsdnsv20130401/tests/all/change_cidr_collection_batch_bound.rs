// SPDX-License-Identifier: CC0-1.0

//! RULE: the changes one `ChangeCidrCollection` request carries are held to the count this
//! API ACCEPTS — `MAX_CHANGES`, read off the answers the service is recorded giving (a
//! request carrying exactly that many changes is served; one carrying a single change more is
//! refused, in the sentence that constant quotes) — with NOTHING applied when the request is
//! past it.
//!
//! The modelled `@length max 1000` on `CidrCollectionChanges` is the bound on the FIELD, and
//! the request schema enforces it as the content model of the `Changes` element
//! (`MAX_CHANGE_LIST_CHILDREN`). Both refusals are recorded, so this suite drives both, and
//! each is worded the way the service words that class:
//!
//! * a `Changes` element carrying more items than its content model admits is refused while
//!   the request is PARSED — the schema violation naming the element the model has no place
//!   for, where in the body it was found, and nothing of the request's parameters
//!   (`crate::service::xml_schema`);
//! * a request whose change list is past the count the API accepts is refused by the handler
//!   through the parameter-validation envelope this service states every modelled bound in,
//!   quoting the list the request submitted (`crate::service::submitted_change_list`).
//!
//! And the other half: a list inside the accepted count is applied WHOLE, so the refusals
//! above are about the bounds and not about the operation.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! CIDR suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client sees.
//! The rows differ along what the rules generalise over — how many changes the request
//! carries, which side of each bound that count falls on, the element one change arrives in,
//! and the blocks one change carries — rather than merely renaming a collection.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::service::submitted_change_list::MAX_CHANGES;
use service_com_amazonaws_route53_awsdnsv20130401::service::xml_schema::MAX_CHANGE_LIST_CHILDREN;

use crate::cidr_collection_blocks::create_collection;
use crate::hosted_zone_records::{call, router, Reply};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The location every change below names.
const LOCATION: &str = "edge_a";

/// The block the change at `index` carries, distinct across the whole request so a served
/// batch is read back as the blocks it carried.
fn block_of(index: usize) -> String {
    format!("10.{}.{}.0/24", index / 256, index % 256)
}

/// One change element, spelled as `item` — the element name is the sender's, since the list
/// member of `CidrCollectionChanges` declares no `@xmlName`.
fn change(item: &str, index: usize) -> String {
    format!(
        "<{item}><LocationName>{LOCATION}</LocationName><Action>PUT</Action>\
         <CidrList><Cidr>{}</Cidr></CidrList></{item}>",
        block_of(index)
    )
}

/// A `ChangeCidrCollection` body carrying `changes` changes, each naming one block of its own.
fn batch_body(changes: usize, item: &str) -> String {
    let items: String = (0..changes).map(|index| change(item, index)).collect();
    format!(
        "<ChangeCidrCollectionRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <Changes>{items}</Changes></ChangeCidrCollectionRequest>"
    )
}

/// The clause a batch of `changes` changes must be refused with, written out here rather than
/// taken from the implementation so the wording is pinned independently: the envelope, the
/// member, the count the API accepts, and the submitted list printed as the AWS SDKs print a
/// list of modelled structures.
fn expected_clause(changes: usize) -> String {
    let printed: Vec<String> = (0..changes)
        .map(|index| {
            format!(
                "Change(locationName={LOCATION}, action=PUT, cIDRList=[{}])",
                block_of(index)
            )
        })
        .collect();
    format!(
        "1 validation error detected: Value '[{}]' at 'changes' failed to satisfy constraint: \
         Member must have length less than or equal to {MAX_CHANGES}",
        printed.join(", ")
    )
}

/// Submit `body` as a change to the collection `id`.
async fn submit(router: &MultiServiceRouter, id: &str, body: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/cidrcollection/{id}"),
        body,
    )
    .await
}

/// The locations the collection `id` reports, in the order `ListCidrLocations` reports them.
async fn locations(router: &MultiServiceRouter, id: &str) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/cidrcollection/{id}"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListCidrLocations, got {} with body {}",
        listed.status, listed.body
    );
    listed
        .all("LocationName")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The blocks the collection `id` holds, as `ListCidrBlocks` reports them.
async fn blocks(router: &MultiServiceRouter, id: &str) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/cidrcollection/{id}/cidrblocks?maxresults=1000"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListCidrBlocks, got {} with body {}",
        listed.status, listed.body
    );
    listed
        .all("CidrBlock")
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_change_list_past_the_count_the_api_accepts_is_refused_quoting_that_list() {
    // The rows span the counts past the accepted one — one past it, and far past it while
    // still inside the content model, so the refusal is the parameter validation's and not
    // the parse's.
    let router = router();
    let id = create_collection(&router, "accepted-count").await;

    for over in [MAX_CHANGES + 1, MAX_CHANGE_LIST_CHILDREN / 2] {
        let case = format!("{over} changes");
        let refused = submit(&router, &id, &batch_body(over, "member")).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.first("Error/Message").unwrap_or_default(),
            expected_clause(over),
            "case {case:?}: expected the clause naming the member, the count and the \
             submitted list"
        );
        // "Route 53 validates the changes in the request and then either makes all or none
        // of the changes": a refused batch leaves the collection exactly as it was.
        assert!(
            locations(&router, &id).await.is_empty(),
            "case {case:?}: a refused batch must leave the collection holding nothing"
        );
    }
}

#[tokio::test]
async fn one_change_list_past_the_content_models_bound_is_refused_as_a_schema_violation() {
    // The rows span the item element one change arrives in and how far past the content
    // model's bound the list is.
    let router = router();
    let id = create_collection(&router, "schema-bound").await;

    for item in ["member", "Change"] {
        for over in [MAX_CHANGE_LIST_CHILDREN + 1, MAX_CHANGE_LIST_CHILDREN + 8] {
            let case = format!("{over} items spelled as {item}");
            let refused = submit(&router, &id, &batch_body(over, item)).await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, INVALID_INPUT),
                "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
                refused.status,
                refused.body
            );
            let message = refused.first("Error/Message").unwrap_or_default();
            let expected = format!(
                "cvc-complex-type.2.4.d: Invalid content was found starting with element \
                 '{item}'. No child element is expected at this point."
            );
            assert!(
                message.starts_with("Invalid XML ;") && message.contains(&expected),
                "case {case:?}: expected the parse failure stating {expected:?}, got {message:?}"
            );
            assert!(
                locations(&router, &id).await.is_empty(),
                "case {case:?}: a refused batch must leave the collection holding nothing"
            );
        }
    }
}

#[tokio::test]
async fn a_change_list_inside_the_accepted_count_is_applied_whole() {
    // The other half of the bounds above: every change the request carried is applied. The
    // rows span the count, including the accepted count exactly.
    let router = router();

    for changes in [1, 3, MAX_CHANGES] {
        let case = format!("{changes} change(s)");
        let id = create_collection(&router, &format!("applied-whole-{changes}")).await;
        let served = submit(&router, &id, &batch_body(changes, "member")).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected 200 from ChangeCidrCollection, got {} with body {}",
            served.status, served.body
        );
        let mut expected: Vec<String> = (0..changes).map(block_of).collect();
        expected.sort();
        let mut held = blocks(&router, &id).await;
        held.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected every block the request carried to be held"
        );
        assert_eq!(
            locations(&router, &id).await,
            vec![LOCATION.to_string()],
            "case {case:?}: the served batch must leave the location it named"
        );
    }
}
