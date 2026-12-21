// SPDX-License-Identifier: CC0-1.0

//! The rule-type variants and values DNS Firewall publishes for the
//! `FirewallRuleType` of a rule: the catalog `ListFirewallRuleTypes` reports,
//! and which the operations that write a rule admit a value out of.
//!
//! A rule-type definition belongs to the SERVICE and not to the account that
//! reads it, exactly as a published domain list does
//! ([`ManagedFirewallDomainList`]): no request creates one, nothing an account
//! does changes one, and every member a response reports for one is computed
//! from its catalog entry. So the definitions live here as a published catalog
//! rather than as stored records, and the ONE catalog is what the listing
//! reports and what a rule's value is checked against — a value the listing
//! reports is a value a rule can be created with, and a value it does not
//! report is refused ([`unpublished_rule_type_value`]).

use super::*;
use crate::ops::types::{FirewallRuleTypeDefinition, SubscriptionInfo};

/// `RuleType` of a definition whose value is one of the content categories
/// Amazon Web Services manages, from `RuleTypeName`'s doc
/// (`smithy_query(query="shape",shape="RuleTypeName")`): "Known values are
/// `FirewallAdvancedContentCategory`, `FirewallAdvancedThreatCategory`,
/// `DnsThreatProtection`, and `PartnerThreatProtection`". Each name is also the
/// `FirewallRuleType` union member that carries that variant's value.
pub const FIREWALL_RULE_TYPE_CONTENT_CATEGORY: &str = "FirewallAdvancedContentCategory";

/// `RuleType` of a definition whose value is one of the advanced threat
/// categories Amazon Web Services manages, from the same doc.
pub const FIREWALL_RULE_TYPE_THREAT_CATEGORY: &str = "FirewallAdvancedThreatCategory";

/// `RuleType` of a definition whose value is one of the built-in DNS Firewall
/// Advanced threat detectors, from the same doc.
pub const FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION: &str = "DnsThreatProtection";

/// `RuleType` of a definition whose value is a third-party threat-protection
/// product, from the same doc.
pub const FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION: &str = "PartnerThreatProtection";

/// The variants the catalog PUBLISHES definitions for, in the order the
/// operation's doc states them
/// (`smithy_query(query="doc",shape="ListFirewallRuleTypes")`): "The supported
/// `RuleType` filter values are `FirewallAdvancedContentCategory`,
/// `FirewallAdvancedThreatCategory`, `DnsThreatProtection`, and
/// `PartnerThreatProtection`."
///
/// The `AutoAllowlist` member of `FirewallRuleType` is deliberately NOT among
/// them: "This operation doesn't return the `AutoAllowlist` variant. Configure
/// an AutoAllowlist rule with `AutoAllowlistConfig`."
///
/// These are the variants the catalog HAS, not a vocabulary a `RuleType` filter
/// is checked against: the filter's shape is a plain string bounded only by
/// `@length` 0..128 (`smithy_query(query="shape",shape="RuleTypeName")`), so a
/// well-formed value naming none of them selects nothing and is reported as an
/// empty page.
pub const FIREWALL_RULE_TYPE_NAMES: &[&str] = &[
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
    FIREWALL_RULE_TYPE_THREAT_CATEGORY,
    FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
    FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
];

/// The order the catalog REPORTS its variants in, which is not the order the
/// operation's doc states the filter values in: the variant backed by an
/// external subscription leads the catalog, and the variants Amazon Web
/// Services manages follow it in the doc's order.
///
/// Held here as the one reading of the catalog's order, because an offset a
/// cursor carries indexes into the collection reported in exactly this order
/// ([`published_firewall_rule_types`]).
pub const FIREWALL_RULE_TYPE_CATALOG_ORDER: &[&str] = &[
    FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
    FIREWALL_RULE_TYPE_THREAT_CATEGORY,
    FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
];

