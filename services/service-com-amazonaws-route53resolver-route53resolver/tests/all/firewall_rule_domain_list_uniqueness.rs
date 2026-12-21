// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one rule a DNS Firewall rule group holds per domain
//! list.
//!
//! The rule under test: a rule IS the group's decision about the domains of the
//! list it matches on for the queries it evaluates, and every other operation
//! addresses a rule by its group, that list and its `Qtype`, so a group holds at
//! most one rule per domain list and query type. A second rule on a pair the
//! group already has a rule for is refused with the service's coded sentence
//! naming the group and the list — as the exception of `CreateFirewallRule`,
//! and as the per-entry error of `BatchCreateFirewallRule`, whose other entries
//! are created all the same — and the rule the group already held is untouched.
//! A rule on the same list evaluating another query type is another decision and
//! is created.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member, traced_message, Emulator};

/// The sentence a second rule on one domain list is refused with, written out
/// here rather than built from the emulator's own constants so the wording
/// itself is what this suite pins: the service error code for the fault and the
/// two ids the entry named.
fn domain_list_in_use_sentence(group: &str, list: &str) -> String {
    format!(
        "[RSLVR-02202] You can’t associate a rule with this DNS Firewall rule group \"{group}\". \
         It already has a rule associated with the domain list \"{list}\"."
    )
}

/// Create one rule group over the wire and answer its id.
async fn rule_group(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers a FirewallRuleGroup"),
        "Id",
    )
}

/// Create one domain list over the wire and answer its id.
async fn domain_list(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers a FirewallDomainList"),
        "Id",
    )
}

/// One entry of a create, as both the single create and a batch entry state it.
fn entry(token: &str, group: &str, list: &str, priority: i64, name: &str) -> Value {
    json!({
        "CreatorRequestId": token,
        "FirewallRuleGroupId": group,
        "FirewallDomainListId": list,
        "Priority": priority,
        "Action": "ALERT",
        "Name": name,
    })
}

/// The `Name`s of the rules `ListFirewallRules` reports for `group`.
async fn rule_names(router: &Emulator, group: &str) -> Vec<String> {
    let listed = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .map(|rules| rules.iter().map(|rule| string_member(rule, "Name")).collect())
        .unwrap_or_default()
}

/// `CreateFirewallRule` refuses a second rule on a domain list the group already
/// has a rule for at the same query type, with the coded sentence naming the
/// group and the list, and writes nothing.
///
/// The rows span what the rule generalises over: how the second rule DIFFERS
/// from the one the group already holds — another priority, another action —
/// neither of which scopes the uniqueness, since the rule is addressed by its
/// group, its domain list and its query type alone.
#[tokio::test]
async fn a_second_rule_on_one_domain_list_is_refused_by_the_create() {
    let router = emulator();
    let group = rule_group(&router, "one-rule-per-list").await;
    let held = domain_list(&router, "held-list").await;
    let free = domain_list(&router, "free-list").await;

    ok(&router, "CreateFirewallRule", entry("first", &group, &held, 100, "first")).await;

    for (case, body) in [
        (
            "another priority",
            entry("second", &group, &held, 200, "second"),
        ),
        (
            "another action and priority",
            json!({
                "CreatorRequestId": "third",
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": held,
                "Priority": 300,
                "Action": "BLOCK",
                "BlockResponse": "NODATA",
                "Name": "third",
            }),
        ),
    ] {
        let (status, refused) = call(&router, "CreateFirewallRule", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a second rule on one domain list must be refused, got {status}: \
             {refused}"
        );
        assert!(
            error_type(&refused).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {refused}"
        );
        let message = string_member(&refused, "Message");
        let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
            panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
        });
        assert_eq!(
            stated,
            domain_list_in_use_sentence(&group, &held),
            "case {case:?}: the refusal must name the group and the domain list, got {message:?}"
        );
        assert!(
            !trace.is_empty(),
            "case {case:?}: the clause must carry this request's trace id, got {message:?}"
        );
        let names = rule_names(&router, &group).await;
        assert_eq!(
            names,
            vec!["first".to_string()],
            "case {case:?}: a refused create must leave the group's rules alone, got {names:?}"
        );
    }

    // A rule on a list the group has no rule for is created all the same, and so
    // is one on the SAME list evaluating another query type: the pair is what
    // the uniqueness is over, which is what shows the refusals above are about
    // it and not about the group.
    ok(
        &router,
        "CreateFirewallRule",
        entry("on-free-list", &group, &free, 500, "on-free-list"),
    )
    .await;
    ok(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "another-qtype",
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": held,
            "Priority": 600,
            "Action": "ALERT",
            "Qtype": "AAAA",
            "Name": "another-qtype",
        }),
    )
    .await;
    let names = rule_names(&router, &group).await;
    assert_eq!(
        names,
        vec![
            "first".to_string(),
            "on-free-list".to_string(),
            "another-qtype".to_string(),
        ],
        "a rule on another domain list, and one on the same list for another query type, must be \
         created, got {names:?}"
    );
}

