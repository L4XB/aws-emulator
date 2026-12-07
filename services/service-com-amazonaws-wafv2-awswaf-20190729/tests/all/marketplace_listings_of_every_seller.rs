// SPDX-License-Identifier: CC0-1.0

//! Every Amazon Web Services Marketplace SELLER's listings are published products,
//! end to end over the wire.
//!
//! The rule asserted here: the managed-product catalogue carries one descriptor per
//! product each publisher publishes — keyed on the `(VendorName, ManagedRuleSetName)`
//! pair that publisher states for it, `VendorName` being "the name of the managed rule
//! group vendor. You use this, along with the rule group name, to identify a rule
//! group" — and `DescribeAllManagedProducts` "provides high-level information for the
//! Amazon Web Services Managed Rules rule groups and Amazon Web Services Marketplace
//! managed rule groups" (both operations' own docs), so a product one of them
//! publishes is REPORTED, with every member that publisher publishes: a Marketplace
//! listing with the `ProductLink` that is "for Amazon Web Services Marketplace managed
//! rule groups only, the link to the rule group product page", with the identifier its
//! seller assigns it, and with the published no-topic value where its seller announces
//! no changes for it. A published product is never dropped for want of one of its
//! texts: `ProductDescription` is "a short description of the managed rule group" and
//! is carried on every descriptor — the seller's own summary where the catalogue states
//! one, and otherwise that listing's own published title, the seller's own short words
//! for it. Members and their docs are the model's
//! (`smithy_query(query="shape",shape="ManagedProductDescriptor")`).
//!
//! The tables are a CITED descriptor per row — written out here rather than read back
//! out of the catalogue under test — spanning what the rule generalises over: three
//! sellers; a listing published with its seller's own summary and two published with
//! none; a seller that announces its changes on its own topic and sellers the catalogue
//! publishes no topic of; a product offered in named versions and products offered in
//! none; both forms a published product page takes (the `http` listing-code form and
//! the `https` one); and a vendor-assigned identifier shaped as a UUID beside one
//! shaped as a Marketplace product code. The Amazon Web Services Managed Rules family
//! is the contrast row, carrying no product link at all. Two of the rows are listings
//! no issue of this catalogue cited.
//!
//! The sibling suites assert the SHAPE of the whole report
//! ([`crate::managed_products`]), what one descriptor carries
//! ([`crate::managed_product_catalog_data`]) and the per-seller view
//! ([`crate::marketplace_seller_families`]); what this one adds is that every seller
//! the catalogue publishes a listing for is reported — including the sellers whose own
//! summary of a listing the catalogue states none of — and that such a listing is a
//! subscribable product like any other seller's.
//!
//! Every call goes through the router's front door (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), the same door an SDK uses.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    AWS_MANAGED_RULE_GROUP_VENDOR, MANAGED_RULE_GROUP_CATALOGUE,
    MARKETPLACE_MANAGED_PRODUCT_CATALOGUE, MARKETPLACE_PRODUCT_PAGE_ADDRESS,
    SUBSCRIPTION_NOT_FOUND_MESSAGE,
};

use crate::managed_products::{product_of, reported};
use crate::managed_rule_groups::managed_statement;
use crate::web_acl_lifecycle::{visibility, Waf};

/// The two namespaces a request can be made in (`Scope`'s declared values), which
/// every table here crosses: a managed product is a vendor's publication, so the same
/// products are reported in either.
const SCOPES: [&str; 2] = ["REGIONAL", "CLOUDFRONT"];

/// Every descriptor `DescribeAllManagedProducts` reports in `scope`.
async fn all_products(waf: &Waf, scope: &str) -> Vec<Value> {
    reported(
        &waf.ok("DescribeAllManagedProducts", json!({ "Scope": scope }))
            .await,
    )
}

/// Every descriptor `DescribeManagedProductsByVendor` reports for `vendor` in `scope`.
async fn products_of_vendor(waf: &Waf, scope: &str, vendor: &str) -> Vec<Value> {
    reported(
        &waf.ok(
            "DescribeManagedProductsByVendor",
            json!({ "Scope": scope, "VendorName": vendor }),
        )
        .await,
    )
}