/// The content categories DNS Firewall publishes for the
/// `FirewallAdvancedContentCategory` variant: "the identifier of an Amazon Web
/// Services-managed content category (for example, `VIOLENCE_AND_HATE_SPEECH`)"
/// (`smithy_query(query="shape",shape="FirewallAdvancedContentCategoryValue")`,
/// which names the one the model itself carries).
///
/// The categories are the SERVICE's and the same for every account, and the
/// only place the service publishes them is this listing — "to retrieve the
/// list of available content categories, call `ListFirewallRuleTypes` with
/// `RuleType` set to `FirewallAdvancedContentCategory`"
/// (`FirewallAdvancedContentCategoryConfig$Category`'s doc) — so they are held
/// here as the published catalog of that variant, in the order the listing
/// reports them: by identifier, so a page cut out of them is stable across
/// calls and across processes.
pub const PUBLISHED_CONTENT_CATEGORIES: &[&str] = &[
    "ADULT_CONTENT",
    "ALCOHOL_AND_TOBACCO",
    "CRIMINAL_ACTIVITY",
    "DATING",
    "GAMBLING",
    "GAMING",
    "HACKING",
    "ILLEGAL_DRUGS",
    "NUDITY",
    "PEER_TO_PEER_FILE_SHARING",
    "SELF_HARM",
    "SOCIAL_NETWORKING",
    "STREAMING_MEDIA",
    "TERRORISM_AND_EXTREMISM",
    "VIOLENCE_AND_HATE_SPEECH",
    "WEAPONS",
];

/// The advanced threat categories DNS Firewall publishes for the
/// `FirewallAdvancedThreatCategory` variant: "the identifier of an Amazon Web
/// Services-managed advanced threat category (for example, `PHISHING`)"
/// (`smithy_query(query="shape",shape="FirewallAdvancedThreatCategoryValue")`),
/// beside the two kinds of threat the domain lists this service publishes to
/// every account are about ([`MANAGED_FIREWALL_DOMAIN_LISTS`] carries one list
/// for each). Held in the order the listing reports them, as for
/// [`PUBLISHED_CONTENT_CATEGORIES`].
pub const PUBLISHED_THREAT_CATEGORIES: &[&str] =
    &["BOTNET_COMMAND_AND_CONTROL", "MALWARE", "PHISHING"];

/// The Amazon Web Services Marketplace seller that publishes the partner
/// threat-protection products DNS Firewall offers: "the name of the Amazon Web
/// Services Marketplace seller (vendor) that publishes the partner
/// threat-protection product"
/// (`smithy_query(query="shape",shape="SubscriptionInfo")`), reported in the
/// `VendorName` of every `PartnerThreatProtection` definition's
/// `SubscriptionInfo`.
pub const PARTNER_THREAT_PROTECTION_VENDOR_NAME: &str = "Palo Alto Networks";

/// The Marketplace product that backs the whole partner family: "the Amazon Web
/// Services Marketplace product identifier of the partner threat-protection
/// product. Use this value to verify or manage the calling account's
/// subscription" (same shape) — ONE product, so one subscription entitles an
/// account to every feed the seller publishes.
pub const PARTNER_THREAT_PROTECTION_PRODUCT_ID: &str = "prod-mc6bdgaeu2tfm";

/// The sentence every partner definition's `Description` opens with, before the seller it
/// names: the products are the seller's and not Amazon Web Services', so what the
/// definition says about the feed is that the seller powers it.
const PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX: &str = "Threat protection powered by";

/// The partner threat-protection products DNS Firewall publishes for the
/// `PartnerThreatProtection` variant, each as the identifier a rule names it by
/// — "the identifier of a partner threat-protection product, returned in the
/// `Value` field of a `FirewallRuleTypeDefinition`"
/// (`smithy_query(query="shape",shape="PartnerValue")`) — paired with the
/// product's own name, which the definition's `DisplayName` renders after the
/// seller ([`partner_rule_type_definition`]).
///
/// The feeds are the SELLER's catalog, not something the model enumerates or
/// this emulator can compute, so they are held here as the published catalog of
/// that variant, in the order the listing reports them.
pub const PUBLISHED_PARTNER_PRODUCTS: &[(&str, &str)] = &[
    (
        "PANW_DYNAMIC_DNS_HOSTED_DOMAINS",
        "Dynamic DNS Hosted Domains",
    ),
    ("PANW_PARKED_DOMAINS", "Parked Domains"),
    (
        "PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS",
        "Proxy Avoidance and Anonymizers",
    ),
    ("PANW_AD_TRACKING_DOMAINS", "Ad Tracking Domains"),
];