/// `BatchCreateFirewallRule` decides each entry on its own: the entry naming a
/// list the group already has a rule for is reported in `CreateErrors` with the
/// same code and sentence the single create answers — the call itself succeeds —
/// and the legal entries are created.
///
/// The rows inside one call span the positions an offending entry can take: one
/// before a legal entry, one after it, and a second offending entry naming the
/// same list again.
#[tokio::test]
async fn a_second_rule_on_one_domain_list_is_reported_as_a_batch_entry_error() {
    let router = emulator();
    let group = rule_group(&router, "batch-one-rule-per-list").await;
    let held = domain_list(&router, "batch-held-list").await;
    let fresh = domain_list(&router, "batch-fresh-list").await;
    let other = domain_list(&router, "batch-other-list").await;

    ok(
        &router,
        "CreateFirewallRule",
        entry("batch-first", &group, &held, 100, "batch-first"),
    )
    .await;

    let answered = ok(
        &router,
        "BatchCreateFirewallRule",
        json!({
            "CreateFirewallRuleEntries": [
                entry("batch-dup-one", &group, &held, 200, "batch-dup-one"),
                entry("batch-good", &group, &fresh, 300, "batch-good"),
                entry("batch-dup-two", &group, &held, 400, "batch-dup-two"),
                entry("batch-good-two", &group, &other, 500, "batch-good-two"),
            ],
        }),
    )
    .await;

    let created: Vec<String> = answered
        .get("CreatedFirewallRules")
        .and_then(Value::as_array)
        .map(|rules| rules.iter().map(|rule| string_member(rule, "Name")).collect())
        .unwrap_or_default();
    assert_eq!(
        created,
        vec!["batch-good".to_string(), "batch-good-two".to_string()],
        "only the entries naming a list the group has no rule for are created, got {created:?}"
    );

    let errors = answered
        .get("CreateErrors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        errors.len(),
        2,
        "each offending entry must be reported once, got {errors:?}"
    );
    for (index, error) in errors.iter().enumerate() {
        let case = format!("offending entry {index}");
        assert_eq!(
            string_member(error, "Code"),
            "ValidationException",
            "case {case:?}: the entry error must carry the code the single create answers, got \
             {error}"
        );
        // A per-entry error is a member of a body the call is SERVED with, not
        // an exception, so it carries the sentence alone and no trace clause.
        assert_eq!(
            string_member(error, "Message"),
            domain_list_in_use_sentence(&group, &held),
            "case {case:?}: the entry error must state the fault's sentence, got {error}"
        );
        assert_eq!(
            error
                .get("FirewallRule")
                .map(|entry| string_member(entry, "FirewallDomainListId")),
            Some(held.clone()),
            "case {case:?}: the error must carry the entry that caused it, got {error}"
        );
    }

    // The pre-existing rule is untouched, and the group now holds exactly one
    // rule per domain list.
    let names = rule_names(&router, &group).await;
    assert_eq!(
        names,
        vec![
            "batch-first".to_string(),
            "batch-good".to_string(),
            "batch-good-two".to_string(),
        ],
        "the group must hold the pre-existing rule and the created entries, got {names:?}"
    );
}
