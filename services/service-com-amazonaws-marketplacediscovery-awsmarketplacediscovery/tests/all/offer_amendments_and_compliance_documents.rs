// SPDX-License-Identifier: CC0-1.0

//! What the catalog reports for the surface the upstream model declares today: the agreement
//! an offer AMENDS, the compliance documents its seller of record publishes, and the
//! fulfillment routes a product is delivered through.
//!
//! The rules under test, each asserted over a table or over the whole seeded catalog rather
//! than over one request:
//!
//! 1. an offer reports `amendmentAgreementId` off its own record — "[t]he identifier of the
//!    existing agreement that this offer would amend" — and carries the `AMENDMENT` badge
//!    exactly where it does, because a badge RESTATES an attribute the record already has
//!    (`PurchaseOptionBadgeType`'s `AMENDMENT`: "[t]he purchase option amends an existing
//!    agreement");
//! 2. `sellerComplianceDocuments` is "[c]ompliance documents provided by the seller", keyed by
//!    `CountryCode`, so an offer reports the documents its SELLER OF RECORD published: two
//!    offers of one seller report one set, an offer of a seller that filed none carries no map
//!    at all, and each document is a `LINK` to a page this emulator serves on the address the
//!    answering request arrived on;
//! 3. every `FulfillmentOptionType` the model declares is displayed by one name wherever it
//!    appears — a product's option and a record's summary of that option both carry
//!    "[a] human-readable name for the fulfillment option type" — so the catalog names every
//!    modelled route and two views of one route cannot disagree about what it is called.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end, and every published address is fetched the way a
//! browser holding one does: anonymously, over the path alone.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::{
    FULFILLMENT_OPTION_TYPE_VALUES, SELLER_COMPLIANCE_DOCUMENT_TYPE_VALUES,
};
use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::state::{
    fulfillment_option_display_name, FULFILLMENT_OPTION_TYPE_DISPLAY_NAMES,
    PURCHASE_OPTION_BADGE_DISPLAY_NAMES,
};

use crate::catalog_drilldown::{array, ok, router, text};
use crate::listing_media_addresses::{fetch, router_served_at};

/// The badge type an amended agreement is restated by.
const AMENDMENT: &str = "AMENDMENT";

/// The modelled bounds of an `AgreementResourceId`, which `amendmentAgreementId` targets
/// (`smithy_query(query="shape",shape="GetOfferOutput")`): `@length(1..64)` and
/// `@pattern("^[A-Za-z0-9_/-]+$")`.
const AGREEMENT_RESOURCE_ID_LENGTH: std::ops::RangeInclusive<usize> = 1..=64;

/// The endpoint bases the announcement rows below serve the emulator at: two addresses this
/// process can answer requests on, so an announced address cannot be a constant.
const SERVED_BASES: [&str; 2] = ["https://127.0.0.1:9297", "https://localhost:39355"];

/// Every purchase option of the catalog of `option_type`, paging until the service reports no
/// more — the catalog holds more purchase options than one page.
async fn every_purchase_option(router: &MultiServiceRouter, option_type: &str) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut token = String::new();
    loop {
        let mut input = json!({
            "maxResults": 100,
            "filters": [{ "filterType": "PURCHASE_OPTION_TYPE", "filterValues": [option_type] }],
        });
        if !token.is_empty() {
            input["nextToken"] = Value::String(token.clone());
        }
        let page = ok(router, "listPurchaseOptions", &input).await;
        rows.extend(array(&page, "purchaseOptions"));
        token = text(&page, "nextToken");
        if token.is_empty() {
            break;
        }
    }
    assert!(
        rows.len() > 2,
        "case setup: the catalog must hold several {option_type} purchase options, got {}",
        rows.len()
    );
    rows
}

/// Every offer of the catalog, as `GetOffer` answers it, keyed by offer id.
async fn every_offer(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut offers: BTreeMap<String, Value> = BTreeMap::new();
    for row in every_purchase_option(router, "OFFER").await {
        let offer_id = text(&row, "purchaseOptionId");
        let offer = ok(router, "getOffer", &json!({ "offerId": offer_id.clone() })).await;
        offers.insert(offer_id, offer);
    }
    offers
}

/// The badge types a response's `badges` list carries.
fn badge_types(body: &Value) -> BTreeSet<String> {
    array(body, "badges")
        .iter()
        .map(|badge| text(badge, "badgeType"))
        .collect()
}

