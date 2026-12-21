// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a DNS Firewall domain list admits as an ENTRY,
//! beyond the form of a domain specification.
//!
//! Two rules are under test, both about the VALUE a write asks a list to hold:
//!
//! * a list holds every entry as a fully qualified name, so a specification is
//!   admitted only while the name it becomes once rooted is still a domain name;
//!   one that is not is refused `ValidationException` with the service's coded
//!   sentence, which states the offending value rooted as its example, and the
//!   list is left exactly as it was;
//! * `DENY` "only accepts fully qualified domain names (no wildcards) for
//!   AutoAllowlist domain lists", so a wildcard named in a denial is refused with
//!   that fault's own coded sentence and the entry stays on the list.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{
    call, emulator, error_type, ok, settled_rule_group, string_member, traced_message, Emulator,
};

/// A name of exactly `characters` characters, written as dot-separated labels of
/// at most the 63 octets RFC 1035 §2.3.4 allows.
fn name_of(characters: usize) -> String {
    let mut name = String::new();
    while name.len() < characters {
        if !name.is_empty() {
            name.push('.');
        }
        let remaining = characters - name.len();
        name.push_str(&"a".repeat(remaining.min(63)));
    }
    name
}

/// The whole sentence a request naming a domain the service does not admit is
/// refused with, written out here rather than built from the emulator's own
/// constants so the wording itself is what this suite pins — the trailing space
/// the service writes before the trace clause included.
fn not_valid_sentence(example: &str) -> String {
    format!(
        "[RSLVR-02020] The request contains domains that aren’t valid. Example: \"{example}.\". \
         Correct the domains and try again. "
    )
}

