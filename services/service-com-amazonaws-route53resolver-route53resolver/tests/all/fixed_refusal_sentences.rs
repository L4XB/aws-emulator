// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusals whose body is FIXED TEXT: the sentence the
//! service words the fault with, the service error code that tells it apart from
//! the other faults of the same shape, and — where the service appends one — the
//! trace clause of the request.
//!
//! The rules these cases pin, each asserted over a table of inputs rather than
//! one recorded request:
//!
//! 1. A DNS Firewall refusal about an AutoAllowlist rule or its managed domain
//!    list states the sentence the service words that fault with, echoing nothing
//!    of the request, and closes with the trace clause of the request — which is
//!    the only part of the body that is not fixed text.
//! 2. A DNS Firewall listing refuses a `NextToken` it never issued with the fixed
//!    coded sentence DNS Firewall words that fault with, which does not echo the
//!    token.
//! 3. An endpoint IP-address operation refuses an address the endpoint does not
//!    hold with the coded sentence for that fault, naming neither the endpoint
//!    nor the address.
//! 4. `CreateResolverEndpoint` refuses a request that names an Outpost without
//!    the instance type with the coded sentence for that fault.
//! 5. A value outside a member's MODELLED pattern is refused as the boundary
//!    validator refuses one: the constraint-violation clause, in a
//!    `ValidationException`.
//! 6. An operation that addresses a resource by its ARN refuses a value that is
//!    not in ARN form as an invalid parameter, before any lookup — so a malformed
//!    ARN and a well-formed ARN of an absent resource are distinguishable.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! shared [`super::harness`], so what is asserted is the HTTP behaviour.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    call, call_tracing, emulator, emulator_with_outposts, error_type, ok, rack_outpost,
    string_member, traced_message, tracing_chain, REGION,
};

/// Assert that `operation` refuses `body` with `shape`, stating `sentence` and
/// closing with the trace clause of the request, whose `Root` the caller named.
///
/// `index` chooses the tracing chain, so each case carries its own and the clause
/// cannot be satisfied by a trace belonging to another request.
async fn assert_traced_refusal(
    router: &MultiServiceRouter,
    index: u32,
    case: &str,
    operation: &str,
    body: Value,
    shape: &str,
    sentence: &str,
) {
    let (header, root) = tracing_chain(index);
    let (status, parsed) = call_tracing(router, operation, body, Some(header.as_str())).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must answer HTTP 400, got {status}: {parsed}"
    );
    assert!(
        error_type(&parsed).contains(shape),
        "case {case:?}: the refusal must name {shape}, got {parsed}"
    );
    let message = string_member(&parsed, "Message");
    let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
        panic!("case {case:?}: the refusal must close with the trace clause, got {message:?}")
    });
    assert_eq!(
        stated, sentence,
        "case {case:?}: expected the sentence {sentence:?}, got {message:?}"
    );
    assert_eq!(
        trace, root,
        "case {case:?}: the clause must carry the Root the request named, got {message:?}"
    );
}

/// Assert that `operation` refuses `body` with `shape` stating exactly
/// `sentence`, with no trace clause after it.
async fn assert_refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
    shape: &str,
    sentence: &str,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must answer HTTP 400, got {status}: {parsed}"
    );
    assert!(
        error_type(&parsed).contains(shape),
        "case {case:?}: the refusal must name {shape}, got {parsed}"
    );
    let message = string_member(&parsed, "Message") + &string_member(&parsed, "message");
    assert_eq!(
        message, sentence,
        "case {case:?}: expected the sentence {sentence:?}, got {message:?}"
    );
}

/// Create one DNS Firewall rule group and answer its id.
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
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// Create one domain list holding `domains`, and answer its id.
async fn domain_list(router: &MultiServiceRouter, name: &str, domains: &[&str]) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    let id = string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers with the FirewallDomainList"),
        "Id",
    );
    if !domains.is_empty() {
        ok(
            router,
            "UpdateFirewallDomains",
            json!({ "FirewallDomainListId": id, "Operation": "ADD", "Domains": domains }),
        )
        .await;
    }
    id
}

/// The AutoAllowlist rule of one group: the id DNS Firewall reports for the rule
/// itself, and the id of the managed domain list it maintains for it.
struct AutoAllowlistRule {
    threat_protection_id: String,
    list_id: String,
}

