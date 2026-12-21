// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the members a `FirewallPolicyV2Response` reports: the
//! RESOURCE TYPE the Next Generation policy's ARN names, the RESOLUTION every
//! instant this service reports is carried at, and the tag collection a delete
//! reports.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`: an awsJson1_0 `POST /` with
//! `X-Amz-Target: NetworkFirewall_20201112.<OperationName>`, so what is asserted
//! is the WIRE behaviour and not a handler's return value.
//!
//! The tests are tables: each row is one input in the class the rule covers, and
//! every assertion names its row and the actual value.

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, minimal_policy_document, Harness, ACCOUNT, REGION};

/// The error code a bad request carries.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// A Next Generation policy document with one policy-wide setting, which is
/// enough for every rule here: none of them reads the document.
fn policy_document() -> Value {
    json!({ "PolicyMode": "ENFORCE" })
}

/// The number a response carries at `path`, which must be a JSON number.
fn number_at(case: &str, body: &Value, path: &[&str]) -> f64 {
    let mut cursor = body;
    for step in path {
        cursor = cursor
            .get(step)
            .unwrap_or_else(|| panic!("case {case}: expected {path:?} in {body:?}"));
    }
    cursor
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: expected {path:?} to be a number in {body:?}"))
}

/// RULE: a Next Generation policy is a resource type of its own, so the ARN it
/// carries names the `firewall-policy-v2` resource type — the ARN the create
/// mints, the one every later projection of the policy reports, and the one that
/// addresses it — while a first-generation policy keeps the `firewall-policy`
/// type.
///
/// The rows differ along the policy NAME, which is what the ARN's resource field
/// carries beside the type and what the rule generalises over: the shortest name
/// the model admits (`ResourceName`, length 1..128, pattern `^[a-zA-Z0-9-]+$`),
/// a name of digits, a hyphenated name, and the longest name the model admits.
#[tokio::test]
async fn every_next_generation_policy_projection_reports_a_firewall_policy_v2_arn() {
    let harness = Harness::new();

    let longest = "n".repeat(128);
    let rows: [(&str, &str); 4] = [
        ("the shortest name the model admits", "a"),
        ("a name of digits", "90210"),
        ("a hyphenated name", "ng-arn-type-policy"),
        ("the longest name the model admits", longest.as_str()),
    ];

    for (case, name) in rows {
        let expected = format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:firewall-policy-v2/{name}");

        let created = harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": name, "FirewallPolicyV2": policy_document() }),
            )
            .await;
        assert_eq!(
            created["FirewallPolicyV2Response"]["FirewallPolicyV2Arn"],
            json!(expected),
            "case {case:?}: expected the create to mint {expected}, got {created:?}"
        );
        let token = created["UpdateToken"].clone();

        // Every later projection of the policy reports the SAME ARN, and the
        // ARN the create returned is what addresses it.
        let described = harness
            .ok(
                "DescribeFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Arn": expected }),
            )
            .await;
        assert_eq!(
            described["FirewallPolicyV2Response"]["FirewallPolicyV2Arn"],
            json!(expected),
            "case {case:?}: expected the describe to report {expected}, got {described:?}"
        );

        let updated = harness
            .ok(
                "UpdateFirewallPolicyV2",
                &json!({
                    "FirewallPolicyV2Arn": expected,
                    "UpdateToken": token,
                    "FirewallPolicyV2": json!({ "PolicyMode": "MONITOR" }),
                }),
            )
            .await;
        assert_eq!(
            updated["FirewallPolicyV2Response"]["FirewallPolicyV2Arn"],
            json!(expected),
            "case {case:?}: expected the update to report {expected}, got {updated:?}"
        );

        let listed = harness.ok("ListFirewallPoliciesV2", &json!({})).await;
        let entries = listed["FirewallPoliciesV2"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a listing, got {listed:?}"));
        assert!(
            entries
                .iter()
                .any(|entry| entry["Arn"] == json!(expected) && entry["Name"] == json!(name)),
            "case {case:?}: expected the listing to carry {expected}, got {listed:?}"
        );

        let deleted = harness
            .ok(
                "DeleteFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Arn": expected }),
            )
            .await;
        assert_eq!(
            deleted["FirewallPolicyV2Response"]["FirewallPolicyV2Arn"],
            json!(expected),
            "case {case:?}: expected the delete to report {expected}, got {deleted:?}"
        );

        // A dry run reports the ARN the policy WOULD have had, which is an ARN
        // of the same resource type.
        let dry = harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({
                    "FirewallPolicyV2Name": name,
                    "FirewallPolicyV2": policy_document(),
                    "DryRun": true,
                }),
            )
            .await;
        assert_eq!(
            dry["FirewallPolicyV2Response"]["FirewallPolicyV2Arn"],
            json!(expected),
            "case {case:?}: expected the dry run to report {expected}, got {dry:?}"
        );

        // The first generation keeps its own resource type, so the two
        // generations never mint the same ARN for one name.
        let first_generation = harness
            .ok(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": name,
                    "FirewallPolicy": minimal_policy_document(),
                }),
            )
            .await;
        assert_eq!(
            first_generation["FirewallPolicyResponse"]["FirewallPolicyArn"],
            json!(format!(
                "arn:aws:network-firewall:{REGION}:{ACCOUNT}:firewall-policy/{name}"
            )),
            "case {case:?}: expected the first generation's own resource type, got \
             {first_generation:?}"
        );
    }
}

