// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListFirewallRuleTypes`: the rule-type variant + value
//! combinations DNS Firewall publishes for the `FirewallRuleType` of a rule.
//!
//! The rule under test is the one the operation documents: the catalog is the
//! SERVICE's and the same for every caller, a `RuleType` filter restricts the
//! response to one variant, the response is paged under `MaxResults` /
//! `NextToken`, and — because "to retrieve the list of available content
//! categories, call `ListFirewallRuleTypes`" — a value the catalog publishes is
//! a value a rule can be created with, while one it does not publish is
//! refused. So the listing and the operations that write a rule are asserted
//! TOGETHER: whatever this listing reports for a variant is what a create of
//! that variant admits.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53resolver_route53resolver::state::{
    unpublished_rule_type_value, FIREWALL_RULE_TYPE_CATALOG_ORDER,
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY, FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
    FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION, FIREWALL_RULE_TYPE_THREAT_CATEGORY,
    PARTNER_THREAT_PROTECTION_PRODUCT_ID, PARTNER_THREAT_PROTECTION_VENDOR_NAME,
    PUBLISHED_PARTNER_PRODUCTS,
};

use super::harness::{call, emulator, error_type, ok, string_member, without_status};

/// A value no variant of the catalog publishes, which a rule naming it is
/// refused for.
const UNLISTED_VALUE: &str = "NOT_A_PUBLISHED_RULE_TYPE_VALUE";

/// One page of `ListFirewallRuleTypes`: the definitions it reported and the
/// cursor it owes, if any.
async fn list_rule_types(router: &MultiServiceRouter, request: Value) -> (Vec<Value>, Option<String>) {
    let body = ok(router, "ListFirewallRuleTypes", request).await;
    let definitions = body
        .get("FirewallRuleTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRuleTypes, got {body}"));
    let next_token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (definitions, next_token)
}

/// The whole catalog, as one unfiltered call reports it.
async fn whole_catalog(router: &MultiServiceRouter) -> Vec<Value> {
    list_rule_types(router, json!({ "MaxResults": 100 })).await.0
}

/// The `(RuleType, Value)` pair of each reported definition, which is what one
/// definition identifies: "each returned `FirewallRuleTypeDefinition`
/// identifies one variant + value combination".
fn variant_values(definitions: &[Value]) -> Vec<(String, String)> {
    definitions
        .iter()
        .map(|definition| {
            (
                string_member(definition, "RuleType"),
                string_member(definition, "Value"),
            )
        })
        .collect()
}

/// The `FirewallRuleType` a rule carries to match `value` of `variant`: the
/// union member named for the variant, carrying the value in that member's own
/// config shape.
fn rule_type_config(variant: &str, value: &str) -> Value {
    let config = if variant == FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION {
        // "You must provide this value when you create or update a DNS Firewall
        // Advanced rule": a detector rule reads at a confidence threshold,
        // which is part of that variant's config and not of the value under
        // test.
        json!({ "Value": value, "ConfidenceThreshold": "HIGH" })
    } else {
        json!({ "Category": value })
    };
    let mut rule_type = serde_json::Map::new();
    rule_type.insert(variant.to_string(), config);
    Value::Object(rule_type)
}

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .unwrap_or_else(|| panic!("the create answers with the FirewallRuleGroup, got {created}")),
        "Id",
    )
}

/// The rules the named group holds, as `ListFirewallRules` reports them.
async fn listed_rules(router: &MultiServiceRouter, group_id: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group_id, "MaxResults": 100 }),
    )
    .await;
    body.get("FirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRules, got {body}"))
}