/// Create one AutoAllowlist rule in `group` with the look-back window `hours`.
async fn auto_allowlist_rule(
    router: &MultiServiceRouter,
    group: &str,
    name: &str,
    hours: i64,
) -> AutoAllowlistRule {
    let created = ok(
        router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": format!("rule-{name}"),
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": hours } },
        }),
    )
    .await;
    let rule = created
        .get("FirewallRule")
        .expect("the create answers with the FirewallRule");
    let config = rule
        .get("FirewallRuleType")
        .and_then(|rule_type| rule_type.get("AutoAllowlist"))
        .unwrap_or_else(|| panic!("the rule carries FirewallRuleType.AutoAllowlist, got {rule}"));
    AutoAllowlistRule {
        threat_protection_id: string_member(rule, "FirewallThreatProtectionId"),
        list_id: string_member(config, "AutoAllowlistFirewallDomainListId"),
    }
}

/// The domains one firewall domain list holds, as `ListFirewallDomains` reports
/// them.
async fn held_domains(router: &MultiServiceRouter, list_id: &str) -> Vec<String> {
    let listed = ok(
        router,
        "ListFirewallDomains",
        json!({ "FirewallDomainListId": list_id }),
    )
    .await;
    listed
        .get("Domains")
        .and_then(Value::as_array)
        .map(|domains| {
            domains
                .iter()
                .filter_map(|domain| domain.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The `Status` one firewall domain list reports.
async fn list_status(router: &MultiServiceRouter, list_id: &str) -> String {
    let fetched = ok(
        router,
        "GetFirewallDomainList",
        json!({ "FirewallDomainListId": list_id }),
    )
    .await;
    string_member(
        fetched
            .get("FirewallDomainList")
            .expect("the read answers with the FirewallDomainList"),
        "Status",
    )
}

/// The sentence `ListFirewallRuleDomains` refuses a request that does not name
/// exactly one of the two members it addresses a rule by with.
const SELECTOR_SENTENCE: &str =
    "[RSLVR-02213] Provide exactly one of FirewallThreatProtectionId or FirewallDomainListId.";

/// The sentence `UpdateFirewallDomains` refuses `REPLACE` on the managed domain
/// list of an AutoAllowlist rule with.
const REPLACE_SENTENCE: &str =
    "The REPLACE operation is not supported for AutoAllowlist domain lists.";

/// The sentence `ImportFirewallDomains` refuses an import into that list with:
/// the refusal is about the OPERATION, so the operation is what it names.
const IMPORT_SENTENCE: &str = "ImportFirewallDomains is not supported for AutoAllowlist domain \
                               lists.";

/// The sentence `CreateFirewallRule` refuses a second AutoAllowlist rule in one
/// rule group with.
const SECOND_RULE_SENTENCE: &str = "Only one auto-allowlist rule is permitted per firewall rule \
                                    group.";

/// Every AutoAllowlist guard of DNS Firewall states its own fixed sentence,
/// closed with the trace clause of the request, and the records it protects are
/// left exactly as they were.
///
/// The rows span what the rule generalises over: the operation (the domain
/// listing's selector check, the domain-list update, the domain import and the
/// rule create), how the refused request named what it asked about (both
/// selectors and neither; the managed list addressed with one domain and with
/// several; an import from one S3 object and from another; a second rule at
/// another priority, name and look-back window), and the member values that vary
/// with it — none of which may reach the body.
#[tokio::test]
async fn the_auto_allowlist_guards_state_their_fixed_sentences() {
    let router = emulator();
    let group = rule_group(&router, "guard-sentences").await;
    let rule = auto_allowlist_rule(&router, &group, "guarded", 24).await;
    ok(
        &router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": rule.list_id,
            "Operation": "ADD",
            "Domains": ["kept.example.test", "also-kept.example.test"],
        }),
    )
    .await;
    let before = held_domains(&router, &rule.list_id).await;
    assert_eq!(
        before.len(),
        2,
        "the managed list holds the domains the rule allows, got {before:?}"
    );

    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the domain listing naming both selectors",
            "ListFirewallRuleDomains",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": rule.list_id,
                "FirewallThreatProtectionId": rule.threat_protection_id,
            }),
            SELECTOR_SENTENCE,
        ),
        (
            "the domain listing naming neither selector",
            "ListFirewallRuleDomains",
            json!({ "FirewallRuleGroupId": group }),
            SELECTOR_SENTENCE,
        ),
        (
            "REPLACE on the managed list with one domain",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": rule.list_id,
                "Operation": "REPLACE",
                "Domains": ["replaced.example.test"],
            }),
            REPLACE_SENTENCE,
        ),
        (
            "REPLACE on the managed list with several domains",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": rule.list_id,
                "Operation": "REPLACE",
                "Domains": ["one.example.test", "two.example.test", "three.example.test"],
            }),
            REPLACE_SENTENCE,
        ),
        (
            "an import into the managed list from an S3 URL",
            "ImportFirewallDomains",
            json!({
                "FirewallDomainListId": rule.list_id,
                "Operation": "REPLACE",
                "DomainFileUrl": "s3://amzn-s3-demo-bucket/domains.txt",
            }),
            IMPORT_SENTENCE,
        ),
        (
            "an import into the managed list from another S3 object",
            "ImportFirewallDomains",
            json!({
                "FirewallDomainListId": rule.list_id,
                "Operation": "REPLACE",
                "DomainFileUrl": "s3://amzn-s3-demo-bucket/lists/other-domains.txt",
            }),
            IMPORT_SENTENCE,
        ),
        (
            "a second AutoAllowlist rule in the group",
            "CreateFirewallRule",
            json!({
                "CreatorRequestId": "second-auto-allowlist-rule",
                "FirewallRuleGroupId": group,
                "Name": "second",
                "Priority": 200,
                "Action": "ALLOW",
                "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 1 } },
            }),
            SECOND_RULE_SENTENCE,
        ),
        (
            "a third AutoAllowlist rule at another priority and window",
            "CreateFirewallRule",
            json!({
                "CreatorRequestId": "third-auto-allowlist-rule",
                "FirewallRuleGroupId": group,
                "Name": "third",
                "Priority": 900,
                "Action": "ALLOW",
                "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 168 } },
            }),
            SECOND_RULE_SENTENCE,
        ),
    ];

    for (index, (case, operation, body, sentence)) in rows.into_iter().enumerate() {
        let index = u32::try_from(index).expect("a small index");
        assert_traced_refusal(
            &router,
            400 + index,
            case,
            operation,
            body,
            "ValidationException",
            sentence,
        )
        .await;
    }

    // Nothing the guards refused was written: the managed list still holds the
    // domains the rule allows and has settled back in `COMPLETE`, and the group
    // still holds the one AutoAllowlist rule.
    assert_eq!(
        held_domains(&router, &rule.list_id).await,
        before,
        "a refused write must leave the managed list's domains alone"
    );
    assert_eq!(
        list_status(&router, &rule.list_id).await,
        "COMPLETE",
        "a refused write must leave the managed list settled"
    );
    let rules = ok(
        &router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    let listed = rules
        .get("FirewallRules")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        listed, 1,
        "the group must still hold only the first rule, got {rules}"
    );
}