/// The whole sentence a `DENY` naming a wildcard is refused with.
fn deny_wildcard_sentence(domain: &str) -> String {
    format!(
        "[RSLVR-02404] The DENY operation only accepts fully qualified domain names (no \
         wildcards) for AutoAllowlist domain lists: {domain}."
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

/// The domains `ListFirewallDomains` reports for `id`.
async fn list_domains(router: &Emulator, id: &str) -> Vec<String> {
    let listed = ok(
        router,
        "ListFirewallDomains",
        json!({ "FirewallDomainListId": id }),
    )
    .await;
    listed
        .get("Domains")
        .and_then(Value::as_array)
        .map(|domains| {
            domains
                .iter()
                .map(|domain| domain.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A specification the list can still root is stored; one it cannot is refused
/// with the coded sentence naming it, rooted, as the example — and the list
/// keeps exactly what it held.
///
/// The rows span the length bound from both sides and the ways a value can fail
/// to name a domain at all: the longest specification a rooted entry leaves room
/// for, the one just past it, a short name, a wildcard (which is rooted the same
/// way), and a value whose labels are not labels.
#[tokio::test]
async fn a_domain_the_list_cannot_root_is_refused_with_its_coded_sentence() {
    let router = emulator();

    // The published bound is the model's `FirewallDomainName` length (1..255),
    // and a stored entry carries the root label on top of the submitted value,
    // so the longest value that still names a domain is 254 characters.
    let longest = name_of(254);
    let over_long = name_of(255);

    for (case, domain, stored) in [
        ("a short name", "example.test".to_string(), true),
        ("a wildcard", "*.example.test".to_string(), true),
        (
            "the longest value a rooted entry leaves room for",
            longest.clone(),
            true,
        ),
        ("one character past that length", over_long.clone(), false),
        ("an empty label", "a..example.test".to_string(), false),
        ("a character the doc excludes", "exa/mple.test".to_string(), false),
    ] {
        let id = domain_list(&router, &format!("entry-{}", case.len())).await;
        let before = list_domains(&router, &id).await;
        let (status, body) = call(
            &router,
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": id.clone(),
                "Operation": "ADD",
                "Domains": [domain.clone()],
            }),
        )
        .await;

        if stored {
            assert_eq!(
                status, 200,
                "case {case:?}: {domain:?} still names a domain once rooted, so the update must \
                 be accepted, got {status}: {body}"
            );
            let after = list_domains(&router, &id).await;
            assert_eq!(
                after,
                vec![format!("{domain}.")],
                "case {case:?}: the list must hold the rooted name, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: {domain:?} names no domain, so the update must be refused, got \
             {status}: {body}"
        );
        assert!(
            error_type(&body).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {body}"
        );
        let message = string_member(&body, "Message");
        let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
            panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
        });
        assert_eq!(
            stated,
            not_valid_sentence(&domain),
            "case {case:?}: the refusal must state the invalid-domain fault with the offending \
             value as its example, got {message:?}"
        );
        assert!(
            !trace.is_empty(),
            "case {case:?}: the clause must carry this request's trace id, got {message:?}"
        );
        let after = list_domains(&router, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must leave the stored domains alone, got {after:?}"
        );
    }
}

/// The managed domain list of an AutoAllowlist rule, created by the rule DNS
/// Firewall maintains it for: its id and the rule's group.
async fn auto_allowlist_list(router: &Emulator, name: &str) -> String {
    let group = {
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
    };
    let rule = ok(
        router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": format!("rule-{name}"),
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": 150,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
        }),
    )
    .await;
    let rule = rule
        .get("FirewallRule")
        .expect("the create answers a FirewallRule");
    // The rule reaches its settled step before the list it owns takes a write,
    // so a refusal below is about the domain and not about a change in flight.
    settled_rule_group(router, &group, name).await;
    string_member(
        rule.get("FirewallRuleType")
            .and_then(|rule_type| rule_type.get("AutoAllowlist"))
            .expect("an AutoAllowlist rule reports its configuration"),
        "AutoAllowlistFirewallDomainListId",
    )
}

/// `DENY` takes fully qualified names only: a wildcard is refused with the
/// coded sentence that names it, and the list keeps the entry the denial asked
/// to take off.
///
/// The rows span the spellings of a wildcard the domain form admits: over a
/// name, over one label, the bare asterisk and the rooted one — beside a fully
/// qualified name, which the same call accepts.
#[tokio::test]
async fn a_deny_naming_a_wildcard_is_refused_with_its_coded_sentence() {
    let router = emulator();
    let id = auto_allowlist_list(&router, "deny-wildcards").await;

    // The managed list holds the wildcards and the host before any denial, so
    // each refusal below is about the DENY and not about an absent entry.
    let seeded = ["*.ads.example.test", "*.example.test", "*", "host.example.test"];
    ok(
        &router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": id.clone(),
            "Operation": "ADD",
            "Domains": seeded,
        }),
    )
    .await;
    let before = list_domains(&router, &id).await;
    assert_eq!(
        before.len(),
        seeded.len(),
        "the managed list must hold every seeded domain, got {before:?}"
    );

    for case in ["*.ads.example.test", "*.example.test", "*", "*."] {
        let (status, body) = call(
            &router,
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": id.clone(),
                "Operation": "DENY",
                "Domains": [case],
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: DENY takes no wildcard, so the update must be refused, got {status}: \
             {body}"
        );
        assert!(
            error_type(&body).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {body}"
        );
        let message = string_member(&body, "Message");
        let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
            panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
        });
        assert_eq!(
            stated,
            deny_wildcard_sentence(case),
            "case {case:?}: the refusal must state the wildcard fault with the offending value, \
             got {message:?}"
        );
        assert!(
            !trace.is_empty(),
            "case {case:?}: the clause must carry this request's trace id, got {message:?}"
        );
        let after = list_domains(&router, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused denial must leave the stored domains alone, got {after:?}"
        );
    }

    // The same call with a fully qualified name is the denial the operation
    // does take, which is what shows the refusals above are about the wildcard.
    ok(
        &router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": id.clone(),
            "Operation": "DENY",
            "Domains": ["host.example.test"],
        }),
    )
    .await;
    let after = list_domains(&router, &id).await;
    assert!(
        !after.contains(&"host.example.test.".to_string()),
        "a denial of a fully qualified name must take it off the list, got {after:?}"
    );
}