/// The seller profile an offer is sold by.
fn seller_profile(offer: &Value) -> String {
    offer
        .get("sellerOfRecord")
        .map(|seller| text(seller, "sellerProfileId"))
        .unwrap_or_default()
}

/// The compliance documents an offer reports, as `(countryCode, documents)` pairs, and `None`
/// when the offer carries no map at all.
fn compliance_documents(offer: &Value) -> Published {
    let map = offer.get("sellerComplianceDocuments")?.as_object()?.clone();
    Some(
        map.into_iter()
            .map(|(country_code, documents)| {
                (
                    country_code,
                    documents.as_array().cloned().unwrap_or_default(),
                )
            })
            .collect(),
    )
}

/// The compliance documents one offer reports: the countries they are keyed by and the
/// documents published under each, and `None` for an offer that carries no map at all.
type Published = Option<BTreeMap<String, Vec<Value>>>;

/// RULE 1: an offer reports the agreement it would amend off its own record, and the
/// `AMENDMENT` badge appears exactly where that record names one — in the detail read and in
/// the purchase-option list alike.
///
/// Rows: every offer the catalog holds, which differ along what the rule generalises over —
/// whether the record names an amended agreement, whether it names a REPLACED one as well,
/// its visibility scope, its availability dates and its renewal terms.
#[tokio::test]
async fn an_offer_badges_the_agreement_its_own_record_amends() {
    let router = router();
    let listed: BTreeMap<String, Value> = every_purchase_option(&router, "OFFER")
        .await
        .into_iter()
        .map(|row| (text(&row, "purchaseOptionId"), row))
        .collect();

    let mut amending = 0_usize;
    let mut plain = 0_usize;
    for (offer_id, offer) in every_offer(&router).await {
        let amended = offer
            .get("amendmentAgreementId")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let badges = badge_types(&offer);
        match &amended {
            Some(agreement) => {
                assert!(
                    AGREEMENT_RESOURCE_ID_LENGTH.contains(&agreement.chars().count())
                        && agreement
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_/-".contains(c)),
                    "case {offer_id}: amendmentAgreementId is an AgreementResourceId, got \
                     {agreement:?}"
                );
                assert!(
                    badges.contains(AMENDMENT),
                    "case {offer_id}: an offer amending {agreement:?} must badge it, got \
                     {badges:?}"
                );
                amending += 1;
            }
            None => {
                assert!(
                    !badges.contains(AMENDMENT),
                    "case {offer_id}: an offer that amends no agreement may not badge one, got \
                     {badges:?}"
                );
                plain += 1;
            }
        }

        // The badge displays the name the catalog displays that type by, and the list read
        // reports the detail read's badges for the same record.
        for badge in array(&offer, "badges") {
            let badge_type = text(&badge, "badgeType");
            let expected = PURCHASE_OPTION_BADGE_DISPLAY_NAMES
                .iter()
                .find(|(known, _)| *known == badge_type)
                .map(|(_, name)| (*name).to_string())
                .unwrap_or_default();
            assert_eq!(
                text(&badge, "displayName"),
                expected,
                "case {offer_id}: badge {badge_type} must display as {expected:?}, got {badge}"
            );
        }
        let row = listed
            .get(&offer_id)
            .unwrap_or_else(|| panic!("case {offer_id}: the offer must be listed"));
        assert_eq!(
            badge_types(row),
            badges,
            "case {offer_id}: the list and the detail read must report one badge set"
        );

        // Reading again answers the same record: the amendment is held, not composed per
        // call.
        let again = ok(&router, "getOffer", &json!({ "offerId": &offer_id })).await;
        assert_eq!(
            again.get("amendmentAgreementId"),
            offer.get("amendmentAgreementId"),
            "case {offer_id}: a second read must restate the amended agreement"
        );
    }

    assert!(
        amending > 0 && plain > 0,
        "case the whole catalog: the rule must be asserted on offers that amend an agreement \
         and on offers that do not, got {amending} amending and {plain} plain"
    );
}

