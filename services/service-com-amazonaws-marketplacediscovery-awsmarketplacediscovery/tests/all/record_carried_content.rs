// SPDX-License-Identifier: CC0-1.0

//! What a detail view reports for the content a record CARRIES, as opposed to content the
//! catalog could compose for every record alike.
//!
//! The rules under test:
//!
//! * A `Resource` reports the `resourceType` the stored resource IS and the `contentType` its
//!   stored value is in. `ResourceType` declares `MANUFACTURER_SUPPORT` ("Support information
//!   from the seller") and `MANUFACTURER_INSTRUCTIONS` ("Usage instructions from the seller")
//!   and `ResourceContentType` the four formats a value can be in
//!   (`smithy_query(query="shape",shape="ResourceType,ResourceContentType")`), so what a
//!   record reports for those two REQUIRED enums is a property of each stored resource — not
//!   of its position in a list every record of the catalog repeats. A client that branches on
//!   `contentType` to render a `mailto:`, a `tel:` or an anchor, or on `resourceType` to file
//!   a support contact apart from usage instructions, therefore reads what the record holds:
//!   records whose sellers publish different channels report different kinds, and a record
//!   whose seller publishes no support contact reports none.
//! * `promotionalMedia` and `sellerEngagements` carry exactly the elements the record holds.
//!   `PromotionalMedia` is "[e]mbedded promotional media provided by the creator of the
//!   product" and a `SellerEngagement` is "[a] way you can engage with the seller of a
//!   product" (`smithy_query(query="shape",shape="PromotionalMedia,SellerEngagement")`), both
//!   required lists of `@length ..100` — so a record whose creator published no media, or
//!   whose seller takes no engagement request, reports the EMPTY list rather than an element
//!   this catalog made up for it.
//! * A fulfillment option's `availableFromTime` is "[t]he date and time when the SaaS product
//!   became available for fulfillment" (`smithy_query(query="shape",
//!   shape="SaasFulfillmentOption")`): a fact about the record, so it is read off the record
//!   and does not move with the clock from one call to the next.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are all exercised end to end.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::state::now_secs;

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};

/// Seconds in a day, for the distance a stored availability instant keeps from the clock.
const DAY: i64 = 24 * 60 * 60;

/// Every `ResourceType` the model declares.
///
/// Source: `smithy_query(query="shape",shape="ResourceType")`.
const RESOURCE_TYPES: &[&str] = &["MANUFACTURER_SUPPORT", "MANUFACTURER_INSTRUCTIONS"];

/// Every `ResourceContentType` the model declares.
///
/// Source: `smithy_query(query="shape",shape="ResourceContentType")`.
const RESOURCE_CONTENT_TYPES: &[&str] = &["EMAIL", "PHONE_NUMBER", "LINK", "OTHER"];

/// Every `SellerEngagementType` the model declares.
///
/// Source: `smithy_query(query="shape",shape="SellerEngagementType")`.
const ENGAGEMENT_TYPES: &[&str] = &[
    "REQUEST_FOR_PRIVATE_OFFER",
    "REQUEST_FOR_DEMO",
    "EXPRESS_PRIVATE_OFFER",
    "BUY_NOW",
    "TRY_FOR_FREE",
];