/// The whole descriptor each cited listing is published with, one row per seller.
///
/// The first row is a listing published with its seller's own summary, on that seller's
/// own notification topic and in named versions a web ACL can pin. The other two are
/// listings whose seller-authored summary the catalogue states none of: each is
/// reported with its own published title in place of one, with the published no-topic
/// value, and in no named versions — and each belongs to a seller that publishes no
/// other listing, so a catalogue that dropped either would report that seller not at
/// all.
fn cited_listings() -> Vec<Value> {
    vec![
        json!({
            "VendorName": "Cyber Security Cloud Inc.",
            "ManagedRuleSetName": "CyberSecurityCloud-APIGatewayServerless-",
            "ProductId": "8bbf295b-34b3-40c0-bee7-5ba8f602705f",
            "ProductLink": "http://aws.amazon.com/marketplace/pp/B081TKTBQ8",
            "ProductTitle": "Cyber Security Cloud Managed Rules for AWS WAF -API Gateway/Serverless-",
            "ProductDescription": "The Cyber Security Cloud OWASP ruleset is designed to \
                 mitigate and minimize vulnerabilities, including all those on OWASP API \
                 Security/Serverless Top 10 Threats.",
            "SnsTopicArn": "arn:aws:sns:us-east-1:343255486711:CyberSecurityCloud-ManagedRule",
            "IsVersioningSupported": true,
            "IsAdvancedManagedRuleSet": false,
        }),
        json!({
            "VendorName": "Imperva",
            "ManagedRuleSetName": "Imperva-IP-Reputation",
            "ProductId": "fc714dc4-09c5-4a5d-bbf5-122d55785bc0",
            "ProductLink": "https://aws.amazon.com/marketplace/pp/B07784QN39",
            "ProductTitle": "Imperva - Managed Rules for IP Reputation on AWS WAF",
            "ProductDescription": "Imperva - Managed Rules for IP Reputation on AWS WAF",
            "SnsTopicArn": "n/a",
            "IsVersioningSupported": false,
            "IsAdvancedManagedRuleSet": false,
        }),
        json!({
            "VendorName": "F5",
            "ManagedRuleSetName": "API_Managed",
            "ProductId": "1229839b-ff6a-4a50-9e78-45d5721120c4",
            "ProductLink": "https://aws.amazon.com/marketplace/pp/B07M948X2H",
            "ProductTitle": "API Security Rules",
            "ProductDescription": "API Security Rules",
            "SnsTopicArn": "n/a",
            "IsVersioningSupported": false,
            "IsAdvancedManagedRuleSet": false,
        }),
    ]
}

/// Every cited seller's listing is reported with the whole descriptor it is published
/// with, by both describes and in both namespaces — a listing whose seller-authored
/// summary the catalogue states none of included.
///
/// The rows are the cited descriptors crossed with the two scopes and the two
/// operations that report a managed product.
#[tokio::test]
async fn every_cited_sellers_listing_is_reported_with_its_whole_descriptor() {
    let cited = cited_listings();
    let waf = Waf::new();
    for scope in SCOPES {
        let all = all_products(&waf, scope).await;
        for published in &cited {
            let vendor = published["VendorName"].as_str().unwrap_or_default();
            let name = published["ManagedRuleSetName"].as_str().unwrap_or_default();
            let case = format!("{scope}/{vendor}/{name}");
            let Some(product) = product_of(&all, vendor, name) else {
                panic!(
                    "case {case:?}: every product a seller publishes is reported, got \
                     {all:?}"
                );
            };
            assert_eq!(
                product, published,
                "case {case:?}: expected the descriptor this listing is published \
                 with, got {product}"
            );
            // One catalogue, two projections of it: the per-seller report carries the
            // same descriptor for the same pair.
            let of_vendor = products_of_vendor(&waf, scope, vendor).await;
            let Some(by_vendor) = product_of(&of_vendor, vendor, name) else {
                panic!(
                    "case {case:?}: the per-vendor report must carry this seller's \
                     listing, got {of_vendor:?}"
                );
            };
            assert_eq!(
                by_vendor, published,
                "case {case:?}: the per-vendor report carries the same published \
                 descriptor, got {by_vendor}"
            );
        }
    }
}