/// RULE 1, for an offer SET: the set badges an amended agreement only when every offer it
/// bundles names one, because a badge on the set claims its attribute of the whole bundle.
#[tokio::test]
async fn an_offer_set_badges_an_amendment_only_when_every_bundled_offer_amends() {
    let router = router();
    let sets = every_purchase_option(&router, "OFFERSET").await;

    for row in &sets {
        let set_id = text(row, "purchaseOptionId");
        let detail = ok(&router, "getOfferSet", &json!({ "offerSetId": &set_id })).await;
        let mut bundled: Vec<String> = Vec::new();
        for entity in array(&detail, "associatedEntities") {
            if let Some(offer) = entity.get("offer") {
                let offer_id = text(offer, "offerId");
                if !bundled.contains(&offer_id) {
                    bundled.push(offer_id);
                }
            }
        }
        let mut every_one_amends = !bundled.is_empty();
        for offer_id in &bundled {
            let offer = ok(&router, "getOffer", &json!({ "offerId": offer_id })).await;
            every_one_amends &= offer.get("amendmentAgreementId").is_some();
        }
        assert_eq!(
            badge_types(&detail).contains(AMENDMENT),
            every_one_amends,
            "case {set_id}: the AMENDMENT badge of a set must claim the attribute of every \
             offer it bundles ({bundled:?})"
        );
    }
}

/// RULE 2: the compliance documents an offer reports are the ones its seller of record
/// published — the same set for two offers of one seller, no map at all for a seller that
/// filed none — and each is a `LINK` to a page this emulator serves on the address the
/// answering request arrived on.
///
/// Rows: every offer the catalog holds, read on each of two endpoint bases; they differ along
/// what the rule generalises over — the seller of record, how many documents it filed, and the
/// base the answering request arrived on.
#[tokio::test]
async fn an_offers_compliance_documents_are_the_ones_its_seller_published() {
    let modelled: BTreeSet<&str> = SELLER_COMPLIANCE_DOCUMENT_TYPE_VALUES
        .iter()
        .copied()
        .collect();

    for base in SERVED_BASES {
        let router = router_served_at(base);
        // What each seller's offers report, so two offers of one seller can be compared.
        let mut by_seller: BTreeMap<String, (String, Published)> = BTreeMap::new();
        let mut filed = 0_usize;
        let mut silent = 0_usize;
        let mut list_lengths: BTreeSet<usize> = BTreeSet::new();

        for (offer_id, offer) in every_offer(&router).await {
            let case = format!("{base} {offer_id}");
            let seller = seller_profile(&offer);
            let reported = compliance_documents(&offer);

            if let Some(documents) = &reported {
                assert!(
                    !documents.is_empty() && documents.len() <= 10,
                    "case {case}: SellerComplianceDocumentMap holds 1..10 countries, got {}",
                    documents.len()
                );
                for (country_code, published) in documents {
                    assert!(
                        country_code.len() == 2
                            && country_code.chars().all(|c| c.is_ascii_uppercase()),
                        "case {case}: the map is keyed by a CountryCode, got {country_code:?}"
                    );
                    assert!(
                        (1..=10).contains(&published.len()),
                        "case {case} {country_code}: a country's list holds 1..10 documents, \
                         got {}",
                        published.len()
                    );
                    list_lengths.insert(published.len());
                    for document in published {
                        let document_type = text(document, "documentType");
                        assert!(
                            modelled.contains(document_type.as_str()),
                            "case {case}: {document_type:?} must be a modelled \
                             SellerComplianceDocumentType, which are {modelled:?}"
                        );
                        assert_eq!(
                            text(document, "contentType"),
                            "LINK",
                            "case {case} {document_type}: a document published as a page is a \
                             LINK, got {document}"
                        );
                        assert!(
                            !text(document, "displayName").trim().is_empty(),
                            "case {case} {document_type}: the document names itself, got \
                             {document}"
                        );
                        // The address is announced on the base this request arrived on, and
                        // the page is served there.
                        let value = text(document, "value");
                        assert!(
                            value.starts_with(&format!("{base}/")) && value.len() <= 8192,
                            "case {case} {document_type}: expected the document published on \
                             {base:?}, got {value:?}"
                        );
                        let fetched = fetch(&router, "GET", &value).await;
                        assert_eq!(
                            fetched.status, 200,
                            "case {case} {document_type}: the address {value:?} this service \
                             published must be served here, got {}",
                            fetched.status
                        );
                        assert!(
                            fetched.as_text().contains(&seller),
                            "case {case} {document_type}: the page must restate the seller \
                             that filed the document, got {:?}",
                            fetched.as_text()
                        );
                        // An address a caller assembles out of the plane's layout and the
                        // page's own id is served nothing.
                        let segments: Vec<&str> = value.split('/').collect();
                        let assembled = segments
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| *index + 2 != segments.len())
                            .map(|(_, segment)| *segment)
                            .collect::<Vec<&str>>()
                            .join("/");
                        let forged = fetch(&router, "GET", &assembled).await;
                        assert_ne!(
                            forged.status, 200,
                            "case {case} {document_type}: {assembled:?} is an address this \
                             service never handed out, so nothing may be served for it"
                        );
                    }
                }
                filed += 1;
            } else {
                silent += 1;
            }

            match by_seller.get(&seller) {
                Some((held, expected)) => assert_eq!(
                    &reported, expected,
                    "case {case}: the documents of a seller are the seller's, so this offer \
                     must report what {held} reports"
                ),
                None => {
                    by_seller.insert(seller, (offer_id.clone(), reported));
                }
            }
        }

        assert!(
            filed > 1 && silent > 0,
            "case {base}: the rule must be asserted on offers whose seller filed documents and \
             on offers whose seller filed none, got {filed} filed and {silent} silent"
        );
        assert!(
            list_lengths.len() > 1,
            "case {base}: the catalog must hold country lists of differing length, got \
             {list_lengths:?}"
        );
    }
}