/// The sentence a DNS Firewall listing refuses a cursor it never issued with:
/// fixed text behind DNS Firewall's own code for that fault.
const FIREWALL_TOKEN_SENTENCE: &str =
    "[RSLVR-02009] The NextToken included in the request isn’t valid. Delete it, and try again.";

/// Every DNS Firewall listing refuses a `NextToken` it never issued with the one
/// fixed coded sentence, closed with the trace clause of the request, and echoes
/// nothing of the token it was handed.
///
/// The rows span what the rule generalises over: the listing (all seven that page
/// a DNS Firewall collection, including the three scoped to a rule group or a
/// domain list and the one that pages a published catalog) and the form of the
/// token (text that is no cursor at all, hex that decodes to no cursor, and a
/// cursor this service really did mint for ANOTHER query).
#[tokio::test]
async fn a_firewall_listing_refuses_a_foreign_cursor_with_the_fixed_sentence() {
    let router = emulator();
    let group = rule_group(&router, "foreign-cursor").await;
    let other_group = rule_group(&router, "foreign-cursor-other").await;
    let list = domain_list(&router, "foreign-cursor", &["a.example.test", "b.example.test"]).await;
    let other_list = domain_list(&router, "foreign-cursor-other", &[]).await;
    let rule = auto_allowlist_rule(&router, &group, "foreign-cursor", 24).await;

    // Two cursors this service really minted, each for a different collection: a
    // cursor of one collection is not a cursor another accepts, so every row is
    // handed the one that is not its own.
    let groups_cursor = minted_cursor(
        &router,
        "ListFirewallRuleGroups",
        json!({ "MaxResults": 1 }),
    )
    .await;
    let lists_cursor = minted_cursor(
        &router,
        "ListFirewallDomainLists",
        json!({ "MaxResults": 1 }),
    )
    .await;
    assert_ne!(
        groups_cursor, lists_cursor,
        "the two collections mint their own cursors (groups {group}, {other_group}; lists {list}, \
         {other_list})"
    );

    let listings: Vec<(&str, Value)> = vec![
        ("ListFirewallDomainLists", json!({})),
        ("ListFirewallRuleGroups", json!({})),
        ("ListFirewallRuleGroupAssociations", json!({})),
        ("ListFirewallRuleTypes", json!({})),
        (
            "ListFirewallRules",
            json!({ "FirewallRuleGroupId": group.clone() }),
        ),
        (
            "ListFirewallDomains",
            json!({ "FirewallDomainListId": list.clone() }),
        ),
        (
            "ListFirewallRuleDomains",
            json!({
                "FirewallRuleGroupId": group.clone(),
                "FirewallThreatProtectionId": rule.threat_protection_id.clone(),
            }),
        ),
    ];

    let mut index = 0_u32;
    for (operation, base) in &listings {
        // The cursor another query minted: the rule-group listing is handed the
        // domain-list collection's, every other row the rule-group collection's.
        let foreign = if *operation == "ListFirewallRuleGroups" {
            lists_cursor.clone()
        } else {
            groups_cursor.clone()
        };
        let tokens: Vec<(&str, String)> = vec![
            ("text that is no cursor at all", "not-a-cursor-at-all".to_string()),
            ("hex that decodes to no cursor", "deadbeef".to_string()),
            ("a cursor minted for another query", foreign),
        ];
        for (case, token) in &tokens {
            let mut body = base.clone();
            body.as_object_mut()
                .expect("the request is an object")
                .insert("NextToken".to_string(), json!(token));
            let case = format!("{case} at {operation}");
            assert_traced_refusal(
                &router,
                500 + index,
                &case,
                operation,
                body,
                "ValidationException",
                FIREWALL_TOKEN_SENTENCE,
            )
            .await;
            index += 1;
        }
        // The refusal is about the token: the same query without one is served.
        ok(&router, operation, base.clone()).await;
    }
}