/// Every definition the catalog publishes is reported with the variant it
/// belongs to, the value a rule names it by, and the two descriptive members —
/// and with a `SubscriptionInfo` exactly when its variant requires an external
/// subscription: "when a returned definition's variant requires an external
/// subscription (currently only `PartnerThreatProtection`), the response also
/// includes a `SubscriptionInfo` identifying the Amazon Web Services
/// Marketplace product that backs it; absence of `SubscriptionInfo` means the
/// variant is fully managed by Amazon Web Services and requires no separate
/// subscription".
#[tokio::test]
async fn every_published_rule_type_is_reported_with_its_variant_and_value() {
    let router = emulator();
    let definitions = whole_catalog(&router).await;

    assert!(
        !definitions.is_empty(),
        "the catalog must publish at least the variants the model documents, got none"
    );
    for definition in &definitions {
        let case = format!(
            "{}+{}",
            string_member(definition, "RuleType"),
            string_member(definition, "Value")
        );
        let rule_type = string_member(definition, "RuleType");
        assert!(
            FIREWALL_RULE_TYPE_CATALOG_ORDER.contains(&rule_type.as_str()),
            "case {case:?}: RuleType must be one of {FIREWALL_RULE_TYPE_CATALOG_ORDER:?}, got \
             {definition}"
        );
        for member in ["Value", "DisplayName", "Description"] {
            let reported = string_member(definition, member);
            assert!(
                !reported.is_empty(),
                "case {case:?}: {member} must be reported, got {definition}"
            );
        }
        if rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
            let subscription = definition.get("SubscriptionInfo").unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a variant an external subscription backs must report \
                     SubscriptionInfo, got {definition}"
                )
            });
            assert_eq!(
                (
                    string_member(subscription, "VendorName"),
                    string_member(subscription, "ProductId")
                ),
                (
                    PARTNER_THREAT_PROTECTION_VENDOR_NAME.to_string(),
                    PARTNER_THREAT_PROTECTION_PRODUCT_ID.to_string()
                ),
                "case {case:?}: SubscriptionInfo must name the Marketplace seller and product, \
                 got {definition}"
            );
            assert!(
                string_member(definition, "DisplayName")
                    .starts_with(PARTNER_THREAT_PROTECTION_VENDOR_NAME),
                "case {case:?}: a partner definition names its seller, got {definition}"
            );
        } else {
            assert_eq!(
                definition.get("SubscriptionInfo"),
                None,
                "case {case:?}: a variant Amazon Web Services manages carries no \
                 SubscriptionInfo, got {definition}"
            );
        }
    }

    // The variant + value combinations the model itself names, each from the
    // doc of the shape that carries that variant's value
    // (`smithy_query(query="shape",shape="FirewallAdvancedContentCategoryValue,FirewallAdvancedThreatCategoryValue,DnsThreatProtectionRuleTypeValue")`).
    let reported = variant_values(&definitions);
    for (case, rule_type, value) in [
        (
            "the managed content category the model names",
            FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
            "VIOLENCE_AND_HATE_SPEECH",
        ),
        (
            "the managed advanced threat category the model names",
            FIREWALL_RULE_TYPE_THREAT_CATEGORY,
            "PHISHING",
        ),
        (
            "the domain-generation detector",
            FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
            "DGA",
        ),
        (
            "the tunnelling detector",
            FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
            "DNS_TUNNELING",
        ),
        (
            "the dictionary-based domain-generation detector",
            FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
            "DICTIONARY_DGA",
        ),
        // The variant whose value is "a partner-managed feed": the catalog is
        // the only place the service publishes which feeds exist, and the
        // family it publishes is asserted whole below.
        (
            "a partner-managed feed",
            FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
            PUBLISHED_PARTNER_PRODUCTS[0].0,
        ),
    ] {
        assert!(
            reported.contains(&(rule_type.to_string(), value.to_string())),
            "case {case:?}: the catalog must publish {rule_type}+{value}, got {reported:?}"
        );
    }

    // One definition is reported once: a caller reading the catalog twice over
    // learns nothing new, and reading it changes nothing a later caller sees.
    let mut seen = reported.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        reported.len(),
        "each variant + value combination is reported once, got {reported:?}"
    );
    assert_eq!(
        variant_values(&whole_catalog(&router).await),
        reported,
        "a second read of the catalog must report the same definitions, got {reported:?}"
    );
}

