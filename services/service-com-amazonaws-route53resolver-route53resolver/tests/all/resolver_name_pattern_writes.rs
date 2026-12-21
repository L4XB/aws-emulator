// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the modelled `Name` pattern on the Resolver endpoint and
//! Resolver rule writes.
//!
//! The rule under test: every member that targets the model's `Name`
//! (`smithy_query(query="shape",shape="Name")`, pattern
//! `^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$`) admits only letters, digits, hyphens,
//! underscores, apostrophes and spaces, at least one of them, and never digits
//! alone. The negative lookahead is outside the syntax the boundary validator's
//! regex engine accepts, so a value the pattern excludes reaches the handler;
//! it is refused there with the same HTTP 400 `ValidationException` and the same
//! constraint sentence the boundary validator words — the violation count, the
//! rejected value, the member path and the expression the value had to satisfy —
//! and nothing is written.
//!
//! The DNS Firewall writes have their own suites for the same member
//! ([`super::firewall_rule_groups`], [`super::firewall_domain_lists`]); what
//! this one pins is the writes of the Resolver endpoint and rule planes, which
//! carry the same member.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member, Emulator};

/// The `Name` pattern as a refusal QUOTES it: the model's expression without the
/// whole-value `^`/`$` pair it is wrapped in, which is the form the recorded
/// refusal of a digits-only name carries.
const PATTERN: &str = r"(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)";

/// The names the pattern excludes, spanning what it generalises over: digits
/// alone (its negative lookahead) at one and at several digits, a character
/// outside the admitted set, a separator the set does not carry, and a letter
/// outside ASCII.
const REFUSED_NAMES: &[(&str, &str)] = &[
    ("one digit", "7"),
    ("digits alone", "8053"),
    ("a leading zero, digits alone", "0042"),
    ("a character outside the set", "bad/name"),
    ("a dot, which the set does not carry", "rule.one"),
    ("a non-ASCII letter", "règle"),
];

/// The names the pattern admits, so a refusal above is about the value and not
/// about the member being read at all.
const ADMITTED_NAMES: &[(&str, &str)] = &[
    ("letters", "rule"),
    ("digits beside letters", "rule8053"),
    ("a hyphen, an underscore and a space", "my rule-2_b"),
];

/// Create one SYSTEM Resolver rule — which needs no endpoint and no target
/// addresses — under `name`, and answer the response.
async fn create_rule(router: &Emulator, token: &str, name: &str) -> (u16, Value) {
    call(
        router,
        "CreateResolverRule",
        json!({
            "CreatorRequestId": token,
            "Name": name,
            "RuleType": "SYSTEM",
            "DomainName": format!("{token}.example.test"),
        }),
    )
    .await
}

/// Assert `body` is the constraint refusal of `name`: HTTP 400
/// `ValidationException` stating the violation the framework words for a value
/// outside a modelled pattern.
fn assert_pattern_refusal(case: &str, status: u16, body: &Value, name: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: a Name the pattern excludes must be refused, got {status}: {body}"
    );
    assert!(
        error_type(body).contains("ValidationException"),
        "case {case:?}: the refusal must name ValidationException, got {body}"
    );
    let message = string_member(body, "Message") + &string_member(body, "message");
    assert_eq!(
        message,
        format!(
            "1 validation error detected: Value '{name}' at 'name' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {PATTERN}"
        ),
        "case {case:?}: the refusal must state the constraint violation of the member, got \
         {message:?}"
    );
}