/// RULE: a reference to a Next Generation policy must carry an ARN of that
/// resource type — an ARN of another of this service's resource types names the
/// wrong kind of resource and is refused as the bad request it is, with this
/// service's constant type-mismatch message.
///
/// The rows differ along the resource type the submitted ARN names: the
/// first-generation firewall policy, a firewall, and a rule group.
#[tokio::test]
async fn an_arn_of_another_resource_type_does_not_name_a_next_generation_policy() {
    let harness = Harness::new();
    harness
        .ok(
            "CreateFirewallPolicyV2",
            &json!({
                "FirewallPolicyV2Name": "ng-wrong-type",
                "FirewallPolicyV2": policy_document(),
            }),
        )
        .await;

    let rows: [(&str, &str); 3] = [
        ("a first-generation firewall policy", "firewall-policy"),
        ("a firewall", "firewall"),
        ("a rule group", "stateful-rulegroup"),
    ];

    for (case, resource_type) in rows {
        let arn =
            format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:{resource_type}/ng-wrong-type");
        for operation in [
            "DescribeFirewallPolicyV2",
            "DeleteFirewallPolicyV2",
            "UpdateFirewallPolicyV2",
        ] {
            let mut request = json!({ "FirewallPolicyV2Arn": arn });
            if operation == "UpdateFirewallPolicyV2" {
                request["UpdateToken"] = json!("00000000-0000-0000-0000-000000000000");
                request["FirewallPolicyV2"] = policy_document();
            }
            let (status, body) = harness.call(operation, &request).await;
            assert_eq!(
                (
                    status,
                    error_code(&body).as_str(),
                    error_message(&body).as_str()
                ),
                (
                    400,
                    INVALID_REQUEST,
                    "Resource Type and Arn(Type in Arn) do not match"
                ),
                "case {case:?}/{operation}: expected the ARN type refused, got {status} {body:?}"
            );
        }
    }
}

