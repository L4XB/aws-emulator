// SPDX-License-Identifier: CC0-1.0

//! `StartRemediationExecution`: a resource key identifies ONE resource.
//!
//! The rule pinned here: `ResourceKey` names one resource by its type and its id ("the
//! details that identify a resource within Config, including the resource type and
//! resource ID", `smithy_query(query="shape",shape="ResourceKey")`), so a request that
//! names the same resource several times asks for ONE remediation of it — the execution is
//! started once, and the per-resource outcome `FailedItems` reports names that resource
//! once however many keys of the request carried it, under the first key that named it.
//! A key naming a resource no other key names is untouched by that.
//!
//! The table spans what the rule generalises over: how many times one resource is repeated
//! (twice, three times), whether the repeats are adjacent or separated by another key,
//! whether the repeated resource is one the rule found non-compliant (so its remediation
//! starts) or not (so it is reported back), and how many distinct resources the request
//! names beside it.
//!
//! Every case drives the emulator the way a client does, through the same
//! `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, with_verdicts, Emulator};

/// The verdict a rule has to hold about a resource before there is anything to remediate,
/// from `smithy_query(query="shape", shape="ComplianceType")`.
const NON_COMPLIANT: &str = "NON_COMPLIANT";

/// The remediation target a configuration names: an SSM automation document, the only
/// published `RemediationTargetType`
/// (`smithy_query(query="shape", shape="RemediationTargetType")`).
const TARGET_TYPE: &str = "SSM_DOCUMENT";
/// See [`TARGET_TYPE`].
const TARGET_ID: &str = "AWS-EnableS3BucketVersioning";

/// The `Parameters` key carrying the role a remediation runs as, which
/// `PutRemediationConfigurations` requires.
const AUTOMATION_ASSUME_ROLE: &str = "AutomationAssumeRole";
/// A role ARN a remediation hands to SSM; its value is only ever read back.
const AUTOMATION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/config-remediation";

/// Resource types a key names, from `smithy_query(query="shape", shape="ResourceType")`.
const S3_BUCKET: &str = "AWS::S3::Bucket";
/// See [`S3_BUCKET`].
const EC2_VOLUME: &str = "AWS::EC2::Volume";

/// A key, spelled the way the table wants it.
fn key(resource_type: &str, resource_id: &str) -> (String, String) {
    (resource_type.to_string(), resource_id.to_string())
}

/// An emulator holding the rule `name` with a remediation configuration attached, which is
/// what makes a `StartRemediationExecution` for it acceptable at all.
async fn emulator_with_remediated_rule(name: &str) -> Emulator {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    emulator.ok("PutConfigRule", &managed_rule(name)).await;
    emulator
        .ok(
            "PutRemediationConfigurations",
            &json!({
                "RemediationConfigurations": [{
                    "ConfigRuleName": name,
                    "TargetType": TARGET_TYPE,
                    "TargetId": TARGET_ID,
                    "Parameters": {
                        AUTOMATION_ASSUME_ROLE: {
                            "StaticValue": { "Values": [AUTOMATION_ROLE_ARN] },
                        },
                    },
                }],
            }),
        )
        .await;
    emulator
}

/// The `StartRemediationExecution` body for `name` over `keys`.
fn start(name: &str, keys: &[(String, String)]) -> Value {
    json!({
        "ConfigRuleName": name,
        "ResourceKeys": keys
            .iter()
            .map(|(resource_type, resource_id)| json!({
                "resourceType": resource_type,
                "resourceId": resource_id,
            }))
            .collect::<Vec<Value>>(),
    })
}

/// The `(resourceType, resourceId)` pairs a response reports as failed, in the order it
/// reported them.
fn failed_pairs(case: &str, answered: &Value) -> Vec<(String, String)> {
    answered
        .get("FailedItems")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected FailedItems to be reported, got {answered}")
        })
        .iter()
        .map(|reported| {
            key(
                reported["resourceType"].as_str().unwrap_or_default(),
                reported["resourceId"].as_str().unwrap_or_default(),
            )
        })
        .collect()
}

/// One row: the keys the request carries, which resources the rule found non-compliant,
/// and the failed items the response must report.
struct RepeatedKeyCase {
    case: &'static str,
    keys: Vec<(String, String)>,
    found: Vec<(String, String)>,
    reported: Vec<(String, String)>,
}

#[tokio::test]
async fn a_repeated_resource_key_is_one_resource() {
    let bucket = key(S3_BUCKET, "config-bucket");
    let volume = key(EC2_VOLUME, "vol-0001");
    let other_bucket = key(S3_BUCKET, "logs-bucket");

    let cases: Vec<RepeatedKeyCase> = vec![
        RepeatedKeyCase {
            case: "the same startable resource named twice, adjacent",
            keys: vec![bucket.clone(), bucket.clone()],
            found: vec![bucket.clone()],
            reported: Vec::new(),
        },
        RepeatedKeyCase {
            case: "the same unstartable resource named twice, adjacent",
            keys: vec![bucket.clone(), bucket.clone()],
            found: Vec::new(),
            reported: vec![bucket.clone()],
        },
        RepeatedKeyCase {
            case: "the same resource named three times",
            keys: vec![bucket.clone(), bucket.clone(), bucket.clone()],
            found: Vec::new(),
            reported: vec![bucket.clone()],
        },
        RepeatedKeyCase {
            case: "a repeat separated by another resource",
            keys: vec![bucket.clone(), volume.clone(), bucket.clone()],
            found: vec![volume.clone()],
            reported: vec![bucket.clone()],
        },
        RepeatedKeyCase {
            case: "two resources of one type, one of them repeated",
            keys: vec![
                bucket.clone(),
                other_bucket.clone(),
                other_bucket.clone(),
                bucket.clone(),
            ],
            found: vec![bucket.clone()],
            reported: vec![other_bucket.clone()],
        },
        RepeatedKeyCase {
            case: "no repeat at all, every resource startable",
            keys: vec![bucket.clone(), volume.clone()],
            found: vec![bucket.clone(), volume.clone()],
            reported: Vec::new(),
        },
        RepeatedKeyCase {
            case: "no repeat at all, one resource unstartable",
            keys: vec![bucket.clone(), volume.clone()],
            found: vec![volume.clone()],
            reported: vec![bucket.clone()],
        },
    ];

    for RepeatedKeyCase {
        case,
        keys,
        found,
        reported,
    } in cases
    {
        let name = "repeated-key-rule";
        let emulator = emulator_with_remediated_rule(name).await;
        with_verdicts(&emulator, name, NON_COMPLIANT, &found);

        let answered = emulator
            .ok("StartRemediationExecution", &start(name, &keys))
            .await;

        let failed = failed_pairs(case, &answered);
        assert_eq!(
            failed, reported,
            "case {case:?}: expected FailedItems to report exactly {reported:?}, got {failed:?} \
             in {answered}"
        );

        // What the report says is what the service did: one execution per DISTINCT
        // resource that was not reported back, however many keys named it.
        let mut distinct: Vec<(String, String)> = keys.clone();
        distinct.dedup_by(|a, b| a == b);
        distinct.sort();
        distinct.dedup();
        let statuses = emulator
            .ok(
                "DescribeRemediationExecutionStatus",
                &json!({ "ConfigRuleName": name }),
            )
            .await;
        let started = statuses["RemediationExecutionStatuses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected statuses, got {statuses}"))
            .len();
        let expected_started = distinct.len() - reported.len();
        assert_eq!(
            started, expected_started,
            "case {case:?}: expected {expected_started} execution(s) invoked, got {started} in \
             {statuses}"
        );
    }
}
