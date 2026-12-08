// SPDX-License-Identifier: CC0-1.0

//! What a fulfillment option's identifier identifies.
//!
//! The rule under test: `fulfillmentOptionId` is "[t]he unique identifier of the fulfillment
//! option" (`smithy_query(query="shape",shape="SaasFulfillmentOption")`, and the member of
//! the same name on every other arm of the `FulfillmentOption` union), and no operation of
//! this service takes one as INPUT — a caller never names a fulfillment option, it reads the
//! one the service issued for it. So the identifier is the service's own handle for that
//! option: it carries no part of the product it fulfils, whose id the read was made by, and
//! no part of the route it delivers, which the option reports in `fulfillmentOptionType`;
//! it is the same on every read of the same option; and no two options of the catalog carry
//! one identifier.
//!
//! An identifier that spelled either of them would let a client read one record's identity
//! out of another record's id — a relationship the service does not publish — so the rule is
//! asserted on EVERY arm of the union the catalog delivers, not only on the SaaS one.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table
//! and the handlers are all exercised end to end.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::FULFILLMENT_OPTION_TYPE_VALUES;

use crate::catalog_drilldown::{array, ok, router, text};

/// The page size a read that is not testing pagination asks for: `ListFulfillmentOptions`
/// bounds `maxResults` at 50, which is far more options than any product of this catalog
/// offers.
const WHOLE_PAGE: i64 = 50;

/// How many of the catalog's listings the sample below walks, beside the per-route rows: the
/// catalog's hand-written records come first in listing-id order and its derived tiers after,
/// so stepping through the whole page spans every tier while keeping the call count bounded.
const SAMPLED_LISTINGS: usize = 12;

/// One fulfillment option as a client reads it: the union member it arrived in and that
/// member's body.
fn served(option: &Value) -> (String, Value) {
    let object = option
        .as_object()
        .expect("every element of fulfillmentOptions is a union object");
    let (member, body) = object
        .iter()
        .next()
        .expect("a union element carries exactly one member");
    (member.clone(), body.clone())
}

/// The product ids one listing associates.
async fn products_of_listing(router: &MultiServiceRouter, listing_id: &str) -> Vec<String> {
    let listing = ok(router, "getListing", &json!({ "listingId": listing_id })).await;
    array(&listing, "associatedEntities")
        .iter()
        .filter_map(|entity| entity.get("product").map(|product| text(product, "productId")))
        .collect()
}

/// Every fulfillment option of `product_id`, as `(union member, body)`.
async fn options_of(router: &MultiServiceRouter, product_id: &str) -> Vec<(String, Value)> {
    let body = ok(
        router,
        "listFulfillmentOptions",
        &json!({ "productId": product_id, "maxResults": WHOLE_PAGE }),
    )
    .await;
    let options = array(&body, "fulfillmentOptions");
    assert!(
        !options.is_empty(),
        "case {product_id}: a catalog product reports how it is fulfilled, got {body}"
    );
    options.iter().map(served).collect()
}

/// The first product of a listing the catalog holds for each `FulfillmentOptionType` the
/// model declares, so every arm of the union is covered.
async fn a_product_per_route(router: &MultiServiceRouter) -> Vec<String> {
    let mut products: Vec<String> = Vec::new();
    for option_type in FULFILLMENT_OPTION_TYPE_VALUES {
        let page = ok(
            router,
            "searchListings",
            &json!({
                "maxResults": 100,
                "filters": [{
                    "filterType": "FULFILLMENT_OPTION_TYPE",
                    "filterValues": [option_type],
                }],
            }),
        )
        .await;
        let summaries = array(&page, "listingSummaries");
        assert!(
            !summaries.is_empty(),
            "case setup {option_type}: the catalog must hold a listing fulfilled that way, got \
             {page}"
        );
        let listing_id = text(&summaries[0], "listingId");
        for product_id in products_of_listing(router, &listing_id).await {
            if !products.contains(&product_id) {
                products.push(product_id);
            }
        }
    }
    products
}

/// A sample of the catalog's listing ids, spanning its seeding tiers.
async fn sampled_listings(router: &MultiServiceRouter) -> Vec<String> {
    let page = ok(router, "searchListings", &json!({ "maxResults": 100 })).await;
    let summaries = array(&page, "listingSummaries");
    assert!(
        summaries.len() > SAMPLED_LISTINGS,
        "case setup: the catalog must hold more listings than the sample, got {}",
        summaries.len()
    );
    summaries
        .iter()
        .step_by((summaries.len() / SAMPLED_LISTINGS).max(1))
        .map(|summary| text(summary, "listingId"))
        .collect()
}