/// The values the catalog publishes for one variant, in the order
/// `ListFirewallRuleTypes` reports them, and nothing for a variant it publishes
/// nothing for.
///
/// This is the ONE reading of what exists: the listing pages it
/// ([`published_firewall_rule_types`]) and a rule's value is checked against it
/// ([`firewall_rule_settings_fault`]), so the two cannot disagree about which
/// values a variant has.
pub fn published_rule_type_values(rule_type: &str) -> Vec<&'static str> {
    if rule_type == FIREWALL_RULE_TYPE_CONTENT_CATEGORY {
        return PUBLISHED_CONTENT_CATEGORIES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_THREAT_CATEGORY {
        return PUBLISHED_THREAT_CATEGORIES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION {
        // The built-in detectors are the model's own enum — "known values are
        // `DGA`, `DNS_TUNNELING`, and `DICTIONARY_DGA`"
        // (`DnsThreatProtectionRuleTypeValue`'s doc) — so the variant publishes
        // exactly the values a rule's top-level `DnsThreatProtection` admits.
        return crate::ops::types::DNS_THREAT_PROTECTION_VALUES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
        // The variant publishes the seller's feeds whether or not THIS account
        // holds the subscription: the definition is what tells a caller which
        // Marketplace product to subscribe to ("use this value to verify or
        // manage the calling account's subscription"), and whether the
        // subscription is held is what a rule naming the feed reports while it
        // provisions ([`partner_subscription_missing`]) — not something the
        // catalog withholds.
        return PUBLISHED_PARTNER_PRODUCTS
            .iter()
            .map(|(value, _)| *value)
            .collect();
    }
    Vec::new()
}

/// How a definition's `DisplayName` renders its published value: "the display
/// name of the rule type", which is the identifier as a reader sees it — the
/// words of the identifier, as a sentence.
fn rule_type_display_name(value: &str) -> String {
    let mut words = value.to_lowercase().replace('_', " ");
    if let Some(initial) = words.get_mut(..1) {
        initial.make_ascii_uppercase();
    }
    words
}

/// One published PARTNER product as the modelled definition reports it: the
/// identifier a rule names the feed by, the seller and the product as its
/// `DisplayName`, and the `SubscriptionInfo` that identifies the Marketplace
/// product backing it — "for rule types that require an external subscription
/// (today, only the `PartnerThreatProtection` variant), describes the Amazon Web
/// Services Marketplace product that backs the rule type".
fn partner_rule_type_definition(value: &str) -> FirewallRuleTypeDefinition {
    let product = PUBLISHED_PARTNER_PRODUCTS
        .iter()
        .find(|(published, _)| *published == value)
        .map_or(value, |(_, product)| *product);
    FirewallRuleTypeDefinition {
        rule_type: Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION.to_string()),
        value: Some(value.to_string()),
        display_name: Some(format!(
            "{PARTNER_THREAT_PROTECTION_VENDOR_NAME} - {product}"
        )),
        description: Some(format!(
            "{PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX} {PARTNER_THREAT_PROTECTION_VENDOR_NAME}"
        )),
        subscription_info: Some(SubscriptionInfo {
            vendor_name: Some(PARTNER_THREAT_PROTECTION_VENDOR_NAME.to_string()),
            product_id: Some(PARTNER_THREAT_PROTECTION_PRODUCT_ID.to_string()),
        }),
    }
}