/// RULE 3: every `FulfillmentOptionType` the model declares has a name the catalog displays it
/// by, and nothing outside the enum is named — so a route added to the model is named rather
/// than reported by its own enum value.
#[test]
fn the_display_name_table_covers_every_modelled_fulfillment_route() {
    let named: BTreeSet<&str> = FULFILLMENT_OPTION_TYPE_DISPLAY_NAMES
        .iter()
        .map(|(option_type, _)| *option_type)
        .collect();
    let modelled: BTreeSet<&str> = FULFILLMENT_OPTION_TYPE_VALUES.iter().copied().collect();
    assert_eq!(
        named, modelled,
        "case FulfillmentOptionType: every modelled route must have a display name, got \
         {named:?} against {modelled:?}"
    );
    for (option_type, name) in FULFILLMENT_OPTION_TYPE_DISPLAY_NAMES {
        assert!(
            !name.trim().is_empty(),
            "case {option_type}: the display name is non-blank text, got {name:?}"
        );
    }
}

/// RULE 3, end to end: for every modelled route the catalog holds a product delivered that
/// way, and the option it serves and the summary of it both display that route by the one name
/// the catalog gives it.
///
/// Rows: every value of the model's `FulfillmentOptionType` enum.
#[tokio::test]
async fn every_modelled_route_is_displayed_by_one_name_in_every_view() {
    let router = router();

    for option_type in FULFILLMENT_OPTION_TYPE_VALUES {
        let expected = fulfillment_option_display_name(option_type);
        let page = ok(
            &router,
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
            "case {option_type}: the catalog must hold a listing fulfilled that way, got {page}"
        );

        // The summary a search result carries for that route.
        let summarised = array(&summaries[0], "fulfillmentOptionSummaries")
            .into_iter()
            .find(|summary| text(summary, "fulfillmentOptionType") == *option_type)
            .unwrap_or_else(|| {
                panic!("case {option_type}: the selected listing must summarise that route")
            });
        assert_eq!(
            text(&summarised, "displayName"),
            expected,
            "case {option_type}: the summary must display the route as {expected:?}, got \
             {summarised}"
        );

        // The option a product of that listing serves, read as the union member its own type
        // declares.
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": text(&summaries[0], "listingId") }),
        )
        .await;
        let mut displayed: Vec<String> = Vec::new();
        for entity in array(&listing, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let options = ok(
                &router,
                "listFulfillmentOptions",
                &json!({ "productId": text(product, "productId"), "maxResults": 50 }),
            )
            .await;
            for option in array(&options, "fulfillmentOptions") {
                let Some(body) = option
                    .as_object()
                    .and_then(|object| object.values().next().cloned())
                else {
                    continue;
                };
                if text(&body, "fulfillmentOptionType") == *option_type {
                    displayed.push(text(&body, "fulfillmentOptionDisplayName"));
                }
            }
        }
        assert!(
            !displayed.is_empty(),
            "case {option_type}: a product of the selected listing must serve that route"
        );
        for name in &displayed {
            assert_eq!(
                name, &expected,
                "case {option_type}: an option must display its route as {expected:?}, got \
                 {name:?}"
            );
        }
    }
}