/// Every product the catalogue publishes is reported, of either vendor family, each
/// carrying a non-empty summary — and a Marketplace listing carrying the link to its
/// product page, which a product of the Amazon Web Services Managed Rules family
/// carries none of.
///
/// The rows are the WHOLE catalogue, one per published product, crossed with both
/// scopes: they span the sellers whose own summary of a listing the catalogue states
/// and the sellers it states none of, so no entry of either kind may be missing.
#[tokio::test]
async fn every_published_product_is_reported_with_a_summary() {
    let listings = MARKETPLACE_MANAGED_PRODUCT_CATALOGUE;
    // A summary stated by the listing's seller reads differently from that listing's
    // title; one the catalogue states none of is reported with the title itself. The
    // table spans the class only if the catalogue publishes listings of both kinds.
    let stated = listings
        .iter()
        .filter(|listing| listing.product_description != listing.product_title)
        .count();
    let unstated = listings
        .iter()
        .filter(|listing| listing.product_description == listing.product_title)
        .count();
    assert!(
        stated > 0 && unstated > 0 && !MANAGED_RULE_GROUP_CATALOGUE.is_empty(),
        "the catalogue must publish listings whose seller's own summary it states and \
         listings it states none of, beside the Amazon Web Services Managed Rules \
         family, for this table to span the class, got {stated} and {unstated}"
    );

    let waf = Waf::new();
    for scope in SCOPES {
        let all = all_products(&waf, scope).await;
        let expected_count = listings.len() + MANAGED_RULE_GROUP_CATALOGUE.len();
        assert_eq!(
            all.len(),
            expected_count,
            "case {scope:?}: expected one descriptor per published product of either \
             family ({expected_count}), got {}: {all:?}",
            all.len()
        );

        for listing in listings {
            let vendor = listing.seller.vendor_name;
            let name = listing.managed_rule_set_name;
            let case = format!("{scope}/{vendor}/{name}");
            let Some(product) = product_of(&all, vendor, name) else {
                panic!("case {case:?}: this seller's listing must be reported, got {all:?}");
            };
            let summary = product["ProductDescription"].as_str().unwrap_or_default();
            assert!(
                !summary.is_empty() && summary.trim() == summary,
                "case {case:?}: every descriptor carries the summary its product is \
                 published with, got {product}"
            );
            assert_eq!(
                summary, listing.product_description,
                "case {case:?}: expected the summary this product is published with, \
                 got {summary:?}"
            );
            let link = product["ProductLink"].as_str().unwrap_or_default();
            assert!(
                link == listing.product_link && link.contains(MARKETPLACE_PRODUCT_PAGE_ADDRESS),
                "case {case:?}: a Marketplace listing is reported with the address of \
                 its own product page, got {product}"
            );
            assert_eq!(
                product["SnsTopicArn"],
                json!(listing.sns_topic_arn()),
                "case {case:?}: expected the topic this product's changes are \
                 announced on, got {product}"
            );
            if let Some(identifier) = listing.product_id {
                assert_eq!(
                    product["ProductId"],
                    json!(identifier),
                    "case {case:?}: expected the identifier its seller publishes this \
                     product under, got {product}"
                );
            }
        }

        // The contrast family: its products carry a summary too, announce their
        // changes on a real topic, and carry no product page at all, the member being
        // "for Amazon Web Services Marketplace managed rule groups only".
        for group in MANAGED_RULE_GROUP_CATALOGUE {
            let case = format!("{scope}/{}/{}", group.vendor_name, group.name);
            let Some(product) = product_of(&all, group.vendor_name, group.name) else {
                panic!("case {case:?}: the published rule set must be reported, got {all:?}");
            };
            let topic = product["SnsTopicArn"].as_str().unwrap_or_default();
            assert!(
                product["ProductLink"].is_null()
                    && product["VendorName"] == json!(AWS_MANAGED_RULE_GROUP_VENDOR)
                    && topic.starts_with("arn:aws:sns:")
                    && !product["ProductDescription"]
                        .as_str()
                        .unwrap_or_default()
                        .is_empty(),
                "case {case:?}: an Amazon Web Services Managed Rules product carries a \
                 summary and its family's topic and no product link, got {product}"
            );
        }
    }
}

/// A cited seller's group is reported as a product but is not available to RUN: a web
/// ACL rule that runs one is refused with the modelled
/// `WAFSubscriptionNotFoundException`, because nothing subscribes this account to a
/// seller, and `ListAvailableManagedRuleGroups` lists no seller's group at all.
///
/// The rows are the cited sellers — the one whose listing the catalogue states a
/// summary of and the two it states none of — so a listing catalogued without a stated
/// summary is one published product and not a describe-only entry.
#[tokio::test]
async fn a_cited_sellers_group_is_published_but_not_available_to_run() {
    let waf = Waf::new();
    let listed = waf
        .ok(
            "ListAvailableManagedRuleGroups",
            json!({ "Scope": "REGIONAL" }),
        )
        .await;
    let available = listed["ManagedRuleGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    for published in cited_listings() {
        let vendor = published["VendorName"].as_str().unwrap_or_default();
        let name = published["ManagedRuleSetName"].as_str().unwrap_or_default();
        let case = format!("{vendor}/{name}");
        assert!(
            !available
                .iter()
                .any(|group| group["VendorName"] == json!(vendor)),
            "case {case:?}: a group of a seller this account is not subscribed to is \
             not available, got {listed}"
        );

        let rules = json!([{
            "Name": "managed",
            "Priority": 0,
            "Statement": managed_statement(vendor, name),
            "OverrideAction": { "None": {} },
            "VisibilityConfig": visibility("managed"),
        }]);
        let response = waf
            .refused(
                "CreateWebACL",
                json!({
                    "Name": format!("seller-{}", name.to_lowercase()),
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility("seller"),
                    "Rules": rules,
                }),
                "WAFSubscriptionNotFoundException",
                &case,
            )
            .await;
        assert_eq!(
            response["Message"],
            json!(SUBSCRIPTION_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the sentence that exception carries, got {response}"
        );
    }
}