/// One published variant + value combination as the modelled
/// `FirewallRuleTypeDefinition` `ListFirewallRuleTypes` reports it.
///
/// `DisplayName` and `Description` say what the variant's own doc says about
/// the value it carries, so a definition reports no more about a value than the
/// model does.
fn firewall_rule_type_definition(rule_type: &str, value: &str) -> FirewallRuleTypeDefinition {
    // The one variant whose value is a third party's product is reported with
    // the subscription that backs it; every other variant is managed by Amazon
    // Web Services, and "absence of `SubscriptionInfo` means the variant is
    // fully managed by Amazon Web Services and requires no separate
    // subscription".
    if rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
        return partner_rule_type_definition(value);
    }
    // Each sentence the built-in detectors are described by is the one
    // `CreateFirewallRule$DnsThreatProtection`'s doc states for that detector
    // (`smithy_query(query="doc",shape="CreateFirewallRuleRequest",member="DnsThreatProtection")`).
    let detector = match value {
        "DGA" => Some((
            "Domain generation algorithms detection",
            "DGAs are used by attackers to generate a large number of domains to launch malware \
             attacks.",
        )),
        "DNS_TUNNELING" => Some((
            "DNS tunneling detection",
            "DNS tunneling is used by attackers to exfiltrate data from the client by using the \
             DNS tunnel without making a network connection to the client.",
        )),
        "DICTIONARY_DGA" => Some((
            "Dictionary-based domain generation algorithms detection",
            "Dictionary DGAs use wordlists to generate domains that appear more legitimate, \
             making them harder to detect than traditional DGAs.",
        )),
        _ => None,
    };
    let display_name = rule_type_display_name(value);
    let (display_name, description) = match (rule_type, detector) {
        (FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION, Some((display_name, description))) => {
            (display_name.to_string(), description.to_string())
        }
        (FIREWALL_RULE_TYPE_THREAT_CATEGORY, _) => {
            let description = format!(
                "Matches DNS queries for domains in the Amazon Web Services-managed {} advanced \
                 threat category.",
                display_name.to_lowercase()
            );
            (display_name, description)
        }
        _ => {
            let description = format!(
                "Matches DNS queries for domains in the Amazon Web Services-managed {} content \
                 category.",
                display_name.to_lowercase()
            );
            (display_name, description)
        }
    };
    FirewallRuleTypeDefinition {
        rule_type: Some(rule_type.to_string()),
        value: Some(value.to_string()),
        display_name: Some(display_name),
        description: Some(description),
        // "For rule types that require an external subscription (today, only
        // the `PartnerThreatProtection` variant), describes the Amazon Web
        // Services Marketplace product that backs the rule type. Absent for
        // rule types that are managed by Amazon Web Services and do not require
        // a separate subscription." The variant that requires one is reported
        // by [`partner_rule_type_definition`] above, so every definition
        // reported here is a managed one and carries none.
        subscription_info: None,
    }
}

