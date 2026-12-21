// SPDX-License-Identifier: CC0-1.0

//! How AWS Batch words the refusal of a value outside the closed set an enum member
//! declares, for the members whose own sentence it states — end to end over the wire.
//!
//! Every case drives a real restJson1 request through the router the emulator mounts, so
//! what is asserted is the response a `batch` client branches on.
//!
//! The rule under test, asserted over a TABLE rather than one request: such a value is
//! refused with the modelled `ClientException` (HTTP 400) whose message is Batch's frontend
//! envelope (`Error executing request, Exception : <detail>, RequestId: <the refused call's
//! id>`) over the sentence the validator of THAT member words it with — the member named as
//! the API spells it, the value it rejected echoed where AWS echoes it, and for a device
//! permission the device that carried it named too — and the request is not applied.
//!
//! The rows vary what the rule generalises over: the member, the operation it arrives on
//! (each sentence is asserted on a call the issue did not cite as well as on the one it
//! did), the enum's size, the case of its values, whether the member is top-level, inside a
//! nested structure, inside a list, or inside a structure inside a list inside a list, and
//! — per row — the FORM of the rejected value. The members Batch words with its generic
//! sentence instead are the subject of `enum_membership_refusals`.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::shared_types;

use crate::job_lifecycle::{error_code, error_message, Batch};
use crate::refusal_contract::enveloped;
use crate::service_job_submission::{environment_and_queue, submitted};