/// RULE: every instant this service reports is carried at whole-second
/// resolution — the epoch-seconds number on the wire has no sub-second
/// remainder, whatever the host clock that stamped the record read.
///
/// The rows differ along which response projects the instant: both generations
/// of the firewall policy, the rule group, and the write, the read and the
/// delete of each — which is what the rule generalises over, since all of them
/// report the same modelled `LastUpdateTime` member.
#[tokio::test]
async fn every_reported_instant_is_a_whole_number_of_epoch_seconds() {
    let harness = Harness::new();

    let created_v2 = harness
        .ok(
            "CreateFirewallPolicyV2",
            &json!({
                "FirewallPolicyV2Name": "ng-instants",
                "FirewallPolicyV2": policy_document(),
            }),
        )
        .await;
    let described_v2 = harness
        .ok(
            "DescribeFirewallPolicyV2",
            &json!({ "FirewallPolicyV2Name": "ng-instants" }),
        )
        .await;
    let updated_v2 = harness
        .ok(
            "UpdateFirewallPolicyV2",
            &json!({
                "FirewallPolicyV2Name": "ng-instants",
                "UpdateToken": described_v2["UpdateToken"].clone(),
                "FirewallPolicyV2": json!({ "PolicyMode": "MONITOR" }),
            }),
        )
        .await;
    let deleted_v2 = harness
        .ok(
            "DeleteFirewallPolicyV2",
            &json!({ "FirewallPolicyV2Name": "ng-instants" }),
        )
        .await;

    let created_v1 = harness.create_policy("v1-instants").await;
    let described_v1 = harness
        .ok(
            "DescribeFirewallPolicy",
            &json!({ "FirewallPolicyName": "v1-instants" }),
        )
        .await;
    let deleted_v1 = harness
        .ok(
            "DeleteFirewallPolicy",
            &json!({ "FirewallPolicyName": "v1-instants" }),
        )
        .await;

    harness
        .shared_rule_group("rg-instants", "STATEFUL", 10)
        .await;
    let described_group = harness
        .ok(
            "DescribeRuleGroup",
            &json!({ "RuleGroupName": "rg-instants", "Type": "STATEFUL" }),
        )
        .await;

    let rows: [(&str, &Value, &[&str]); 8] = [
        (
            "CreateFirewallPolicyV2",
            &created_v2,
            &["FirewallPolicyV2Response", "LastModifiedTime"],
        ),
        (
            "DescribeFirewallPolicyV2",
            &described_v2,
            &["FirewallPolicyV2Response", "LastModifiedTime"],
        ),
        (
            "UpdateFirewallPolicyV2",
            &updated_v2,
            &["FirewallPolicyV2Response", "LastModifiedTime"],
        ),
        (
            "DeleteFirewallPolicyV2",
            &deleted_v2,
            &["FirewallPolicyV2Response", "LastModifiedTime"],
        ),
        (
            "CreateFirewallPolicy",
            &created_v1,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
        (
            "DescribeFirewallPolicy",
            &described_v1,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
        (
            "DeleteFirewallPolicy",
            &deleted_v1,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
        (
            "DescribeRuleGroup",
            &described_group,
            &["RuleGroupResponse", "LastModifiedTime"],
        ),
    ];

    for (case, body, path) in rows {
        let reported = number_at(case, body, path);
        assert_eq!(
            reported.fract(),
            0.0,
            "case {case:?}: expected whole epoch seconds at {path:?}, got {reported}"
        );
        assert!(
            reported > 0.0,
            "case {case:?}: expected the instant the record was stamped at {path:?}, got {reported}"
        );
    }
}

/// RULE: the delete of a Next Generation policy releases the policy's tags with
/// the resource it removes, so its response reports an EMPTY tag collection —
/// the member is a list with no entries, however many tags the policy held —
/// while the create still echoes the tags the request gave and the read that
/// follows projects the stored collection as a list.
///
/// The rows differ along the tag set the policy holds, which is what the rule
/// generalises over: none, one tag, and several.
#[tokio::test]
async fn a_next_generation_policy_delete_releases_the_policy_s_tags() {
    let harness = Harness::new();

    let rows: [(&str, &[(&str, &str)]); 3] = [
        ("untagged", &[]),
        ("one tag", &[("stage", "initial")]),
        (
            "several tags",
            &[("stage", "initial"), ("team", "net"), ("zone", "edge")],
        ),
    ];

    for (case, pairs) in rows {
        let name = format!("ng-delete-tags-{}", pairs.len());
        let requested: Vec<Value> = pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect();
        let mut request = json!({
            "FirewallPolicyV2Name": name,
            "FirewallPolicyV2": policy_document(),
        });
        if !requested.is_empty() {
            request["Tags"] = json!(requested);
        }

        let created = harness.ok("CreateFirewallPolicyV2", &request).await;
        let echoed = created["FirewallPolicyV2Response"].get("Tags");
        if requested.is_empty() {
            assert_eq!(
                echoed, None,
                "case {case:?}: expected the create to carry no Tags member, got {created:?}"
            );
        } else {
            assert_eq!(
                echoed,
                Some(&json!(requested)),
                "case {case:?}: expected the create to echo the request's Tags, got {created:?}"
            );
        }

        let described = harness
            .ok(
                "DescribeFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": name }),
            )
            .await;
        assert_eq!(
            described["FirewallPolicyV2Response"]["Tags"],
            json!(requested),
            "case {case:?}: expected the read to project the stored tags as a list, got \
             {described:?}"
        );

        let deleted = harness
            .ok(
                "DeleteFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": name }),
            )
            .await;
        assert_eq!(
            deleted["FirewallPolicyV2Response"]["Tags"],
            json!([]),
            "case {case:?}: expected the delete to report an empty tag list, got {deleted:?}"
        );
        // The delete still reports the policy it removed, so the empty list is
        // the tag collection of that policy and not an empty response.
        assert_eq!(
            deleted["FirewallPolicyV2Response"]["FirewallPolicyV2Name"],
            json!(name),
            "case {case:?}: expected the delete to report the removed policy, got {deleted:?}"
        );
    }
}