/// `CreateResolverRule` refuses a `Name` the pattern excludes and creates
/// nothing; a name it admits is created and read back.
#[tokio::test]
async fn a_rule_name_outside_the_modelled_pattern_is_refused() {
    let router = emulator();

    for (index, (case, name)) in REFUSED_NAMES.iter().enumerate() {
        let (status, body) = create_rule(&router, &format!("rule-refused-{index}"), name).await;
        assert_pattern_refusal(case, status, &body, name);
    }

    for (index, (case, name)) in ADMITTED_NAMES.iter().enumerate() {
        let (status, body) = create_rule(&router, &format!("rule-admitted-{index}"), name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a Name the pattern admits must be accepted, got {status}: {body}"
        );
        assert_eq!(
            string_member(
                body.get("ResolverRule")
                    .unwrap_or_else(|| panic!("case {case:?}: the create answers a rule")),
                "Name"
            ),
            *name,
            "case {case:?}: the rule must report the name it was made with, got {body}"
        );
    }

    // Only the admitted names are rules of the account.
    let listed = ok(&router, "ListResolverRules", json!({})).await;
    let names: Vec<String> = listed
        .get("ResolverRules")
        .and_then(Value::as_array)
        .map(|rules| rules.iter().map(|rule| string_member(rule, "Name")).collect())
        .unwrap_or_default();
    for (case, name) in REFUSED_NAMES {
        assert!(
            !names.contains(&(*name).to_string()),
            "case {case:?}: a refused create must write no rule, got {names:?}"
        );
    }
}

/// `AssociateResolverRule` refuses a `Name` the pattern excludes and associates
/// nothing; a name it admits is associated and read back.
#[tokio::test]
async fn an_association_name_outside_the_modelled_pattern_is_refused() {
    let router = emulator();
    let created = ok(
        &router,
        "CreateResolverRule",
        json!({
            "CreatorRequestId": "assoc-name-rule",
            "Name": "assoc-name-rule",
            "RuleType": "SYSTEM",
            "DomainName": "assoc.example.test",
        }),
    )
    .await;
    let rule = string_member(
        created
            .get("ResolverRule")
            .expect("the create answers a ResolverRule"),
        "Id",
    );
    router.hold_vpcs(["vpc-assoc-name"]);

    for (case, name) in REFUSED_NAMES {
        let (status, body) = call(
            &router,
            "AssociateResolverRule",
            json!({
                "ResolverRuleId": rule.clone(),
                "VPCId": "vpc-assoc-name",
                "Name": name,
            }),
        )
        .await;
        assert_pattern_refusal(case, status, &body, name);
    }

    // Nothing was associated by any refusal, and the association a name the
    // pattern admits asks for is made.
    let listed = ok(&router, "ListResolverRuleAssociations", json!({})).await;
    assert_eq!(
        listed
            .get("ResolverRuleAssociations")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        0,
        "a refused associate must write no record, got {listed}"
    );
    let made = ok(
        &router,
        "AssociateResolverRule",
        json!({
            "ResolverRuleId": rule.clone(),
            "VPCId": "vpc-assoc-name",
            "Name": "assoc 8053-b",
        }),
    )
    .await;
    assert_eq!(
        string_member(
            made.get("ResolverRuleAssociation")
                .expect("the associate answers the association"),
            "Name"
        ),
        "assoc 8053-b",
        "the association must report the name it was made with, got {made}"
    );
}

/// The endpoint writes carry the same member and refuse it the same way, before
/// they resolve anything the request names: `CreateResolverEndpoint` and
/// `UpdateResolverEndpoint`.
#[tokio::test]
async fn an_endpoint_name_outside_the_modelled_pattern_is_refused() {
    let router = emulator();
    router.hold_subnets(["subnet-00000000000000091", "subnet-00000000000000092"]);

    for (case, name) in REFUSED_NAMES {
        let (status, body) = call(
            &router,
            "CreateResolverEndpoint",
            json!({
                "CreatorRequestId": format!("endpoint-{name}"),
                "Name": name,
                "SecurityGroupIds": ["sg-00000000000000091"],
                "Direction": "INBOUND",
                "IpAddresses": [
                    { "SubnetId": "subnet-00000000000000091" },
                    { "SubnetId": "subnet-00000000000000092" },
                ],
            }),
        )
        .await;
        assert_pattern_refusal(case, status, &body, name);

        let (status, body) = call(
            &router,
            "UpdateResolverEndpoint",
            json!({
                "ResolverEndpointId": "rslvr-in-0000000000000000",
                "Name": name,
            }),
        )
        .await;
        assert_pattern_refusal(case, status, &body, name);
    }

    // No refused create wrote an endpoint.
    let listed = ok(&router, "ListResolverEndpoints", json!({})).await;
    assert_eq!(
        listed
            .get("ResolverEndpoints")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        0,
        "a refused create must write no endpoint, got {listed}"
    );
}