/// The words of a record id that identify the record: the parts long enough that finding one
/// inside an issued identifier could not be chance.
fn identifying_words(record_id: &str) -> Vec<&str> {
    record_id.split('-').filter(|part| part.len() >= 4).collect()
}

/// RULE: the `fulfillmentOptionId` a product's option reports is an identifier the service
/// issued for that option alone — it carries no part of the product's id and no part of the
/// route it delivers — and no two options of the catalog carry one identifier.
///
/// Rows: a product fulfilled through EVERY `FulfillmentOptionType` the model declares, so
/// every arm of the `FulfillmentOption` union is covered, plus a sample of listings spanning
/// the catalog's seeding tiers; they differ along what the rule generalises over — the route
/// delivered, how many routes one product offers, and which tier wrote the record.
#[tokio::test]
async fn an_issued_fulfillment_option_id_names_no_other_record() {
    let router = router();

    let mut product_ids = a_product_per_route(&router).await;
    for listing_id in sampled_listings(&router).await {
        for product_id in products_of_listing(&router, &listing_id).await {
            if !product_ids.contains(&product_id) {
                product_ids.push(product_id);
            }
        }
    }

    let mut issued: BTreeMap<String, String> = BTreeMap::new();
    let mut routes: BTreeSet<String> = BTreeSet::new();
    for product_id in &product_ids {
        for (member, option) in options_of(&router, product_id).await {
            let option_id = text(&option, "fulfillmentOptionId");
            let option_type = text(&option, "fulfillmentOptionType");
            let case = format!("{product_id} {member}");
            assert!(
                !option_id.is_empty(),
                "case {case}: an option reports the identifier the service issued it, got \
                 {option}"
            );
            assert!(
                !option_id.contains(product_id.as_str()),
                "case {case}: expected an identifier of the option alone, got {option_id:?} \
                 carrying the product id"
            );
            for word in identifying_words(product_id) {
                assert!(
                    !option_id.contains(word),
                    "case {case}: expected an identifier of the option alone, got \
                     {option_id:?} carrying {word:?} of the product id"
                );
            }
            // The route, in each form an identifier built from it would spell: the type as
            // the model writes it and the two ways its underscores are usually dropped.
            let lower = option_type.to_lowercase();
            for route in [
                option_type.clone(),
                lower.clone(),
                lower.replace('_', "-"),
                lower.replace('_', ""),
            ] {
                assert!(
                    !option_id.contains(&route),
                    "case {case}: the route is reported in fulfillmentOptionType, so the \
                     identifier must not spell it, got {option_id:?} carrying {route:?}"
                );
            }
            if let Some(held) = issued.insert(option_id.clone(), case.clone()) {
                panic!("case {case}: {held} already carries the identifier {option_id}");
            }
            routes.insert(option_type);
        }
    }

    let modelled: BTreeSet<String> = FULFILLMENT_OPTION_TYPE_VALUES
        .iter()
        .map(|option_type| (*option_type).to_string())
        .collect();
    assert_eq!(
        routes, modelled,
        "case setup: the rule must be asserted on every arm of the union, got {routes:?}"
    );
    assert!(
        issued.len() > modelled.len(),
        "case setup: the sample must cover more options than one per route, got {}",
        issued.len()
    );
}

/// RULE: an option's identifier is the service's own handle for it, so the same option
/// reports the same identifier on every read, and two options of ONE product — which differ
/// only in the route they deliver — carry unrelated identifiers of their own.
///
/// Rows: every product of a sample spanning the catalog's tiers, including the products their
/// records offer through two routes.
#[tokio::test]
async fn an_option_reports_the_same_identifier_on_every_read() {
    let router = router();
    let mut multi_route = 0_usize;
    let mut single_route = 0_usize;
    for listing_id in sampled_listings(&router).await {
        for product_id in products_of_listing(&router, &listing_id).await {
            let first: Vec<String> = options_of(&router, &product_id)
                .await
                .iter()
                .map(|(_, option)| text(option, "fulfillmentOptionId"))
                .collect();
            let again: Vec<String> = options_of(&router, &product_id)
                .await
                .iter()
                .map(|(_, option)| text(option, "fulfillmentOptionId"))
                .collect();
            assert_eq!(
                again, first,
                "case {product_id}: a second read must report the same identifiers"
            );
            let distinct: BTreeSet<&String> = first.iter().collect();
            assert_eq!(
                distinct.len(),
                first.len(),
                "case {product_id}: each option of a product carries an identifier of its \
                 own, got {first:?}"
            );
            match first.len() > 1 {
                true => multi_route += 1,
                false => single_route += 1,
            }
        }
    }
    assert!(
        multi_route > 0 && single_route > 0,
        "case setup: the sample must cover products fulfilled through one route and through \
         several, got {multi_route} and {single_route}"
    );
}