/// Every value the enums under test declare, in the order the MODEL lists them — which is
/// the order the generated schema carries and therefore the order a refusal that lists the
/// set states them in. Source: `smithy_query(query="shape", shape="CRType,JQState,
/// QuotaShareState,QuotaShareResourceSharingStrategy,QuotaShareInSharePreemptionState,
/// ServiceEnvironmentState,ServiceEnvironmentType,DeviceCgroupPermission,ResourceType,
/// ServiceJobRetryAction,RetryAction",
/// model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json")`.
/// Each row below also checks its set against the generated `shared_types::*_VALUES`, so a
/// hand-written order cannot drift into a hand-written MEMBERSHIP.
const COMPUTE_RESOURCE_TYPES: &[&str] = &["EC2", "SPOT", "FARGATE", "FARGATE_SPOT", "ECS_MANAGED_INSTANCES"];
/// See [`COMPUTE_RESOURCE_TYPES`] for the source of every set here.
const JOB_QUEUE_STATES: &[&str] = &["ENABLED", "DISABLED"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const QUOTA_SHARE_STATES: &[&str] = &["ENABLED", "DISABLED"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const RESOURCE_SHARING_STRATEGIES: &[&str] = &["RESERVE", "LEND", "LEND_AND_BORROW"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const IN_SHARE_PREEMPTION_STATES: &[&str] = &["ENABLED", "DISABLED"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const SERVICE_ENVIRONMENT_STATES: &[&str] = &["ENABLED", "DISABLED"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const SERVICE_ENVIRONMENT_TYPES: &[&str] = &["SAGEMAKER_TRAINING"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const DEVICE_PERMISSIONS: &[&str] = &["READ", "WRITE", "MKNOD"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const RESOURCE_TYPES: &[&str] = &["GPU", "VCPU", "MEMORY"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const SERVICE_JOB_RETRY_ACTIONS: &[&str] = &["RETRY", "EXIT"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const JOB_RETRY_ACTIONS: &[&str] = &["RETRY", "EXIT"];
/// See [`COMPUTE_RESOURCE_TYPES`].
const ALLOCATION_STRATEGIES: &[&str] = &[
    "BEST_FIT",
    "BEST_FIT_PROGRESSIVE",
    "BEST_FIT_PROGRESSIVE_ORDERED",
    "SPOT_CAPACITY_OPTIMIZED",
    "SPOT_PRICE_CAPACITY_OPTIMIZED",
    "SPOT_CAPACITY_OPTIMIZED_PRIORITIZED",
];
/// See [`COMPUTE_RESOURCE_TYPES`].
const SECCOMP_PROFILE_TYPES: &[&str] = &["RuntimeDefault", "Localhost", "Unconfined"];

/// The `hostPath` of the device a refused permission is asserted against, and of the one
/// beside it, so a refusal that names the wrong device is caught.
const REFUSED_DEVICE: &str = "/dev/fuse";
/// The device that carries no refused permission (see [`REFUSED_DEVICE`]).
const OTHER_DEVICE: &str = "/dev/null";

/// One enum member of this service whose refusal AWS words itself: the call it arrives on,
/// how a request whose ONLY defect is `value` on that member is built, the sentence the
/// refusal states, and the value set the model declares for it.
struct WordedMember {
    /// What this row varies; named in every assertion.
    label: &'static str,
    uri: &'static str,
    /// A request whose only defect is `value` on the member under test: every other member
    /// it carries is one the service admits, so the refusal can only be this one.
    body: fn(&str) -> Value,
    /// The sentence AWS states for that member, as a function of the value it rejected.
    detail: fn(&str) -> String,
    /// The set the model declares, in the order it declares it.
    allowed: &'static [&'static str],
    /// The same set as the generated types carry it (`shared_types::*_VALUES`, sorted),
    /// which is what `allowed` is checked against.
    declared: &'static [&'static str],
    /// Whether this service's frontend reads the member in ANY CASE, which AWS is recorded
    /// doing for a device's cgroup permissions and for a retry condition's action ("the
    /// values aren't case sensitive"): a declared value in another case is then ACCEPTED, so
    /// it is no row of a refusal table (`device_permission_case` and
    /// `enum_value_refusal_wording`'s own canonical-case suite assert that acceptance).
    reads_any_case: bool,
}

/// A `resourceRequirements` list whose first entry carries `value` as its type.
fn resource_requirements(value: &str) -> Value {
    json!([
        {"type": value, "value": "1"},
        {"type": "MEMORY", "value": "512"},
    ])
}

/// Two devices, the second of which carries `value` beside a declared permission.
fn devices(value: &str) -> Value {
    json!([
        {"hostPath": OTHER_DEVICE, "containerPath": OTHER_DEVICE, "permissions": ["READ"]},
        {
            "hostPath": REFUSED_DEVICE,
            "containerPath": REFUSED_DEVICE,
            "permissions": ["READ", value],
        },
    ])
}

/// Every member and operation the rule covers, each on a request that needs no stored
/// resource to reach: the refusal is raised before anything the request names is resolved.
fn worded_members() -> Vec<WordedMember> {
    vec![
        WordedMember {
            label: "CreateComputeEnvironment computeResources.type",
            reads_any_case: false,
            uri: "/v1/createcomputeenvironment",
            body: |value| {
                json!({
                    "computeEnvironmentName": "ce-worded",
                    "type": "MANAGED",
                    "state": "ENABLED",
                    "computeResources": {
                        "type": value,
                        "maxvCpus": 1,
                        "subnets": ["subnet-worded"],
                        "securityGroupIds": ["sg-worded"],
                    },
                })
            },
            detail: |value| format!("Invalid compute resource type {value}."),
            allowed: COMPUTE_RESOURCE_TYPES,
            declared: shared_types::C_R_TYPE_VALUES,
        },
        WordedMember {
            label: "UpdateComputeEnvironment computeResources.type",
            reads_any_case: false,
            uri: "/v1/updatecomputeenvironment",
            body: |value| {
                json!({
                    "computeEnvironment": "ce-worded",
                    "computeResources": {"type": value, "maxvCpus": 2},
                })
            },
            detail: |value| format!("Invalid compute resource type {value}."),
            allowed: COMPUTE_RESOURCE_TYPES,
            declared: shared_types::C_R_TYPE_VALUES,
        },
        WordedMember {
            label: "CreateJobQueue state",
            reads_any_case: false,
            uri: "/v1/createjobqueue",
            body: |value| {
                json!({
                    "jobQueueName": "jq-worded",
                    "priority": 1,
                    "state": value,
                    "computeEnvironmentOrder": [
                        {"order": 1, "computeEnvironment": "ce-worded"},
                    ],
                })
            },
            detail: |value| {
                format!("Invalid job queue state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: JOB_QUEUE_STATES,
            declared: shared_types::J_Q_STATE_VALUES,
        },
        WordedMember {
            label: "UpdateJobQueue state",
            reads_any_case: false,
            uri: "/v1/updatejobqueue",
            body: |value| json!({"jobQueue": "jq-worded", "state": value}),
            detail: |value| {
                format!("Invalid job queue state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: JOB_QUEUE_STATES,
            declared: shared_types::J_Q_STATE_VALUES,
        },
        WordedMember {
            label: "CreateQuotaShare state",
            reads_any_case: false,
            uri: "/v1/createquotashare",
            body: |value| {
                json!({
                    "quotaShareName": "qs-worded",
                    "jobQueue": "jq-worded",
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "ml.m5.large"}],
                    "resourceSharingConfiguration": {"strategy": "RESERVE"},
                    "preemptionConfiguration": {"inSharePreemption": "ENABLED"},
                    "state": value,
                })
            },
            detail: |value| {
                format!("Invalid state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: QUOTA_SHARE_STATES,
            declared: shared_types::QUOTA_SHARE_STATE_VALUES,
        },
        WordedMember {
            label: "UpdateQuotaShare state",
            reads_any_case: false,
            uri: "/v1/updatequotashare",
            body: |value| json!({"quotaShareArn": "qs-worded", "state": value}),
            detail: |value| {
                format!("Invalid state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: QUOTA_SHARE_STATES,
            declared: shared_types::QUOTA_SHARE_STATE_VALUES,
        },
        WordedMember {
            label: "CreateQuotaShare resourceSharingConfiguration.strategy",
            reads_any_case: false,
            uri: "/v1/createquotashare",
            body: |value| {
                json!({
                    "quotaShareName": "qs-worded",
                    "jobQueue": "jq-worded",
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "ml.m5.large"}],
                    "resourceSharingConfiguration": {"strategy": value},
                    "preemptionConfiguration": {"inSharePreemption": "ENABLED"},
                })
            },
            detail: |value| {
                format!(
                    "Invalid strategy {value}. Valid strategies are [RESERVE, LEND, \
                     LEND_AND_BORROW]."
                )
            },
            allowed: RESOURCE_SHARING_STRATEGIES,
            declared: shared_types::QUOTA_SHARE_RESOURCE_SHARING_STRATEGY_VALUES,
        },
        WordedMember {
            label: "UpdateQuotaShare resourceSharingConfiguration.strategy",
            reads_any_case: false,
            uri: "/v1/updatequotashare",
            body: |value| {
                json!({
                    "quotaShareArn": "qs-worded",
                    "resourceSharingConfiguration": {"strategy": value},
                })
            },
            detail: |value| {
                format!(
                    "Invalid strategy {value}. Valid strategies are [RESERVE, LEND, \
                     LEND_AND_BORROW]."
                )
            },
            allowed: RESOURCE_SHARING_STRATEGIES,
            declared: shared_types::QUOTA_SHARE_RESOURCE_SHARING_STRATEGY_VALUES,
        },
        WordedMember {
            label: "CreateQuotaShare preemptionConfiguration.inSharePreemption",
            reads_any_case: false,
            uri: "/v1/createquotashare",
            body: |value| {
                json!({
                    "quotaShareName": "qs-worded",
                    "jobQueue": "jq-worded",
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "ml.m5.large"}],
                    "resourceSharingConfiguration": {"strategy": "RESERVE"},
                    "preemptionConfiguration": {"inSharePreemption": value},
                })
            },
            detail: |value| {
                format!(
                    "Invalid inSharePreemption state {value}. Valid inSharePreemption states \
                     are [ENABLED, DISABLED]."
                )
            },
            allowed: IN_SHARE_PREEMPTION_STATES,
            declared: shared_types::QUOTA_SHARE_IN_SHARE_PREEMPTION_STATE_VALUES,
        },
        WordedMember {
            label: "CreateServiceEnvironment state",
            reads_any_case: false,
            uri: "/v1/createserviceenvironment",
            body: |value| {
                json!({
                    "serviceEnvironmentName": "se-worded",
                    "serviceEnvironmentType": "SAGEMAKER_TRAINING",
                    "state": value,
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                })
            },
            detail: |value| {
                format!("Invalid state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: SERVICE_ENVIRONMENT_STATES,
            declared: shared_types::SERVICE_ENVIRONMENT_STATE_VALUES,
        },
        WordedMember {
            label: "UpdateServiceEnvironment state",
            reads_any_case: false,
            uri: "/v1/updateserviceenvironment",
            body: |value| json!({"serviceEnvironment": "se-worded", "state": value}),
            detail: |value| {
                format!("Invalid state {value}. Valid states are [ENABLED, DISABLED].")
            },
            allowed: SERVICE_ENVIRONMENT_STATES,
            declared: shared_types::SERVICE_ENVIRONMENT_STATE_VALUES,
        },
        WordedMember {
            label: "CreateServiceEnvironment serviceEnvironmentType",
            reads_any_case: false,
            uri: "/v1/createserviceenvironment",
            body: |value| {
                json!({
                    "serviceEnvironmentName": "se-worded",
                    "serviceEnvironmentType": value,
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                })
            },
            detail: |value| {
                format!(
                    "Invalid service environment type {value}. Valid service environment types \
                     are [\"SAGEMAKER_TRAINING\"]."
                )
            },
            allowed: SERVICE_ENVIRONMENT_TYPES,
            declared: shared_types::SERVICE_ENVIRONMENT_TYPE_VALUES,
        },
        WordedMember {
            label: "RegisterJobDefinition containerProperties.linuxParameters.devices \
                    permissions",
            reads_any_case: true,
            uri: "/v1/registerjobdefinition",
            body: |value| {
                json!({
                    "jobDefinitionName": "jd-worded",
                    "type": "container",
                    "containerProperties": {
                        "image": "busybox",
                        "command": ["true"],
                        "resourceRequirements": [
                            {"type": "VCPU", "value": "1"},
                            {"type": "MEMORY", "value": "512"},
                        ],
                        "linuxParameters": {"devices": devices(value)},
                    },
                })
            },
            detail: |value| format!("Invalid permission: {value} for device {REFUSED_DEVICE}"),
            allowed: DEVICE_PERMISSIONS,
            declared: shared_types::DEVICE_CGROUP_PERMISSION_VALUES,
        },
        WordedMember {
            label: "RegisterJobDefinition containerProperties.resourceRequirements type",
            reads_any_case: false,
            uri: "/v1/registerjobdefinition",
            body: |value| {
                json!({
                    "jobDefinitionName": "jd-worded",
                    "type": "container",
                    "containerProperties": {
                        "image": "busybox",
                        "command": ["true"],
                        "resourceRequirements": resource_requirements(value),
                    },
                })
            },
            detail: |value| format!("{value} is not a supported type for resourceRequirement."),
            allowed: RESOURCE_TYPES,
            declared: shared_types::RESOURCE_TYPE_VALUES,
        },
        WordedMember {
            label: "RegisterJobDefinition a node range's container resourceRequirements type",
            reads_any_case: false,
            uri: "/v1/registerjobdefinition",
            body: |value| {
                json!({
                    "jobDefinitionName": "jd-worded-multinode",
                    "type": "multinode",
                    "nodeProperties": {
                        "numNodes": 2,
                        "mainNode": 0,
                        "nodeRangeProperties": [{
                            "targetNodes": "0:1",
                            "container": {
                                "image": "busybox",
                                "command": ["true"],
                                "resourceRequirements": resource_requirements(value),
                            },
                        }],
                    },
                })
            },
            detail: |value| format!("{value} is not a supported type for resourceRequirement."),
            allowed: RESOURCE_TYPES,
            declared: shared_types::RESOURCE_TYPE_VALUES,
        },
        WordedMember {
            label: "SubmitJob containerOverrides.resourceRequirements type",
            reads_any_case: false,
            uri: "/v1/submitjob",
            body: |value| {
                json!({
                    "jobName": "j-worded",
                    "jobQueue": "jq-worded",
                    "jobDefinition": "jd-worded",
                    "containerOverrides": {"resourceRequirements": resource_requirements(value)},
                })
            },
            detail: |value| format!("{value} is not a supported type for resourceRequirement."),
            allowed: RESOURCE_TYPES,
            declared: shared_types::RESOURCE_TYPE_VALUES,
        },
        WordedMember {
            label: "SubmitServiceJob retryStrategy.evaluateOnExit action",
            reads_any_case: true,
            uri: "/v1/submitservicejob",
            body: |value| {
                json!({
                    "jobName": "sj-worded",
                    "jobQueue": "jq-worded",
                    "serviceJobType": "SAGEMAKER_TRAINING",
                    "serviceRequestPayload": "{\"TrainingJobName\":\"sj-worded\"}",
                    "retryStrategy": {
                        "attempts": 2,
                        "evaluateOnExit": [
                            {"action": value, "onStatusReason": "AlgorithmError*"},
                        ],
                    },
                })
            },
            detail: |_value| "EvaluateOnExit action must be from [exit, retry].".to_string(),
            allowed: SERVICE_JOB_RETRY_ACTIONS,
            declared: shared_types::SERVICE_JOB_RETRY_ACTION_VALUES,
        },
        WordedMember {
            label: "SubmitJob retryStrategy.evaluateOnExit action",
            reads_any_case: true,
            uri: "/v1/submitjob",
            body: |value| {
                json!({
                    "jobName": "j-worded",
                    "jobQueue": "jq-worded",
                    "jobDefinition": "jd-worded",
                    "retryStrategy": {
                        "attempts": 2,
                        "evaluateOnExit": [{"action": value, "onExitCode": "1"}],
                    },
                })
            },
            detail: |_value| "EvaluateOnExit action must be from [exit, retry].".to_string(),
            allowed: JOB_RETRY_ACTIONS,
            declared: shared_types::RETRY_ACTION_VALUES,
        },
        WordedMember {
            label: "CreateComputeEnvironment computeResources.allocationStrategy",
            reads_any_case: false,
            uri: "/v1/createcomputeenvironment",
            body: |value| {
                json!({
                    "computeEnvironmentName": "ce-strategy",
                    "type": "MANAGED",
                    "state": "ENABLED",
                    "computeResources": {
                        "type": "EC2",
                        "allocationStrategy": value,
                        "maxvCpus": 1,
                        "subnets": ["subnet-worded"],
                        "securityGroupIds": ["sg-worded"],
                    },
                })
            },
            // The sentence names the compute-resource TYPE the request stated beside the
            // strategy it rejected, which is the sibling member of the refused one.
            detail: |value| {
                format!("Invalid compute resource allocation strategy {value} for type EC2.")
            },
            allowed: ALLOCATION_STRATEGIES,
            declared: shared_types::C_R_ALLOCATION_STRATEGY_VALUES,
        },
        WordedMember {
            label: "RegisterJobDefinition eksProperties securityContext.seccompProfile type",
            reads_any_case: false,
            uri: "/v1/registerjobdefinition",
            body: |value| {
                json!({
                    "jobDefinitionName": "jd-seccomp",
                    "type": "container",
                    "eksProperties": {
                        "podProperties": {
                            "containers": [{
                                "image": "public.ecr.aws/amazonlinux/amazonlinux:2",
                                "securityContext": {
                                    "seccompProfile": {"type": value},
                                },
                            }],
                        },
                    },
                })
            },
            detail: |_value| "Unsupported seccomp profile type.".to_string(),
            allowed: SECCOMP_PROFILE_TYPES,
            declared: shared_types::EKS_SECCOMP_PROFILE_TYPE_VALUES,
        },
    ]
}

/// `value` with its case flipped, which for every enum in this model is a value the set does
/// NOT hold: each one declares its values in a single case.
fn other_case(value: &str) -> String {
    if value.chars().any(char::is_lowercase) {
        return value.to_uppercase();
    }
    value.to_lowercase()
}

/// The FORMS a rejected value takes, per row: a value no enum of this service holds (the
/// recorded one), a declared value in the other case, a declared value with a suffix, and a
/// long value.
///
/// The other-case form is a refusal only for a member this service's frontend does NOT read
/// in any case (`WordedMember::reads_any_case`).
fn rejected_values(allowed: &[&str]) -> Vec<(String, String)> {
    let first = allowed.first().copied().unwrap_or_default();
    vec![
        ("a value no enum declares".to_string(), "STRICT".to_string()),
        (
            "a declared value in the other case".to_string(),
            other_case(first),
        ),
        (
            "a declared value with a suffix".to_string(),
            format!("{first}_EXTRA"),
        ),
        ("a long value".to_string(), "X".repeat(64)),
    ]
}

/// RULE: a value outside the closed set its member's enum declares is refused 400 /
/// `ClientException`, with Batch's frontend envelope over the sentence the validator of THAT
/// member words it with — the member as the API spells it and the rejected value echoed
/// where AWS echoes it — and never with the generic "must be one of" sentence.
#[tokio::test]
async fn each_worded_member_is_refused_in_its_own_sentence() {
    let batch = Batch::new();

    for member in worded_members() {
        // The hand-written order is checked against the model-derived value set, so only
        // the ORDER is this file's and never the membership.
        let mut sorted = member.allowed.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            member.declared.to_vec(),
            "case {}: the row's set must be the one the model declares",
            member.label
        );

        for (form, value) in rejected_values(member.allowed) {
            if member.reads_any_case
                && member
                    .allowed
                    .first()
                    .is_some_and(|first| value.eq_ignore_ascii_case(first))
            {
                // A declared value in another case is one this member ADMITS, so it is not a
                // refusal to word.
                continue;
            }
            let case = format!("{} with {form}", member.label);
            let (status, refused) = batch.call(member.uri, (member.body)(&value)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the modelled ClientException 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ClientException",
                "case {case}: expected the modelled ClientException, got {refused}"
            );

            let message = error_message(&refused);
            let (stated, _request_id) = enveloped(&case, &message);
            assert_eq!(
                stated,
                (member.detail)(&value),
                "case {case}: expected the sentence AWS words this member with, got {message:?}"
            );
            assert!(
                !message.contains("must be one of"),
                "case {case}: expected this member's own sentence, not the generic one, got \
                 {message:?}"
            );
            assert!(
                !message.contains("failed to satisfy constraint"),
                "case {case}: expected Batch's own sentence, not the generic constraint \
                 rendering, got {message:?}"
            );
        }
    }
}

/// RULE (the device a permission refusal names): the refusal names the `hostPath` of the
/// device whose own entry carried the rejected permission — not the device beside it — for a
/// permission at any position of any device in the list.
#[tokio::test]
async fn a_refused_device_permission_names_its_own_device() {
    let batch = Batch::new();

    for (case, devices, expected) in [
        (
            "the second device's second permission",
            json!([
                {"hostPath": OTHER_DEVICE, "permissions": ["READ"]},
                {"hostPath": REFUSED_DEVICE, "permissions": ["WRITE", "EXECUTE"]},
            ]),
            format!("Invalid permission: EXECUTE for device {REFUSED_DEVICE}"),
        ),
        (
            "the first device's first permission",
            json!([
                {"hostPath": REFUSED_DEVICE, "permissions": ["EXECUTE", "READ"]},
                {"hostPath": OTHER_DEVICE, "permissions": ["MKNOD"]},
            ]),
            format!("Invalid permission: EXECUTE for device {REFUSED_DEVICE}"),
        ),
        (
            "the only device, whose host path is a long one",
            json!([{
                "hostPath": "/dev/by-path/pci-0000:00:1f.2-ata-1-part3",
                "permissions": ["EXECUTE"],
            }]),
            "Invalid permission: EXECUTE for device \
             /dev/by-path/pci-0000:00:1f.2-ata-1-part3"
                .to_string(),
        ),
    ] {
        let (status, refused) = batch
            .call(
                "/v1/registerjobdefinition",
                json!({
                    "jobDefinitionName": "jd-devices",
                    "type": "container",
                    "containerProperties": {
                        "image": "busybox",
                        "command": ["true"],
                        "linuxParameters": {"devices": devices},
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        let message = error_message(&refused);
        let (stated, _request_id) = enveloped(case, &message);
        assert_eq!(
            stated, expected,
            "case {case}: expected the device that carried the permission named, got {message:?}"
        );
    }
}

/// RULE (the refusal is not applied, and every declared value still is): a refused create
/// stores nothing, while each value the model declares for the same member is accepted and
/// reads back unchanged.
#[tokio::test]
async fn a_refused_value_stores_nothing_and_every_declared_one_is_accepted() {
    let batch = Batch::new();

    // The refusals: neither the bad type nor the bad state creates a service environment.
    for (case, body) in [
        (
            "a serviceEnvironmentType no enum declares",
            json!({
                "serviceEnvironmentName": "se-refused",
                "serviceEnvironmentType": "SAGEMAKER_INFERENCE",
                "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
            }),
        ),
        (
            "a state no enum declares",
            json!({
                "serviceEnvironmentName": "se-refused",
                "serviceEnvironmentType": "SAGEMAKER_TRAINING",
                "state": "PAUSED",
                "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
            }),
        ),
    ] {
        let (status, refused) = batch.call("/v1/createserviceenvironment", body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        let described = batch
            .ok(
                "/v1/describeserviceenvironments",
                json!({"serviceEnvironments": ["se-refused"]}),
            )
            .await;
        let found = described["serviceEnvironments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            found.is_empty(),
            "case {case}: a refused create must store nothing, got {found:?}"
        );
    }

    // The positive control, for the state a CREATE may carry: it is accepted and reads back
    // exactly as it was stored. The other value `ServiceEnvironmentState` declares is not a
    // create-time value at all — a service environment is created ENABLED and moved to
    // DISABLED by `UpdateServiceEnvironment` (`service_environment` asserts that move) — so
    // it is a control of that operation rather than of this one.
    for state in SERVICE_ENVIRONMENT_STATES
        .iter()
        .filter(|state| **state == "ENABLED")
    {
        let name = format!("se-{}", state.to_lowercase());
        let created = batch
            .ok(
                "/v1/createserviceenvironment",
                json!({
                    "serviceEnvironmentName": &name,
                    "serviceEnvironmentType": "SAGEMAKER_TRAINING",
                    "state": state,
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                }),
            )
            .await;
        assert_eq!(
            created["serviceEnvironmentName"],
            json!(&name),
            "case {state}: expected the created environment named back, got {created}"
        );
        let described = batch
            .ok(
                "/v1/describeserviceenvironments",
                json!({"serviceEnvironments": [&name]}),
            )
            .await;
        assert_eq!(
            described["serviceEnvironments"][0]["state"],
            json!(state),
            "case {state}: expected the stored state read back, got {described}"
        );
    }

    // The same control for the members nested in a job definition: every declared device
    // permission and every declared resource type registers.
    let registered = batch
        .ok(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": "jd-declared",
                "type": "container",
                "containerProperties": {
                    "image": "busybox",
                    "command": ["true"],
                    "resourceRequirements": RESOURCE_TYPES
                        .iter()
                        .map(|resource| json!({"type": resource, "value": "1"}))
                        .collect::<Vec<Value>>(),
                    "linuxParameters": {
                        "devices": [{"hostPath": REFUSED_DEVICE, "permissions": DEVICE_PERMISSIONS}],
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        registered["jobDefinitionName"],
        json!("jd-declared"),
        "case every declared permission and resource type: expected the definition registered, \
         got {registered}"
    );
    let described = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitionName": "jd-declared"}),
        )
        .await;
    let definition = described["jobDefinitions"][0].clone();
    assert_eq!(
        definition["containerProperties"]["linuxParameters"]["devices"][0]["permissions"],
        json!(DEVICE_PERMISSIONS),
        "case every declared permission: expected the stored permissions read back, got \
         {definition}"
    );
    let stored_types: Vec<String> = definition["containerProperties"]["resourceRequirements"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|requirement| requirement["type"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        stored_types,
        RESOURCE_TYPES
            .iter()
            .map(|resource| (*resource).to_string())
            .collect::<Vec<String>>(),
        "case every declared resource type: expected the stored requirements read back, got \
         {definition}"
    );
}

/// RULE (the canonical case of an accepted action): a service job's `evaluateOnExit` action
/// is held and reported in the LOWER CASE this API publishes for it, whatever case the
/// submit sent — the same case the refusal of an action outside the set lists.
#[tokio::test]
async fn an_accepted_retry_action_reads_back_in_the_canonical_case() {
    let batch = Batch::new();
    let (queue, _queue_arn) = environment_and_queue(&batch).await;

    for action in SERVICE_JOB_RETRY_ACTIONS {
        let case = format!("an accepted action {action}");
        let job_name = format!("sj-{}", action.to_lowercase());
        let submitted_job = submitted(
            &batch,
            &case,
            json!({
                "jobName": &job_name,
                "jobQueue": &queue,
                "serviceJobType": "SAGEMAKER_TRAINING",
                "serviceRequestPayload": "{\"TrainingJobName\":\"sj-canonical\"}",
                "retryStrategy": {
                    "attempts": 2,
                    "evaluateOnExit": [
                        {"action": action, "onStatusReason": "AlgorithmError*"},
                    ],
                },
            }),
        )
        .await;
        let job_id = submitted_job["jobId"].as_str().unwrap_or_default().to_string();

        let described = batch
            .ok("/v1/describeservicejob", json!({"jobId": &job_id}))
            .await;
        assert_eq!(
            described["retryStrategy"]["evaluateOnExit"],
            json!([{"action": action.to_lowercase(), "onStatusReason": "AlgorithmError*"}]),
            "case {case}: expected the action reported in the canonical case, got {described}"
        );
        assert_eq!(
            described["retryStrategy"]["attempts"],
            json!(2),
            "case {case}: expected the attempts stored unchanged, got {described}"
        );
    }
}

#[tokio::test]
async fn each_worded_refusal_names_its_own_request() {
    let batch = Batch::new();

    for member in worded_members() {
        let case = member.label;
        let body = (member.body)("STRICT");
        let (_, first) = batch.call(member.uri, body.clone()).await;
        let (_, second) = batch.call(member.uri, body).await;
        let (_, first_id) = enveloped(case, &error_message(&first));
        let (_, second_id) = enveloped(case, &error_message(&second));
        assert_ne!(
            first_id, second_id,
            "case {case}: two refusals must name two different requests, got {first_id:?} twice"
        );
    }
}
