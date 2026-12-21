// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DNS Firewall rule group a firewall policy's resolved
//! IP validation names.
//!
//! The rule under test: a firewall-policy write that configures
//! `Route53ResolvedIPValidation` is served only when the
//! `DNSFirewallRuleGroupId` it names is a Route 53 Resolver DNS Firewall rule
//! group this account holds — "the ID ... must also exist and be accessible from
//! your account. Network Firewall validates this when you create or update the
//! policy"
//! (`smithy_query(query="doc",shape="Route53ResolvedIPValidation",member="DNSFirewallRuleGroupId")`).
//! A write naming one that does not resolve is refused with
//! `InvalidRequestException` (HTTP 400) and changes nothing: the policy a refused
//! create would have minted does not exist, and a refused update leaves the stored
//! document and the policy's `UpdateToken` exactly as they were.
//!
//! The rule group is not this service's resource, so the suite mounts Amazon Route
//! 53 Resolver beside Network Firewall on one engine
//! ([`Harness::with_route53resolver`]) and mints the real rule groups THERE,
//! through that service's own `CreateFirewallRuleGroup`.
//!
//! Each test is a TABLE whose rows span the class the rule covers: a rule group
//! this account holds, a second one (so a swap between two real groups stays
//! served), a rule group that was minted and then deleted, and ids of the modelled
//! shape that were never minted at all — asserted over both generations of
//! firewall policy and over the create and the update path of each.

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, Harness, NOT_FOUND_MESSAGE};

/// The text a policy naming a DNS Firewall rule group this account cannot reach is
/// refused with, as recorded off the service: entirely fixed, interpolating
/// neither the id the request carried nor the policy it was submitted for.
const UNREACHABLE_MESSAGE: &str =
    "Given DNS firewall rule group does not exist or is inaccessible from account";

/// Ids of the shape the model pins — "the ID must match the pattern
/// `^rslvr-frg-[0-9a-f]+$`"
/// (`smithy_query(query="doc",shape="Route53ResolvedIPValidation",member="DNSFirewallRuleGroupId")`)
/// — that no `CreateFirewallRuleGroup` ever minted, so the shape alone resolves
/// nothing.
const NEVER_MINTED: [&str; 2] = ["rslvr-frg-0000000000000000", "rslvr-frg-9f8e7d6c5b4a3210"];

/// One `DNSFirewallRuleGroupId` the rule is asserted over, and whether Route 53
/// Resolver holds a rule group under it.
struct IdCase {
    label: String,
    id: String,
    reachable: bool,
}