/// "An optional filter that restricts the response to a single
/// `FirewallRuleType` variant": each published value selects that variant's
/// definitions and nothing else, and the four together are the whole catalog.
#[tokio::test]
async fn a_rule_type_filter_selects_one_variant() {
    let router = emulator();
    let whole = variant_values(&whole_catalog(&router).await);

    let mut selected_in_all: Vec<(String, String)> = Vec::new();
    for rule_type in FIREWALL_RULE_TYPE_CATALOG_ORDER {
        let (definitions, _) =
            list_rule_types(&router, json!({ "RuleType": rule_type, "MaxResults": 100 })).await;
        let selected = variant_values(&definitions);
        assert!(
            selected
                .iter()
                .all(|(reported, _)| reported.as_str() == *rule_type),
            "case {rule_type:?}: every definition reported under a filter carries that RuleType, \
             got {selected:?}"
        );
        assert_eq!(
            selected,
            whole
                .iter()
                .filter(|(reported, _)| reported.as_str() == *rule_type)
                .cloned()
                .collect::<Vec<_>>(),
            "case {rule_type:?}: the filter must select exactly that variant's definitions of the \
             whole catalog, got {selected:?}"
        );
        selected_in_all.extend(selected);
    }
    assert_eq!(
        selected_in_all, whole,
        "the supported filters together must report the whole catalog, got {selected_in_all:?}"
    );

    // The partner family is published whether or not this account holds the
    // Marketplace subscription: "to enumerate the partners available in your
    // account, call `ListFirewallRuleTypes` with `RuleType` set to
    // `PartnerThreatProtection` — each returned `FirewallRuleTypeDefinition`
    // includes a `SubscriptionInfo` identifying the Amazon Web Services
    // Marketplace product that backs it", which is what tells a caller which
    // product to subscribe to. It leads the catalog.
    let (partner, _) = list_rule_types(
        &router,
        json!({ "RuleType": FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        variant_values(&partner),
        PUBLISHED_PARTNER_PRODUCTS
            .iter()
            .map(|(value, _)| (
                FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION.to_string(),
                value.to_string()
            ))
            .collect::<Vec<_>>(),
        "case {FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION:?}: the published partner feeds must \
         be reported, got {partner:?}"
    );
    assert_eq!(
        whole
            .iter()
            .take(partner.len())
            .cloned()
            .collect::<Vec<_>>(),
        variant_values(&partner),
        "the catalog must lead with the partner family, got {whole:?}"
    );
}

/// The `RuleType` filter is a plain string bounded only by its shape's `@length`
/// 0..128 and NOT an enum
/// (`smithy_query(query="shape",shape="RuleTypeName")`), so the only thing the
/// service refuses it for is a value past that bound: a well-formed value naming
/// no variant the catalog publishes selects nothing and is reported as an empty
/// page, which is how a caller probes whether a rule-type family is offered.
///
/// The rows span what the rule generalises over — a variant the listing never
/// returns, a published name in another case, a name no model declares, the
/// empty filter the shape's `@length` minimum of 0 admits, and a value exactly
/// at the 128-character maximum — and then the one character past that maximum,
/// which is refused with the standard constraint clause.
#[tokio::test]
async fn a_well_formed_filter_naming_no_variant_reports_an_empty_page() {
    let router = emulator();

    // The published maximum of `RuleTypeName` and the bounds around it: a value
    // AT the maximum is served, one past it is refused.
    const RULE_TYPE_NAME_MAX: usize = 128;
    let padded = |length: usize| {
        format!(
            "{FIREWALL_RULE_TYPE_CONTENT_CATEGORY}{}",
            "z".repeat(length.saturating_sub(FIREWALL_RULE_TYPE_CONTENT_CATEGORY.len()))
        )
    };
    let at_the_bound = padded(RULE_TYPE_NAME_MAX);
    let past_the_bound = padded(RULE_TYPE_NAME_MAX + 1);
    assert_eq!(
        (at_the_bound.chars().count(), past_the_bound.chars().count()),
        (RULE_TYPE_NAME_MAX, RULE_TYPE_NAME_MAX + 1),
        "the two rows must sit at and one character past the declared maximum, got {} and {}",
        at_the_bound.chars().count(),
        past_the_bound.chars().count()
    );

    for (case, rule_type, request) in [
        (
            "the variant the listing does not return",
            "AutoAllowlist".to_string(),
            json!({ "RuleType": "AutoAllowlist", "MaxResults": 100 }),
        ),
        (
            "a published variant name in another case",
            "firewalladvancedcontentcategory".to_string(),
            json!({ "RuleType": "firewalladvancedcontentcategory" }),
        ),
        (
            "a variant name no model declares",
            "ContentCategory".to_string(),
            json!({ "RuleType": "ContentCategory" }),
        ),
        (
            "the empty filter the length minimum admits",
            String::new(),
            json!({ "RuleType": "" }),
        ),
        (
            "a value exactly at the length maximum",
            at_the_bound.clone(),
            json!({ "RuleType": at_the_bound, "MaxResults": 100 }),
        ),
    ] {
        let (definitions, next_token) = list_rule_types(&router, request).await;
        assert!(
            definitions.is_empty() && next_token.is_none(),
            "case {case:?}: a filter of {} characters naming no published variant must report an \
             empty page, got {definitions:?} and {next_token:?}",
            rule_type.chars().count()
        );
    }

    // Past the bound the framework's constraint walk refuses the request with
    // the one clause for that violation, which quotes the value the request
    // carried and the maximum the model declares.
    let (status, parsed) = call(
        &router,
        "ListFirewallRuleTypes",
        json!({ "RuleType": past_the_bound }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"one character past the length maximum\": the value must be refused, got {status}: \
         {parsed}"
    );
    assert!(
        error_type(&parsed).contains("ValidationException"),
        "case \"one character past the length maximum\": expected ValidationException, got {parsed}"
    );
    let stated = string_member(&parsed, "Message") + &string_member(&parsed, "message");
    assert_eq!(
        stated,
        format!(
            "1 validation error detected: Value '{past_the_bound}' at 'ruleType' failed to satisfy \
             constraint: Member must have length less than or equal to {RULE_TYPE_NAME_MAX}"
        ),
        "case \"one character past the length maximum\": the clause must quote the submitted value \
         and the declared maximum, got {stated:?}"
    );

    // The page size is bounded by its own range of 1..100
    // (`smithy_query(query="operation",operation="ListFirewallRuleTypes")`), so
    // a page size past that maximum is refused whatever the filter is.
    for (case, request) in [
        (
            "a page size past its maximum",
            json!({ "RuleType": "AutoAllowlist", "MaxResults": 101 }),
        ),
        (
            "a page size below its minimum",
            json!({ "RuleType": FIREWALL_RULE_TYPE_CONTENT_CATEGORY, "MaxResults": 0 }),
        ),
    ] {
        let (status, parsed) = call(&router, "ListFirewallRuleTypes", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a page size outside its range must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {parsed}"
        );
    }
}

/// A value the catalog publishes for a variant builds a rule that matches it,
/// and a value it does not publish is refused: "to retrieve the list of
/// available content categories, call `ListFirewallRuleTypes` with `RuleType`
/// set to `FirewallAdvancedContentCategory`", and the same for the other
/// variants whose value a rule names.
#[tokio::test]
async fn a_listed_value_builds_a_rule_and_an_unlisted_one_is_refused() {
    let router = emulator();
    let group = rule_group(&router, "rule-type-catalog-group").await;

    let mut priority = 100;
    for variant in [
        FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
        FIREWALL_RULE_TYPE_THREAT_CATEGORY,
        FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
    ] {
        let (definitions, _) =
            list_rule_types(&router, json!({ "RuleType": variant, "MaxResults": 100 })).await;
        assert!(
            !definitions.is_empty(),
            "case {variant:?}: the variant must publish a value a rule can match, got none"
        );

        // EVERY value the listing reports for the variant builds a rule, not
        // only the first: what the catalog publishes is what a create admits.
        for definition in &definitions {
            let value = string_member(definition, "Value");
            let case = format!("{variant}+{value}");
            let name = format!("rule-{}", value.to_lowercase().replace('_', "-"));
            let rule_type = rule_type_config(variant, &value);
            let created = ok(
                &router,
                "CreateFirewallRule",
                json!({
                    "CreatorRequestId": format!("create-{name}"),
                    "FirewallRuleGroupId": group,
                    "Name": name,
                    "Priority": priority,
                    "Action": "ALERT",
                    "FirewallRuleType": rule_type,
                }),
            )
            .await;
            priority += 1;
            let rule = created
                .get("FirewallRule")
                .unwrap_or_else(|| panic!("case {case:?}: the create answers with the rule, got {created}"));
            assert_eq!(
                rule.get("FirewallRuleType"),
                Some(&rule_type),
                "case {case:?}: the rule must match the published value it was created for, \
                 got {rule}"
            );

            // Round trip: the rule the create reported is the rule the store
            // holds, read back through the listing of the group's rules.
            let stored = listed_rules(&router, &group)
                .await
                .into_iter()
                .find(|stored| string_member(stored, "Name") == name)
                .unwrap_or_else(|| panic!("case {case:?}: the group must hold the created rule"));
            assert_eq!(
                without_status(&stored),
                without_status(rule),
                "case {case:?}: the stored rule must be the one the create reported, got {stored}"
            );
        }

        // A value outside the variant's published ones names no definition, so
        // the rule is refused and the group is left as it was.
        let before = listed_rules(&router, &group).await.len();
        let (status, parsed) = call(
            &router,
            "CreateFirewallRule",
            json!({
                "CreatorRequestId": format!("create-unlisted-{variant}"),
                "FirewallRuleGroupId": group,
                "Name": format!("unlisted-{}", variant.to_lowercase()),
                "Priority": priority,
                "Action": "ALERT",
                "FirewallRuleType": rule_type_config(variant, UNLISTED_VALUE),
            }),
        )
        .await;
        priority += 1;
        assert_eq!(
            status, 400,
            "case {variant:?}: a value the catalog does not publish must be refused, got \
             {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {variant:?}: expected ValidationException, got {parsed}"
        );
        // Whichever variant the value arrived in, the refusal states the value
        // that named no definition, under the service error code for that
        // fault.
        assert_eq!(
            string_member(&parsed, "Message"),
            unpublished_rule_type_value(UNLISTED_VALUE)
                .message
                .unwrap_or_default(),
            "case {variant:?}: the refusal must state the value that named no definition, \
             got {parsed}"
        );
        assert_eq!(
            listed_rules(&router, &group).await.len(),
            before,
            "case {variant:?}: a refused create must add no rule to the group"
        );
    }
}

/// The catalog is paged like every other `@paginated` listing of this service:
/// `MaxResults` cuts the page, the `NextToken` it answers resumes where that
/// page stopped, and a cursor minted for another query is refused.
#[tokio::test]
async fn the_catalog_is_paged_under_max_results() {
    let router = emulator();
    let whole = variant_values(&whole_catalog(&router).await);

    for page_size in [1, 2, 100] {
        let case = format!("MaxResults {page_size}");
        let mut collected: Vec<(String, String)> = Vec::new();
        let mut next_token: Option<String> = None;
        // One page per definition is the most this can take; the bound is the
        // catalog's own size plus one so a cursor that never cleared is a
        // failure rather than a loop.
        for _ in 0..=whole.len() {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let (definitions, token) = list_rule_types(&router, request).await;
            assert!(
                definitions.len() <= page_size,
                "case {case:?}: a page must hold at most MaxResults definitions, got {}",
                definitions.len()
            );
            collected.extend(variant_values(&definitions));
            next_token = token;
            if next_token.is_none() {
                break;
            }
        }
        assert!(
            next_token.is_none(),
            "case {case:?}: paging must end, it still owes {next_token:?}"
        );
        assert_eq!(
            collected, whole,
            "case {case:?}: the pages together must be the whole catalog, got {collected:?}"
        );
    }

    // A cursor carries an offset into the collection the query selected, so one
    // minted for the unfiltered catalog is not an offset into one variant's
    // definitions: resuming it under a filter is refused rather than answered
    // with a page cut at the wrong position.
    let (_, token) = list_rule_types(&router, json!({ "MaxResults": 1 })).await;
    let token = token.expect("a catalog of more than one definition owes a cursor");
    for (case, request) in [
        (
            "a cursor of the unfiltered catalog resumed under a filter",
            json!({ "RuleType": FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION, "NextToken": token }),
        ),
        (
            "a cursor this service never minted",
            json!({ "NextToken": "not-a-cursor-this-service-minted" }),
        ),
    ] {
        let (status, parsed) = call(&router, "ListFirewallRuleTypes", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the cursor must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {parsed}"
        );
    }
}