/// A cursor this service really minted for `operation`'s collection, which is
/// another listing's cursor and so not one THEY accept.
async fn minted_cursor(router: &MultiServiceRouter, operation: &str, request: Value) -> String {
    let page = ok(router, operation, request).await;
    page.get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} leaves items over at that page size, got {page}"))
        .to_string()
}

/// The sentence an endpoint IP-address operation refuses an address the endpoint
/// does not hold with.
const IP_NOT_FOUND_SENTENCE: &str = "[RSLVR-00504] The IP Address does not exist.";

/// An endpoint IP-address operation refuses an address the endpoint does not hold
/// with the one coded sentence, whatever the request named the address by, and
/// names neither the endpoint nor the address in it.
///
/// The rows span what the rule generalises over: the operation (the removal and
/// the update), how the request pointed at the address (an `IpId` no endpoint
/// ever minted, an IPv4 address the endpoint does not hold, an IPv6 address, and
/// a subnet of the account the endpoint is not placed in), and the endpoint's
/// own addresses, which the body must not reflect.
#[tokio::test]
async fn an_address_the_endpoint_does_not_hold_is_refused_with_the_coded_sentence() {
    let router = emulator();
    router.hold_subnets((0..3).map(|index| format!("subnet-ip-sentence-{index}")));
    router.hold_subnets(["subnet-ip-sentence-elsewhere"]);
    let created = ok(
        &router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": "ip-sentence",
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": (0..3)
                .map(|index| json!({ "SubnetId": format!("subnet-ip-sentence-{index}") }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    let endpoint_id = string_member(
        created
            .get("ResolverEndpoint")
            .expect("the create answers with the ResolverEndpoint"),
        "Id",
    );

    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a removal naming an IpId nothing minted",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": endpoint_id,
                "IpAddress": { "IpId": "rni-00000000000000001" },
            }),
        ),
        (
            "a removal naming an IPv4 address the endpoint does not hold",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": endpoint_id,
                "IpAddress": { "SubnetId": "subnet-ip-sentence-0", "Ip": "172.31.15.253" },
            }),
        ),
        (
            "a removal naming an IPv6 address the endpoint does not hold",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": endpoint_id,
                "IpAddress": {
                    "SubnetId": "subnet-ip-sentence-0",
                    "Ipv6": "2001:db8::dead:beef",
                },
            }),
        ),
        (
            "a removal naming an address in a subnet the endpoint is not placed in",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": endpoint_id,
                "IpAddress": {
                    "SubnetId": "subnet-ip-sentence-elsewhere",
                    "Ip": "172.31.15.254",
                },
            }),
        ),
        (
            "an update naming an IpId the endpoint does not hold",
            "UpdateResolverEndpoint",
            json!({
                "ResolverEndpointId": endpoint_id,
                "UpdateIpAddresses": [{ "IpId": "rni-00000000000000002", "Ipv6": "2001:db8::1" }],
            }),
        ),
    ];

    for (case, operation, body) in rows {
        assert_refusal(
            &router,
            case,
            operation,
            body,
            "ResourceNotFoundException",
            IP_NOT_FOUND_SENTENCE,
        )
        .await;
    }

    // The endpoint is still there with every address it was created with: a
    // refused removal writes nothing.
    let listed = ok(
        &router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await;
    let held = listed
        .get("IpAddresses")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held, 3,
        "a refused removal must leave every stored address alone, got {listed}"
    );
}