/// The definitions the catalog publishes for `rule_type`, or all of them when a
/// request names no variant: "An optional filter that restricts the response to
/// a single `FirewallRuleType` variant. ... If omitted, definitions across all
/// variants are returned."
///
/// Variant by variant, in the order the catalog reports the variants
/// ([`FIREWALL_RULE_TYPE_CATALOG_ORDER`]), and inside a variant in the order that
/// variant publishes its values — so the collection a cursor indexes into is the
/// same for every caller and does not move under a caller that is paging it.
pub fn published_firewall_rule_types(rule_type: Option<&str>) -> Vec<FirewallRuleTypeDefinition> {
    FIREWALL_RULE_TYPE_CATALOG_ORDER
        .iter()
        .filter(|published| rule_type.is_none_or(|wanted| **published == wanted))
        .flat_map(|published| {
            published_rule_type_values(published)
                .into_iter()
                .map(|value| firewall_rule_type_definition(published, value))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The cursor scope of one `ListFirewallRuleTypes` query.
///
/// The offset a cursor carries is an index into the collection the query
/// selects, which the `RuleType` filter narrows
/// (`smithy_query(query="operation",operation="ListFirewallRuleTypes")`), so —
/// for the same reason as [`firewall_rule_list_scope`] — resuming with a
/// different variant (or with none) is answered as a cursor this query does not
/// accept rather than with a page cut at the wrong position.
pub fn firewall_rule_type_list_scope(rule_type: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ListFirewallRuleTypes/rule-type/v1");
    if let Some(rule_type) = rule_type {
        feed_field(&mut hasher, rule_type.as_bytes());
    }
    format!(
        "ListFirewallRuleTypes/{}",
        hex::encode(&hasher.finalize()[..8])
    )
}

/// The service error code Route 53 Resolver reports a `FirewallRuleType` value
/// outside the published catalog under, carried for the same reason as
/// [`RSLVR_CODE_INVALID_NEXT_TOKEN`]: the status (400) and the exception shape
/// say only that a parameter was bad, so the code says which parameter the
/// service read.
pub const RSLVR_CODE_INVALID_RULE_TYPE_VALUE: &str = "RSLVR-02610";

/// The `ValidationException` an operation that writes a rule answers for a
/// `FirewallRuleType` value the published catalog does not carry.
///
/// ONE sentence for the whole class, whichever variant the value arrived in:
/// the service error code for the fault and the value that named no definition.
/// The value is its one variable part, so two values give two messages, and —
/// unlike the sentences [`rslvr_message`] renders — this one is not closed by a
/// period.
pub fn unpublished_rule_type_value(value: &str) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "[{RSLVR_CODE_INVALID_RULE_TYPE_VALUE}] Invalid FirewallRuleType value: {value}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog publishes exactly the three detectors the model's
    /// `DnsThreatProtection` enum carries, so the values
    /// `ListFirewallRuleTypes` reports for that variant and the values a rule's
    /// top-level `DnsThreatProtection` admits are the same set.
    #[test]
    fn the_published_detectors_are_the_modelled_enum() {
        let published = published_rule_type_values(FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION);
        assert_eq!(
            published,
            crate::ops::types::DNS_THREAT_PROTECTION_VALUES,
            "the published DnsThreatProtection values must be the modelled enum, got {published:?}"
        );
    }

    /// Every published definition names the variant it was selected under,
    /// carries the value and the two descriptive members, and carries a
    /// `SubscriptionInfo` exactly when its variant requires an external
    /// subscription; and no variant publishes one value twice.
    #[test]
    fn every_published_definition_is_reported_whole() {
        let mut seen: Vec<(String, String)> = Vec::new();
        for rule_type in FIREWALL_RULE_TYPE_NAMES {
            for definition in published_firewall_rule_types(Some(rule_type)) {
                let value = definition.value.clone().unwrap_or_default();
                let case = format!("{rule_type}+{value}");
                assert_eq!(
                    definition.rule_type.as_deref(),
                    Some(*rule_type),
                    "case {case:?}: a definition reports the variant it belongs to, got \
                     {definition:?}"
                );
                assert!(
                    !value.is_empty()
                        && definition
                            .display_name
                            .as_deref()
                            .is_some_and(|name| !name.is_empty())
                        && definition
                            .description
                            .as_deref()
                            .is_some_and(|text| !text.is_empty()),
                    "case {case:?}: Value, DisplayName and Description are all reported, got \
                     {definition:?}"
                );
                let subscription = definition.subscription_info.as_ref();
                if *rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
                    let subscription = subscription.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a variant backed by an external subscription reports \
                             SubscriptionInfo, got {definition:?}"
                        )
                    });
                    assert_eq!(
                        (
                            subscription.vendor_name.as_deref(),
                            subscription.product_id.as_deref()
                        ),
                        (
                            Some(PARTNER_THREAT_PROTECTION_VENDOR_NAME),
                            Some(PARTNER_THREAT_PROTECTION_PRODUCT_ID)
                        ),
                        "case {case:?}: SubscriptionInfo names the seller and the Marketplace \
                         product, got {subscription:?}"
                    );
                } else {
                    assert!(
                        subscription.is_none(),
                        "case {case:?}: a variant Amazon Web Services manages carries no \
                         SubscriptionInfo, got {definition:?}"
                    );
                }
                let key = (rule_type.to_string(), value);
                assert!(
                    !seen.contains(&key),
                    "case {key:?}: a variant publishes one value once, got it twice"
                );
                seen.push(key);
            }
        }
        assert_eq!(
            seen.len(),
            published_firewall_rule_types(None).len(),
            "the filters together must report the whole catalog, got {seen:?}"
        );
    }

    /// A partner definition reports the seller's own product: the identifier the
    /// catalog publishes as `Value`, "<seller> - <product>" as `DisplayName`,
    /// the seller as what powers the feed, and the Marketplace product that
    /// backs it.
    #[test]
    fn a_partner_definition_names_the_seller_and_its_product() {
        for (case, value, product) in PUBLISHED_PARTNER_PRODUCTS
            .iter()
            .map(|(value, product)| ("a published product", *value, *product))
            // A value the seller's catalog does not carry still renders as the
            // identifier it arrived as, rather than as an empty display name.
            .chain([("a product the catalog does not carry", "PANW_X", "PANW_X")])
        {
            let definition = partner_rule_type_definition(value);
            let case = format!("{case}: {value}");
            assert_eq!(
                (
                    definition.rule_type.as_deref(),
                    definition.value.as_deref(),
                    definition.display_name.as_deref(),
                    definition.description.as_deref(),
                ),
                (
                    Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
                    Some(value),
                    Some(format!("{PARTNER_THREAT_PROTECTION_VENDOR_NAME} - {product}").as_str()),
                    Some(
                        format!(
                            "{PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX} \
                             {PARTNER_THREAT_PROTECTION_VENDOR_NAME}"
                        )
                        .as_str()
                    ),
                ),
                "case {case:?}: expected the seller's product, got {definition:?}"
            );
        }
    }

    /// The catalog leads with the variant an external subscription backs and
    /// follows it with the variants Amazon Web Services manages, and the two
    /// readings of what the catalog holds — the variants it orders and the
    /// values each publishes — are the same vocabulary.
    #[test]
    fn the_catalog_leads_with_the_subscription_backed_variant() {
        let mut ordered = FIREWALL_RULE_TYPE_CATALOG_ORDER.to_vec();
        ordered.sort_unstable();
        let mut named = FIREWALL_RULE_TYPE_NAMES.to_vec();
        named.sort_unstable();
        assert_eq!(
            ordered, named,
            "the catalog must order exactly the variants the filter selects on, got \
             {FIREWALL_RULE_TYPE_CATALOG_ORDER:?}"
        );

        let reported: Vec<(String, String)> = published_firewall_rule_types(None)
            .into_iter()
            .map(|definition| {
                (
                    definition.rule_type.unwrap_or_default(),
                    definition.value.unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = FIREWALL_RULE_TYPE_CATALOG_ORDER
            .iter()
            .flat_map(|rule_type| {
                published_rule_type_values(rule_type)
                    .into_iter()
                    .map(|value| (rule_type.to_string(), value.to_string()))
            })
            .collect();
        assert_eq!(
            reported, expected,
            "the catalog must report its variants in the published order, got {reported:?}"
        );
        assert_eq!(
            reported.first().map(|(rule_type, _)| rule_type.as_str()),
            Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
            "the catalog must lead with the subscription-backed variant, got {reported:?}"
        );
    }

    /// A display name renders the published identifier as a sentence, whatever
    /// the shape of the identifier.
    #[test]
    fn a_display_name_renders_the_published_identifier() {
        for (case, value, expected) in [
            ("one word", "PHISHING", "Phishing"),
            (
                "several words",
                "VIOLENCE_AND_HATE_SPEECH",
                "Violence and hate speech",
            ),
            ("an empty identifier", "", ""),
        ] {
            let rendered = rule_type_display_name(value);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }
}