/// Mint a DNS Firewall rule group in Route 53 Resolver and return its id.
async fn mint_rule_group(harness: &Harness, name: &str) -> String {
    let created = harness
        .route53resolver()
        .create_firewall_rule_group()
        .name(name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {name:?}: the rule group must be minted: {error:?}"));
    created
        .firewall_rule_group()
        .and_then(::aws_sdk_route53resolver::types::FirewallRuleGroup::id)
        .unwrap_or_else(|| panic!("case {name:?}: the minted rule group must carry an id"))
        .to_string()
}

/// The rows every test below is driven over: two rule groups this account holds,
/// one it held and deleted, and the two ids nothing ever minted.
async fn id_cases(harness: &Harness) -> Vec<IdCase> {
    let mut cases = vec![
        IdCase {
            label: "a rule group this account holds".to_string(),
            id: mint_rule_group(harness, "resolved-ip-first").await,
            reachable: true,
        },
        IdCase {
            label: "a second rule group this account holds".to_string(),
            id: mint_rule_group(harness, "resolved-ip-second").await,
            reachable: true,
        },
    ];

    let deleted = mint_rule_group(harness, "resolved-ip-deleted").await;
    harness
        .route53resolver()
        .delete_firewall_rule_group()
        .firewall_rule_group_id(&deleted)
        .send()
        .await
        .expect("the rule group must be deleted in Route 53 Resolver");
    cases.push(IdCase {
        label: "a rule group this account deleted".to_string(),
        id: deleted,
        reachable: false,
    });

    cases.extend(NEVER_MINTED.iter().map(|id| IdCase {
        label: format!("the never-minted id {id}"),
        id: (*id).to_string(),
        reachable: false,
    }));
    cases
}

/// A `Route53ResolvedIPValidation` document naming `rule_group_id`, with every
/// other member spelled as the model constrains it: a
/// `Route53ResolvedIPValidationAction`, a `DNSExpiryExceptionPolicy` and one
/// source address range.
fn validation(rule_group_id: &str) -> Value {
    json!({
        "Action": "DROP",
        "DNSFirewallRuleGroupId": rule_group_id,
        "DNSExpiryExceptionPolicy": "REJECT",
        "SourceIPRanges": [{ "AddressDefinition": "10.20.0.0/16" }],
    })
}

/// A first-generation policy document carrying the resolved IP validation for
/// `rule_group_id` beside the two members the model marks required.
fn policy_document(rule_group_id: &str) -> Value {
    json!({
        "StatelessDefaultActions": ["aws:forward_to_sfe"],
        "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
        "Route53ResolvedIPValidation": validation(rule_group_id),
    })
}

/// A Next Generation policy document carrying the same validation; it needs no
/// other member, as the policies in `firewall_policies_v2` show.
fn policy_v2_document(rule_group_id: &str) -> Value {
    json!({ "Route53ResolvedIPValidation": validation(rule_group_id) })
}

/// The `DNSFirewallRuleGroupId` a policy projection reports, or `<none>`.
fn stored_id(body: &Value, document_member: &str) -> String {
    body.get(document_member)
        .and_then(|document| document.get("Route53ResolvedIPValidation"))
        .and_then(|validation| validation.get("DNSFirewallRuleGroupId"))
        .and_then(Value::as_str)
        .unwrap_or("<none>")
        .to_string()
}

/// Assert that `target` with `request` was refused with HTTP 400
/// `InvalidRequestException` carrying exactly [`UNREACHABLE_MESSAGE`].
async fn assert_refused(harness: &Harness, case: &str, target: &str, request: &Value) {
    let (status, body) = harness.call(target, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected {target} to answer 400 InvalidRequestException, \
         got {status} {body:?}"
    );
    let actual = error_message(&body);
    assert_eq!(
        actual, UNREACHABLE_MESSAGE,
        "case {case:?}: expected {target} to answer the unreachable-rule-group message, \
         got {actual:?}"
    );
}

/// Assert that `target` with `request` was refused as a missing resource, which is
/// what a policy a refused create never minted answers.
async fn assert_not_found(harness: &Harness, case: &str, target: &str, request: &Value) {
    let (status, body) = harness.call(target, request).await;
    assert_eq!(
        (status, error_code(&body).as_str(), error_message(&body)),
        (
            400,
            "ResourceNotFoundException",
            NOT_FOUND_MESSAGE.to_string()
        ),
        "case {case:?}: expected {target} to report no such policy, got {status} {body:?}"
    );
}

#[tokio::test]
async fn a_create_serves_only_a_dns_firewall_rule_group_this_account_holds() {
    let harness = Harness::with_route53resolver();
    for (index, case) in id_cases(&harness).await.into_iter().enumerate() {
        let name = format!("resolved-ip-create-{index}");
        let request = json!({
            "FirewallPolicyName": name,
            "FirewallPolicy": policy_document(&case.id),
        });
        let describe = json!({ "FirewallPolicyName": name });

        if !case.reachable {
            assert_refused(&harness, &case.label, "CreateFirewallPolicy", &request).await;
            // Nothing was created: the name the refused create named holds no
            // policy at all.
            assert_not_found(&harness, &case.label, "DescribeFirewallPolicy", &describe).await;
            continue;
        }

        let created = harness.ok("CreateFirewallPolicy", &request).await;
        assert_eq!(
            stored_id(&created, "FirewallPolicy"),
            "<none>",
            "case {:?}: a create reports the policy's high-level properties only, got {created:?}",
            case.label
        );
        let described = harness.ok("DescribeFirewallPolicy", &describe).await;
        assert_eq!(
            stored_id(&described, "FirewallPolicy"),
            case.id,
            "case {:?}: expected the stored document to name that rule group, got {described:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn an_update_serves_only_a_dns_firewall_rule_group_this_account_holds() {
    let harness = Harness::with_route53resolver();
    let cases = id_cases(&harness).await;
    let held = cases
        .iter()
        .find(|case| case.reachable)
        .map(|case| case.id.clone())
        .expect("the rows must hold a reachable rule group to start from");

    let name = "resolved-ip-update";
    let created = harness
        .ok(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": name,
                "FirewallPolicy": policy_document(&held),
            }),
        )
        .await;
    let mut token = string_at(&created, &["UpdateToken"]).to_string();
    let mut stored = held;

    for case in cases {
        let request = json!({
            "FirewallPolicyName": name,
            "UpdateToken": token,
            "FirewallPolicy": policy_document(&case.id),
        });
        let describe = json!({ "FirewallPolicyName": name });

        if !case.reachable {
            assert_refused(&harness, &case.label, "UpdateFirewallPolicy", &request).await;
            // A refused update is not a change: the stored document still names
            // the rule group it named, and the token a concurrent writer holds is
            // still the current one.
            let described = harness.ok("DescribeFirewallPolicy", &describe).await;
            assert_eq!(
                (
                    stored_id(&described, "FirewallPolicy"),
                    string_at(&described, &["UpdateToken"]).to_string()
                ),
                (stored.clone(), token.clone()),
                "case {:?}: expected the refused update to leave the policy as it was, \
                 got {described:?}",
                case.label
            );
            continue;
        }

        let updated = harness.ok("UpdateFirewallPolicy", &request).await;
        let advanced = string_at(&updated, &["UpdateToken"]).to_string();
        assert_ne!(
            advanced, token,
            "case {:?}: expected the served update to advance the token, got {updated:?}",
            case.label
        );
        let described = harness.ok("DescribeFirewallPolicy", &describe).await;
        assert_eq!(
            (
                stored_id(&described, "FirewallPolicy"),
                string_at(&described, &["UpdateToken"]).to_string()
            ),
            (case.id.clone(), advanced.clone()),
            "case {:?}: expected the served update to store that rule group, got {described:?}",
            case.label
        );
        token = advanced;
        stored = case.id;
    }
}

#[tokio::test]
async fn a_next_generation_policy_resolves_the_same_reference() {
    let harness = Harness::with_route53resolver();
    let cases = id_cases(&harness).await;
    let held = cases
        .iter()
        .find(|case| case.reachable)
        .map(|case| case.id.clone())
        .expect("the rows must hold a reachable rule group to start from");

    // One Next Generation policy the updates below edit, created on a rule group
    // this account holds.
    let name = "resolved-ip-ng";
    let created = harness
        .ok(
            "CreateFirewallPolicyV2",
            &json!({
                "FirewallPolicyV2Name": name,
                "FirewallPolicyV2": policy_v2_document(&held),
            }),
        )
        .await;
    let mut token = string_at(&created, &["UpdateToken"]).to_string();
    let mut stored = held;

    for (index, case) in cases.into_iter().enumerate() {
        let minted = format!("resolved-ip-ng-create-{index}");
        let create = json!({
            "FirewallPolicyV2Name": minted,
            "FirewallPolicyV2": policy_v2_document(&case.id),
        });
        let describe_minted = json!({ "FirewallPolicyV2Name": minted });
        let update = json!({
            "FirewallPolicyV2Name": name,
            "UpdateToken": token,
            "FirewallPolicyV2": policy_v2_document(&case.id),
        });
        let describe = json!({ "FirewallPolicyV2Name": name });

        if !case.reachable {
            assert_refused(&harness, &case.label, "CreateFirewallPolicyV2", &create).await;
            assert_not_found(
                &harness,
                &case.label,
                "DescribeFirewallPolicyV2",
                &describe_minted,
            )
            .await;

            assert_refused(&harness, &case.label, "UpdateFirewallPolicyV2", &update).await;
            let described = harness.ok("DescribeFirewallPolicyV2", &describe).await;
            assert_eq!(
                (
                    stored_id(&described, "FirewallPolicyV2"),
                    string_at(&described, &["UpdateToken"]).to_string()
                ),
                (stored.clone(), token.clone()),
                "case {:?}: expected the refused update to leave the policy as it was, \
                 got {described:?}",
                case.label
            );
            continue;
        }

        harness.ok("CreateFirewallPolicyV2", &create).await;
        let described = harness.ok("DescribeFirewallPolicyV2", &describe_minted).await;
        assert_eq!(
            stored_id(&described, "FirewallPolicyV2"),
            case.id,
            "case {:?}: expected the stored document to name that rule group, got {described:?}",
            case.label
        );

        let updated = harness.ok("UpdateFirewallPolicyV2", &update).await;
        token = string_at(&updated, &["UpdateToken"]).to_string();
        stored = case.id;
        let described = harness.ok("DescribeFirewallPolicyV2", &describe).await;
        assert_eq!(
            (
                stored_id(&described, "FirewallPolicyV2"),
                string_at(&described, &["UpdateToken"]).to_string()
            ),
            (stored.clone(), token.clone()),
            "case {:?}: expected the served update to store that rule group, got {described:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn a_dry_run_resolves_the_reference_and_stores_nothing() {
    let harness = Harness::with_route53resolver();
    let held = mint_rule_group(&harness, "resolved-ip-dry-run").await;

    // A dry run "returns the value that the request would return if you ran it
    // with dry run set to FALSE, but doesn't make additions or changes to your
    // resources" (`CreateFirewallPolicyRequest$DryRun`), so the same reference
    // decides it — and either way no policy is left behind.
    for (case, id, reachable) in [
        ("a rule group this account holds", held, true),
        ("the never-minted id", NEVER_MINTED[0].to_string(), false),
    ] {
        let name = "resolved-ip-dry-run-policy";
        let request = json!({
            "FirewallPolicyName": name,
            "DryRun": true,
            "FirewallPolicy": policy_document(&id),
        });
        if reachable {
            harness.ok("CreateFirewallPolicy", &request).await;
        } else {
            assert_refused(&harness, case, "CreateFirewallPolicy", &request).await;
        }
        assert_not_found(
            &harness,
            case,
            "DescribeFirewallPolicy",
            &json!({ "FirewallPolicyName": name }),
        )
        .await;
    }
}