/// Every record of the catalog as a detail view reports it: each listing under its own id and
/// each product the listing associates under its own.
///
/// Rows for the tables below: the whole catalog, so the rules are checked over every tier of
/// it rather than over the record a flow happens to arrive at first.
async fn every_record(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut records: BTreeMap<String, Value> = BTreeMap::new();
    for summary in whole_catalog(router).await {
        let listing_id = text(&summary, "listingId");
        let listing = ok(
            router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        for entity in array(&listing, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            let detail = ok(
                router,
                "getProduct",
                &json!({ "productId": product_id.clone() }),
            )
            .await;
            records.insert(format!("getProduct {product_id}"), detail);
        }
        records.insert(format!("getListing {listing_id}"), listing);
    }
    assert!(
        records.len() > 25,
        "case setup: the catalog must hold many records to read, got {}",
        records.len()
    );
    records
}

/// Whether `value` is in the format `content_type` declares, which is what
/// `Resource$contentType` ("[t]he format of the resource content, such as a URL, email
/// address, or text") states about it.
fn in_declared_format(content_type: &str, value: &str) -> bool {
    match content_type {
        "EMAIL" => value.contains('@') && !value.contains(' '),
        "PHONE_NUMBER" => {
            value.starts_with('+') && value.chars().filter(char::is_ascii_digit).count() >= 7
        }
        "LINK" => value.starts_with("https://") || value.starts_with("http://"),
        "OTHER" => !value.trim().is_empty(),
        _ => false,
    }
}

/// The `(resourceType, contentType)` pairs a record reports, in the order it reports them.
fn resource_kinds(record: &Value) -> Vec<(String, String)> {
    array(record, "resources")
        .iter()
        .map(|resource| (text(resource, "resourceType"), text(resource, "contentType")))
        .collect()
}

/// RULE: each `Resource` a record reports carries the `resourceType` the stored resource is
/// and the `contentType` its stored value is in — so the kinds a record reports are its own,
/// records of different sellers report different kinds, and a record whose seller publishes no
/// support contact reports no `MANUFACTURER_SUPPORT` resource at all.
///
/// Rows: every record of the catalog — each listing and each product it associates, across
/// every tier of the seeded catalog.
#[tokio::test]
async fn a_records_resources_report_the_kinds_the_record_holds() {
    let router = router();
    let records = every_record(&router).await;

    let mut kinds_seen: BTreeSet<Vec<(String, String)>> = BTreeSet::new();
    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut without_support = 0_usize;
    let mut without_instructions = 0_usize;
    for (case, record) in &records {
        let resources = array(record, "resources");
        assert!(
            resources.len() <= 100,
            "case {case}: ResourceList holds at most 100 resources, got {}",
            resources.len()
        );
        for resource in &resources {
            let resource_type = text(resource, "resourceType");
            let content_type = text(resource, "contentType");
            let value = text(resource, "value");
            assert!(
                RESOURCE_TYPES.contains(&resource_type.as_str()),
                "case {case}: resourceType must be a modelled value, got {resource_type:?}"
            );
            assert!(
                RESOURCE_CONTENT_TYPES.contains(&content_type.as_str()),
                "case {case}: contentType must be a modelled value, got {content_type:?}"
            );
            assert!(
                in_declared_format(&content_type, &value),
                "case {case} / contentType={content_type}: the value must be in the format the \
                 resource declares, got {value:?}"
            );
            pairs.insert((resource_type, content_type));
        }
        let kinds = resource_kinds(record);
        without_support += usize::from(
            !kinds
                .iter()
                .any(|(resource_type, _)| resource_type == "MANUFACTURER_SUPPORT"),
        );
        without_instructions += usize::from(
            !kinds
                .iter()
                .any(|(resource_type, _)| resource_type == "MANUFACTURER_INSTRUCTIONS"),
        );
        kinds_seen.insert(kinds);
    }

    assert!(
        kinds_seen.len() > 2,
        "case the whole catalog: the resources a record carries are its own, so records must \
         report differing kinds, got {kinds_seen:?}"
    );
    assert!(
        without_support > 0,
        "case the whole catalog: a record whose seller publishes no support contact must report \
         none, got {without_support} such records"
    );
    assert!(
        without_instructions > 0,
        "case the whole catalog: a record whose seller publishes no usage instructions must \
         report none, got {without_instructions} such records"
    );
    for resource_type in RESOURCE_TYPES {
        for content_type in RESOURCE_CONTENT_TYPES {
            let supported = *resource_type == "MANUFACTURER_SUPPORT";
            let held = pairs.contains(&((*resource_type).to_string(), (*content_type).to_string()));
            // Support information reaches a buyer in every format the model declares — a
            // mailbox, a telephone line, a portal page and text — so each pair is reachable
            // somewhere in the catalog and a client branching on `contentType` meets it.
            if supported {
                assert!(
                    held,
                    "case ({resource_type}, {content_type}): some record must report support in \
                     that format, got {pairs:?}"
                );
            }
        }
    }
    assert!(
        pairs.contains(&(
            "MANUFACTURER_INSTRUCTIONS".to_string(),
            "LINK".to_string()
        )) && pairs.contains(&(
            "MANUFACTURER_INSTRUCTIONS".to_string(),
            "OTHER".to_string()
        )),
        "case MANUFACTURER_INSTRUCTIONS: usage instructions must be reachable both as a page \
         and as text, got {pairs:?}"
    );
}

/// RULE: `promotionalMedia` and `sellerEngagements` report exactly the elements the record
/// holds — the empty list for a record whose creator published no media or whose seller takes
/// no engagement request — and a second read of the same id restates the first, because the
/// content is held rather than composed per call.
///
/// Rows: every record of the catalog, plus a re-read of a sample of them.
#[tokio::test]
async fn media_and_engagements_are_only_what_the_record_holds() {
    let router = router();
    let records = every_record(&router).await;

    let mut with_media = 0_usize;
    let mut without_media = 0_usize;
    let mut with_engagements = 0_usize;
    let mut without_engagements = 0_usize;
    for (case, record) in &records {
        let media = array(record, "promotionalMedia");
        match media.is_empty() {
            true => without_media += 1,
            false => with_media += 1,
        }
        for medium in &media {
            let embedded = medium
                .as_object()
                .map(|object| object.keys().cloned().collect::<Vec<String>>())
                .unwrap_or_default();
            assert_eq!(
                embedded.len(),
                1,
                "case {case}: a promotional medium carries exactly one media type, got {medium}"
            );
        }

        let engagements = array(record, "sellerEngagements");
        match engagements.is_empty() {
            true => without_engagements += 1,
            false => with_engagements += 1,
        }
        let mut kinds: BTreeSet<String> = BTreeSet::new();
        for engagement in &engagements {
            let engagement_type = text(engagement, "engagementType");
            assert!(
                ENGAGEMENT_TYPES.contains(&engagement_type.as_str()),
                "case {case}: engagementType must be a modelled value, got {engagement_type:?}"
            );
            assert_eq!(
                text(engagement, "contentType"),
                "LINK",
                "case {case}: SellerEngagementContentType declares LINK alone, got {engagement}"
            );
            let value = text(engagement, "value");
            assert!(
                value.starts_with("https://") || value.starts_with("http://"),
                "case {case}: an engagement names the page a buyer engages at, got {value:?}"
            );
            assert!(
                kinds.insert(engagement_type.clone()),
                "case {case}: no engagement kind is offered twice, got {engagements:?}"
            );
        }
    }

    assert!(
        with_media > 0 && without_media > 0,
        "case the whole catalog: it must hold records carrying promotional media and records \
         carrying none, got {with_media} with and {without_media} without"
    );
    assert!(
        with_engagements > 0 && without_engagements > 0,
        "case the whole catalog: it must hold records offering engagements and records offering \
         none, got {with_engagements} with and {without_engagements} without"
    );

    // A second read of a record restates the first: both lists are held, not composed.
    for (case, record) in records.iter().step_by(records.len() / 5) {
        let (operation, input) = match record.get("productId") {
            Some(product_id) => ("getProduct", json!({ "productId": product_id })),
            None => (
                "getListing",
                json!({ "listingId": text(record, "listingId") }),
            ),
        };
        let again = ok(&router, operation, &input).await;
        for member in ["promotionalMedia", "sellerEngagements", "resources"] {
            assert_eq!(
                again.get(member),
                record.get(member),
                "case {case}: a second read must restate {member}"
            );
        }
    }
}

/// RULE: a fulfillment option's `availableFromTime` is read off the record — a stored instant
/// in the past that two reads agree on, that two independently seeded emulators agree on, and
/// that differs between records — rather than a value taken from the clock at the moment of
/// the call or of the seeding.
///
/// Rows: every product of the catalog whose options carry an availability instant, which spans
/// the option types that have one (SaaS, machine image, CloudFormation template).
#[tokio::test]
async fn an_options_availability_instant_is_read_off_the_record() {
    let router = router();
    // A second emulator, seeded independently of the first: a stored property of a record is
    // the same in both, a value derived from when the catalog was built need not be.
    let elsewhere = crate::catalog_drilldown::router();
    let mut instants: BTreeMap<String, f64> = BTreeMap::new();
    let mut products = 0_usize;
    for summary in whole_catalog(&router).await {
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": text(&summary, "listingId") }),
        )
        .await;
        for entity in array(&listing, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            let input = json!({ "productId": product_id.clone(), "maxResults": 50 });
            let page = ok(&router, "listFulfillmentOptions", &input).await;
            // Read again: a reporting operation answers from held state, so the instants the
            // second read reports are the first read's.
            let again = ok(&router, "listFulfillmentOptions", &input).await;
            assert_eq!(
                again, page,
                "case {product_id}: a second read must restate the stored options"
            );
            let other = ok(&elsewhere, "listFulfillmentOptions", &input).await;
            products += 1;
            for option in array(&page, "fulfillmentOptions") {
                let Some(object) = option.as_object() else {
                    continue;
                };
                for (member, body) in object {
                    let Some(available_from) =
                        body.get("availableFromTime").and_then(Value::as_f64)
                    else {
                        continue;
                    };
                    let case = format!("{product_id} {member}");
                    // A stored instant the product became available: in the past, and far
                    // enough from the clock that a value read off the clock could not pass.
                    #[allow(clippy::cast_precision_loss)]
                    let floor = (now_secs() - DAY) as f64;
                    assert!(
                        available_from < floor,
                        "case {case}: availableFromTime must be the stored instant the product \
                         became available, got {available_from} against {floor}"
                    );
                    // The catalog STATES the date a record became available for fulfillment,
                    // so the instant falls on a whole day — which a reading of the clock, taken
                    // whenever the catalog happened to be built, does not.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                    let day_aligned = (available_from as i64) % DAY == 0;
                    assert!(
                        day_aligned,
                        "case {case}: availableFromTime must be the date the record states, got \
                         {available_from}"
                    );
                    instants.insert(case, available_from);
                }
            }
            assert_eq!(
                other, page,
                "case {product_id}: a record's stored options are the same in an independently \
                 seeded catalog"
            );
        }
    }

    assert!(
        products > 25,
        "case setup: the catalog's products must be read, got {products}"
    );
    let distinct: BTreeSet<String> = instants
        .values()
        .map(std::string::ToString::to_string)
        .collect();
    assert!(
        instants.len() > 10 && distinct.len() > 1,
        "case the whole catalog: each record's availability instant is its own, got {} options \
         carrying one and {} distinct instants",
        instants.len(),
        distinct.len()
    );
}