/// The sentence `CreateResolverEndpoint` refuses an Outpost named without an
/// instance type with. It carries no terminating period.
const OUTPOST_INSTANCE_TYPE_SENTENCE: &str =
    "[RSLVR-00421] PreferredInstanceType must be provided if Outpost Arn is provided";

/// `CreateResolverEndpoint` refuses a request that names an `OutpostArn` and no
/// `PreferredInstanceType` with the coded sentence for that fault, echoing
/// nothing of the Outpost it named.
///
/// The rows span what the rule generalises over: the endpoint's direction and the
/// Outpost the request named, each a distinct `op-` id inside the member's
/// documented pattern.
#[tokio::test]
async fn an_outpost_without_an_instance_type_is_refused_with_the_coded_sentence() {
    let router = emulator();

    for (index, (case, direction, outpost)) in [
        (
            "an outbound endpoint on an Outpost",
            "OUTBOUND",
            "arn:aws:outposts:us-west-2:000000000000:outpost/op-0123456789abcdef0",
        ),
        (
            "an inbound endpoint on another Outpost",
            "INBOUND",
            "arn:aws:outposts:us-west-2:000000000000:outpost/op-abcdef01234567890",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let subnets: Vec<String> = (0..2)
            .map(|at| format!("subnet-outpost-sentence-{index}-{at}"))
            .collect();
        router.hold_subnets(subnets.clone());
        assert_refusal(
            &router,
            case,
            "CreateResolverEndpoint",
            json!({
                "CreatorRequestId": format!("outpost-sentence-{index}"),
                "Direction": direction,
                "SecurityGroupIds": ["sg-00000000000000001"],
                "IpAddresses": subnets
                    .iter()
                    .map(|subnet| json!({ "SubnetId": subnet }))
                    .collect::<Vec<Value>>(),
                "OutpostArn": outpost,
            }),
            "InvalidRequestException",
            OUTPOST_INSTANCE_TYPE_SENTENCE,
        )
        .await;
    }
}

/// The sentence `CreateResolverEndpoint` refuses an Outpost that holds none of
/// this account's Resolvers with.
const OUTPOST_RESOLVER_REQUIRED_SENTENCE: &str =
    "[RSLVR-00424] In order to create a Resolver endpoint in an Outpost, you must first create an \
     Outpost Resolver.";

/// An endpoint is placed in an Outpost only once the account has created a
/// Resolver there: until then the create is refused with the coded sentence for
/// that fault, and afterwards the endpoint is created and reports the Outpost and
/// the instance type back.
///
/// The rows span what the rule generalises over: the Outpost the request names
/// (one the account racked and holds no Resolver on, and one it holds a Resolver
/// on) — so the refusal follows from the Resolver's absence and not from the
/// Outpost or the request's shape.
#[tokio::test]
async fn an_endpoint_in_an_outpost_needs_an_outpost_resolver_first() {
    let router = emulator_with_outposts();
    let bare = rack_outpost(&router, REGION, "outpost-without-resolver").await;
    let served = rack_outpost(&router, REGION, "outpost-with-resolver").await;

    let endpoint_body = |creator: &str, outpost: &str, subnets: &[String]| {
        json!({
            "CreatorRequestId": creator,
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "PreferredInstanceType": "m5.large",
            "OutpostArn": outpost,
            "IpAddresses": subnets
                .iter()
                .map(|subnet| json!({ "SubnetId": subnet }))
                .collect::<Vec<Value>>(),
        })
    };

    let bare_subnets: Vec<String> = (0..2)
        .map(|at| format!("subnet-outpost-bare-{at}"))
        .collect();
    router.hold_subnets(bare_subnets.clone());
    assert_refusal(
        &router,
        "an Outpost the account holds no Resolver on",
        "CreateResolverEndpoint",
        endpoint_body("outpost-endpoint-bare", &bare, &bare_subnets),
        "InvalidRequestException",
        OUTPOST_RESOLVER_REQUIRED_SENTENCE,
    )
    .await;

    // The Resolver on the second Outpost, created the way an account creates one.
    ok(
        &router,
        "CreateOutpostResolver",
        json!({
            "CreatorRequestId": "outpost-resolver-for-endpoint",
            "Name": "outpost-resolver-for-endpoint",
            "PreferredInstanceType": "m5.large",
            "OutpostArn": served.clone(),
        }),
    )
    .await;

    // The Outpost that holds no Resolver still takes no endpoint, so the create
    // follows the Outpost the request names and not the account as a whole.
    assert_refusal(
        &router,
        "the other Outpost, still without a Resolver",
        "CreateResolverEndpoint",
        endpoint_body("outpost-endpoint-bare-again", &bare, &bare_subnets),
        "InvalidRequestException",
        OUTPOST_RESOLVER_REQUIRED_SENTENCE,
    )
    .await;

    let served_subnets: Vec<String> = (0..2)
        .map(|at| format!("subnet-outpost-served-{at}"))
        .collect();
    router.hold_subnets(served_subnets.clone());
    let created = ok(
        &router,
        "CreateResolverEndpoint",
        endpoint_body("outpost-endpoint-served", &served, &served_subnets),
    )
    .await;
    let reported = created
        .get("ResolverEndpoint")
        .expect("the create answers with the ResolverEndpoint");
    assert_eq!(
        string_member(reported, "OutpostArn"),
        served,
        "the endpoint must report the Outpost it was placed in, got {created}"
    );
    assert_eq!(
        string_member(reported, "PreferredInstanceType"),
        "m5.large",
        "the endpoint must report the instance type it was created with, got {created}"
    );

    // Read back through the implemented reader: the Outpost placement is
    // persisted and not only echoed by the create.
    let fetched = ok(
        &router,
        "GetResolverEndpoint",
        json!({ "ResolverEndpointId": string_member(reported, "Id") }),
    )
    .await;
    assert_eq!(
        string_member(
            fetched
                .get("ResolverEndpoint")
                .expect("the read answers with the ResolverEndpoint"),
            "OutpostArn"
        ),
        served,
        "a read must report the stored Outpost, got {fetched}"
    );
}

/// The sentence a removal that does not identify one address of the endpoint is
/// refused with.
const IP_UNDER_SPECIFIED_SENTENCE: &str =
    "[RSLVR-00503] Need to specify either the IP ID or both subnet and IP address in order to \
     remove IP address.";

/// A removal identifies the address by its IP ID, or by the subnet and the
/// address together: anything else names no single address of the endpoint and is
/// refused with the coded sentence for that fault, writing nothing.
///
/// The rows span what the rule generalises over: which halves of an address the
/// request carried (nothing at all, the subnet alone, the IPv4 address alone, the
/// IPv6 address alone) — and the forms that DO identify one are served on the
/// same endpoint, so the refusals are about the form and not about the endpoint.
#[tokio::test]
async fn a_removal_that_names_no_single_address_is_refused_with_the_coded_sentence() {
    let router = emulator();
    router.hold_subnets((0..4).map(|index| format!("subnet-ip-form-{index}")));
    let created = ok(
        &router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": "ip-form",
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": (0..4)
                .map(|index| json!({ "SubnetId": format!("subnet-ip-form-{index}") }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    let endpoint_id = string_member(
        created
            .get("ResolverEndpoint")
            .expect("the create answers with the ResolverEndpoint"),
        "Id",
    );
    let held = ok(
        &router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await;
    let addresses = held
        .get("IpAddresses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let first = addresses.first().expect("the endpoint holds its addresses");

    for (case, ip_address) in [
        ("no half of an address at all", json!({})),
        (
            "the subnet alone",
            json!({ "SubnetId": string_member(first, "SubnetId") }),
        ),
        (
            "the IPv4 address alone",
            json!({ "Ip": string_member(first, "Ip") }),
        ),
        ("the IPv6 address alone", json!({ "Ipv6": "2001:db8::25" })),
    ] {
        assert_refusal(
            &router,
            case,
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": endpoint_id, "IpAddress": ip_address }),
            "InvalidRequestException",
            IP_UNDER_SPECIFIED_SENTENCE,
        )
        .await;
    }
    let after = ok(
        &router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await;
    assert_eq!(
        after, held,
        "a refused removal must leave every stored address alone"
    );

    // The two forms that DO identify one address are served on the same endpoint.
    for (case, ip_address) in [
        (
            "the IP ID",
            json!({ "IpId": string_member(first, "IpId") }),
        ),
        (
            "the subnet and the IPv4 address",
            json!({
                "SubnetId": string_member(&addresses[1], "SubnetId"),
                "Ip": string_member(&addresses[1], "Ip"),
            }),
        ),
    ] {
        let (status, parsed) = call(
            &router,
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": endpoint_id, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a removal that identifies one address must be served, got {status}: \
             {parsed}"
        );
    }
}

/// The expression a constraint clause about `Name` quotes: the model's pattern
/// for `ResolverQueryLogConfigName`
/// (`smithy_query(query="operation",operation="CreateResolverQueryLogConfig")`
/// reports `^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$`) without the anchors the model
/// wraps it in.
const NAME_PATTERN: &str = r"(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)";

/// A `Name` outside the pattern the model declares for it is refused as the
/// boundary validator refuses any value outside a declared constraint: one
/// constraint-violation clause naming the member and quoting the value, in a
/// `ValidationException`.
///
/// The rows span what the rule generalises over: WHICH half of the pattern the
/// name breaks (digits alone, which the negative lookahead excludes, and a
/// character outside the admitted class), and the length of the name — one
/// character, the length the recording carried, and the 64-character maximum the
/// member's length allows, so the clause is the same whatever the value's size.
/// A name the pattern admits on the same call is still served.
#[tokio::test]
async fn a_query_logging_name_outside_the_modelled_pattern_is_refused_as_a_constraint_violation() {
    let router = emulator();
    // One destination Resolver delivers to, in the S3 bucket form
    // `CreateResolverQueryLogConfig$DestinationArn` documents and held by the
    // account, so the `Name` is the only member a row can be refused for.
    const DESTINATION: &str = "arn:aws:s3:::amzn-s3-demo-bucket-names";
    router.hold_query_log_destinations([DESTINATION]);

    for (case, name) in [
        ("a single digit", "7".to_string()),
        ("digits alone", "271021414795336".to_string()),
        ("digits alone at the modelled maximum length", "9".repeat(64)),
        ("a character outside the admitted class", "bad*name".to_string()),
        ("a name that is only a dot", ".".to_string()),
    ] {
        let (status, parsed) = call(
            &router,
            "CreateResolverQueryLogConfig",
            json!({
                "CreatorRequestId": format!("name-{case}"),
                "Name": name,
                "DestinationArn": DESTINATION,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a name outside the pattern must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {parsed}"
        );
        let message = string_member(&parsed, "Message") + &string_member(&parsed, "message");
        let expected = format!(
            "1 validation error detected: Value '{name}' at 'name' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {NAME_PATTERN}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the constraint clause {expected:?}, got {message:?}"
        );
    }

    // A name the pattern admits is still served, so the refusals above are about
    // the name and not about the call.
    let created = ok(
        &router,
        "CreateResolverQueryLogConfig",
        json!({
            "CreatorRequestId": "name-admitted",
            "Name": "config-7",
            "DestinationArn": DESTINATION,
        }),
    )
    .await;
    assert_eq!(
        string_member(
            created
                .get("ResolverQueryLogConfig")
                .expect("the create answers with the ResolverQueryLogConfig"),
            "Name"
        ),
        "config-7",
        "a name the pattern admits must be stored, got {created}"
    );
}

/// The sentence a policy write refuses an `Arn` that is not in ARN form with.
const INVALID_ARN_SENTENCE: &str =
    "[RSLVR-01010] The specified Amazon Resource Name (ARN) is invalid.";

/// The sentence the query-logging plane refuses a configuration it holds nothing
/// for with.
const CONFIG_NOT_FOUND_SENTENCE: &str =
    "[RSLVR-01601] The specified query logging configuration doesn't exist.";

/// `PutResolverQueryLogConfigPolicy` checks the FORM of the `Arn` before
/// resolving it: a value that is not an ARN is refused as an invalid parameter,
/// while a well-formed ARN the store holds no configuration under is refused as
/// the configuration that does not exist — so the two input classes are
/// distinguishable by the error code a client branches on.
///
/// The rows span what the rule generalises over: the ways a value fails to be an
/// ARN (no `arn:` prefix at all, the bare resource id, a prefix with too few
/// fields, an empty partition, an empty resource) and the ways a well-formed ARN
/// addresses no configuration of this account (an id nothing was created under,
/// another resource type, another vendor's namespace).
#[tokio::test]
async fn a_policy_write_tells_a_malformed_arn_from_an_absent_configuration() {
    let router = emulator();
    // The destination the configuration this case really creates delivers to,
    // held by the account so that create is served.
    const DESTINATION: &str = "arn:aws:s3:::amzn-s3-demo-bucket-policy";
    router.hold_query_log_destinations([DESTINATION]);
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": "123456789012" },
            // One of the operations a share of a query logging configuration
            // delegates, as
            // `PutResolverQueryLogConfigPolicy$ResolverQueryLogConfigPolicy`
            // lists them: these rows are about the `Arn`, so the document they
            // carry has to be one the service would attach.
            "Action": ["route53resolver:ListResolverQueryLogConfigs"],
            "Resource": "*",
        }],
    })
    .to_string();

    for (case, arn) in [
        ("text that is no ARN at all", "not-an-arn"),
        ("the bare configuration id", "rqlc-0123456789abcdef0"),
        ("the ARN prefix alone", "arn:aws"),
        ("an ARN with too few fields", "arn:aws:route53resolver:us-west-2"),
        (
            "an ARN with an empty partition",
            "arn::route53resolver:us-west-2:000000000000:resolver-query-log-config/rqlc-1",
        ),
        (
            "an ARN naming no resource",
            "arn:aws:route53resolver:us-west-2:000000000000:",
        ),
    ] {
        assert_refusal(
            &router,
            case,
            "PutResolverQueryLogConfigPolicy",
            json!({ "Arn": arn, "ResolverQueryLogConfigPolicy": policy }),
            "InvalidParameterException",
            INVALID_ARN_SENTENCE,
        )
        .await;
    }

    for (index, (case, arn)) in [
        (
            "a configuration id nothing was created under",
            "arn:aws:route53resolver:us-west-2:000000000000:resolver-query-log-config/rqlc-0000",
        ),
        (
            "another resource type",
            "arn:aws:route53resolver:us-west-2:000000000000:resolver-endpoint/rslvr-out-0000",
        ),
        (
            "another vendor's namespace",
            "arn:aws:logs:us-west-2:000000000000:log-group:/absent",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        assert_traced_refusal(
            &router,
            600 + u32::try_from(index).expect("a small index"),
            case,
            "PutResolverQueryLogConfigPolicy",
            json!({ "Arn": arn, "ResolverQueryLogConfigPolicy": policy }),
            "ResourceNotFoundException",
            CONFIG_NOT_FOUND_SENTENCE,
        )
        .await;
    }

    // The write is about the ARN: the policy still attaches to a configuration
    // this account really holds, and a read reports it back.
    let created = ok(
        &router,
        "CreateResolverQueryLogConfig",
        json!({
            "CreatorRequestId": "policy-arn-form",
            "Name": "policy-arn-form",
            "DestinationArn": DESTINATION,
        }),
    )
    .await;
    let config = created
        .get("ResolverQueryLogConfig")
        .expect("the create answers with the ResolverQueryLogConfig");
    let arn = string_member(config, "Arn");
    let written = ok(
        &router,
        "PutResolverQueryLogConfigPolicy",
        json!({ "Arn": arn, "ResolverQueryLogConfigPolicy": policy }),
    )
    .await;
    assert_eq!(
        written.get("ReturnValue").and_then(Value::as_bool),
        Some(true),
        "a well-formed ARN of a configuration this account holds must be served, got {written}"
    );
    let read = ok(
        &router,
        "GetResolverQueryLogConfigPolicy",
        json!({ "Arn": arn }),
    )
    .await;
    assert!(
        !string_member(&read, "ResolverQueryLogConfigPolicy").is_empty(),
        "the attached policy must be readable back, got {read}"
    );
}
