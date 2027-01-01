// SPDX-License-Identifier: CC0-1.0

//! The CUSTOM AMI a launch names, and what a request may ask for given the SECURITY
//! CONFIGURATION its cluster carries — end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends.
//!
//! THE RULES:
//!
//! * a custom AMI is named for the cluster (`RunJobFlow$CustomAmiId`), for one instance group
//!   (`InstanceGroupConfig$CustomAmiId`) or for one instance type of a fleet
//!   (`InstanceTypeConfig$CustomAmiId`) — all three against `XmlStringMaxLen256`, `@length
//!   {min: 0, max: 256}` — so every value a launch names is judged at the position it was
//!   carried on: the bound applies PER ENTRY and is stated at that entry's own request path,
//!   and a value the bound admits then has to be an AMI id;
//! * the repo-upgrade option is an option OF a custom AMI ("applies only when `CustomAmiID`
//!   is used", `RunJobFlow$RepoUpgradeOnBoot`, Amazon EMR API Reference), so a launch naming
//!   it while naming no custom AMI is refused — and, being a rule about the REQUEST, it is
//!   answered before the launch-wide `StepConcurrencyLevel` band;
//! * Kerberos attributes are "attributes for Kerberos configuration when Kerberos
//!   authentication is enabled using a security configuration"
//!   (`RunJobFlow$KerberosAttributes` doc): the attributes and a security configuration
//!   carrying a `KerberosConfiguration` are a pair, and a launch bringing one half without
//!   the other launches no cluster;
//! * a step's runtime role ("the Amazon Resource Name (ARN) of the runtime role for a step on
//!   the cluster", `AddJobFlowSteps$ExecutionRoleArn` doc) is the identity a step runs under
//!   on a cluster whose security configuration ENABLES runtime roles, so a submission naming
//!   one to a cluster that enables none queues no step.
//!
//! Each refusal is HTTP 400 `ValidationException` carrying Amazon EMR's own sentence —
//! recorded behavior, since `RunJobFlow` and `AddJobFlowSteps` model only
//! `InternalServerError` — and every sentence is written out here rather than read off the
//! implementation.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{
    assert_refused, at, await_cluster_state, kept_alive_request, step_config, Emr,
    INSTANCE_PROFILE, SERVICE_ROLE,
};
use crate::refusal_messages::message;

/// The release every launch below names: one the catalog offers.
const RELEASE: &str = "emr-6.15.0";

/// An Amazon EC2 image id of the seventeen-character form, and one of the eight-character
/// form: the two widths Amazon EC2 issues resource ids at (Amazon EC2 User Guide, "Resource
/// IDs").
const GOOD_AMI: &str = "ami-0123456789abcdef0";
const GOOD_SHORT_AMI: &str = "ami-12345678";

/// The sentence a launch naming the repo-upgrade option without a custom AMI is refused with:
/// wholly fixed.
const REPO_UPGRADE_SENTENCE: &str = "Using repo upgrade on boot option requires custom AMI.";

/// The sentence a launch-wide `StepConcurrencyLevel` outside the documented band is refused
/// with — the rule the custom-AMI rules are answered BEFORE.
const STEP_CONCURRENCY_SENTENCE: &str =
    "Invalid step concurrency level. Allowed level is from 1 to 256";

/// The sentence a launch that sets Kerberos attributes and names no security configuration is
/// refused with, and the one it earns beside a configuration that carries no Kerberos.
const KERBEROS_NEEDS_A_SECURITY_CONFIGURATION: &str =
    "Security configuration is required to set Kerberos attributes.";
const KERBEROS_NEEDS_A_KERBEROS_CONFIGURATION: &str =
    "Security configuration with Kerberos configuration is required to set Kerberos \
     attributes.";

/// The sentence a launch naming a Kerberos security configuration and no attributes at all is
/// refused with: the other half of the same pair.
const KERBEROS_NEEDS_ATTRIBUTES: &str = "Enabling Kerberos requires Kerberos attributes.";

/// The sentence a step naming a runtime role on a cluster that enables none is refused with.
const RUNTIME_ROLES_UNSUPPORTED: &str =
    "Runtime roles are not supported on this cluster. Please remove the ExecutionRoleArn \
     parameter and re-run the request.";

/// The sentence a value past the 256-character bound is refused with: the counted constraint
/// envelope, naming the request path of the offending entry and echoing the value.
fn past_the_bound(path: &str, value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must have length less than or equal to 256"
    )
}

/// The sentence a value that is no AMI id is refused with: fixed text around the value the
/// request carried.
fn not_a_valid_ami(value: &str) -> String {
    format!("AMI id: {value} is not valid")
}

/// An instance fleet hosting `fleet_type`, one instance type config per entry of
/// `custom_ami_ids`, each carrying the custom AMI that entry names (or none).
fn fleet(fleet_type: &str, custom_ami_ids: &[Option<&str>]) -> Value {
    let configs: Vec<Value> = custom_ami_ids
        .iter()
        .map(|custom_ami_id| {
            let mut config = json!({ "InstanceType": "m5.xlarge" });
            if let Some(value) = custom_ami_id {
                config["CustomAmiId"] = json!(value);
            }
            config
        })
        .collect();
    json!({
        "Name": fleet_type,
        "InstanceFleetType": fleet_type,
        "TargetOnDemandCapacity": 1,
        "InstanceTypeConfigs": configs,
    })
}

/// A `RunJobFlow` body whose capacity is stated as a MASTER fleet and a CORE fleet — the core
/// fleet holding one instance type config per entry of `core_entries` — carrying `members` on
/// top of the required ones.
fn fleet_launch(name: &str, core_entries: &[Option<&str>], members: Value) -> Value {
    let mut request = json!({
        "Name": name,
        "ReleaseLabel": RELEASE,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceFleets": [
                fleet("MASTER", &[None]),
                fleet("CORE", core_entries),
            ],
        },
    });
    if let Some(members) = members.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    request
}

/// The cluster NAMES `ListClusters` reports, which is what a refused launch must not add to.
async fn listed_cluster_names(emr: &Emr) -> Vec<String> {
    let payload = emr.ok("ListClusters", json!({})).await;
    at(&payload, &["Clusters"])
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .filter_map(|cluster| cluster["Name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Send one launch and assert it is refused with `expected`, having written no cluster.
async fn assert_launch_refused(emr: &Emr, case: &str, request: Value, expected: &str) {
    let before = listed_cluster_names(emr).await;
    let (status, payload) = emr.call("RunJobFlow", request).await;
    assert_refused(case, status, &payload, "ValidationException");
    let said = message(case, &payload);
    assert_eq!(
        said, expected,
        "case {case:?}: expected {expected:?}, got {said:?} in {payload}"
    );
    assert!(
        payload.get("JobFlowId").is_none(),
        "case {case:?}: a refused launch hands back no cluster id, got {payload}"
    );
    assert_eq!(
        listed_cluster_names(emr).await,
        before,
        "case {case:?}: a refused launch must write no cluster"
    );
}

/// A security configuration document that configures a cluster-dedicated Kerberos KDC, one
/// that configures encryption only, and one that enables runtime roles for steps (Amazon EMR
/// Management Guide, the security-configuration JSON reference).
fn kerberos_document() -> String {
    json!({
        "AuthenticationConfiguration": {
            "KerberosConfiguration": {
                "Provider": "ClusterDedicatedKdc",
                "ClusterDedicatedKdcConfiguration": { "TicketLifetimeInHours": 24 },
            },
        },
    })
    .to_string()
}

fn encryption_only_document() -> String {
    json!({
        "EncryptionConfiguration": {
            "EnableInTransitEncryption": false,
            "EnableAtRestEncryption": true,
            "AtRestEncryptionConfiguration": {
                "S3EncryptionConfiguration": { "EncryptionMode": "SSE-S3" },
            },
        },
    })
    .to_string()
}

fn runtime_roles_document() -> String {
    json!({
        "AuthorizationConfiguration": {
            "IAMConfiguration": { "EnableApplicationScopedIAMRole": true },
        },
    })
    .to_string()
}

/// Store one security configuration under `name`.
async fn create_security_configuration(emr: &Emr, name: &str, document: String) {
    emr.ok(
        "CreateSecurityConfiguration",
        json!({ "Name": name, "SecurityConfiguration": document }),
    )
    .await;
}

/// RULE: every custom AMI a launch names is judged at the position it was carried on — inside
/// the 256-character bound of its member's target, stated at that entry's own request path,
/// and then as the AMI id it has to be — and the repo-upgrade option needs a launch that names
/// one. All of it is answered BEFORE the launch-wide `StepConcurrencyLevel` band, which every
/// row below also breaks, so a row that draws the step-concurrency sentence is a row where no
/// custom-AMI rule fired.
///
/// The rows differ along the POSITION the value sits at (cluster, instance group, each entry
/// of each fleet), its WIDTH (at the bound, one past it, far past it), its FORM (both widths
/// Amazon EC2 issues, a body of the wrong width, a body that is not hexadecimal, a value with
/// no prefix at all) and the repo-upgrade option's two enum values.
#[tokio::test]
async fn a_custom_ami_is_judged_at_the_position_the_launch_carried_it_on() {
    let emr = Emr::new();
    let at_bound = format!("ami-{}", "0".repeat(252));
    let past_bound = format!("ami-{}", "0".repeat(253));
    let far_past = format!("ami-{}", "0".repeat(4_096));
    let fleet_path = |fleet: usize, entry: usize| {
        format!(
            "instances.instanceFleets.{fleet}.member.instanceTypeConfigs.{entry}.member.\
             customAmiId"
        )
    };

    // Every row carries StepConcurrencyLevel 0, so nothing here can start a cluster.
    /// One row: the case, the cluster's own `CustomAmiId`, `RepoUpgradeOnBoot`, the core
    /// fleet's entries, and the sentence the launch is refused with.
    type Row<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Vec<Option<&'a str>>,
        String,
    );
    let rows: Vec<Row<'_>> = vec![
        (
            "a custom AMI on the cluster and the repo upgrade option",
            Some(GOOD_AMI),
            Some("SECURITY"),
            vec![None],
            STEP_CONCURRENCY_SENTENCE.to_string(),
        ),
        (
            "an eight-character custom AMI on the cluster",
            Some(GOOD_SHORT_AMI),
            None,
            vec![None],
            STEP_CONCURRENCY_SENTENCE.to_string(),
        ),
        (
            "well-formed custom AMIs on both core entries",
            None,
            None,
            vec![Some(GOOD_AMI), Some(GOOD_SHORT_AMI)],
            STEP_CONCURRENCY_SENTENCE.to_string(),
        ),
        (
            "the repo upgrade option NONE with no custom AMI",
            None,
            Some("NONE"),
            vec![None],
            REPO_UPGRADE_SENTENCE.to_string(),
        ),
        (
            "the repo upgrade option SECURITY with no custom AMI",
            None,
            Some("SECURITY"),
            vec![None, None],
            REPO_UPGRADE_SENTENCE.to_string(),
        ),
        (
            "the repo upgrade option beside a core entry's custom AMI",
            None,
            Some("NONE"),
            vec![Some(GOOD_AMI)],
            STEP_CONCURRENCY_SENTENCE.to_string(),
        ),
        (
            "a 256-character custom AMI on every entry",
            Some(at_bound.as_str()),
            None,
            vec![Some(at_bound.as_str()), Some(at_bound.as_str())],
            not_a_valid_ami(&at_bound),
        ),
        (
            "a 256-character custom AMI on the second core entry",
            None,
            None,
            vec![Some(GOOD_AMI), Some(at_bound.as_str())],
            not_a_valid_ami(&at_bound),
        ),
        (
            "a 257-character custom AMI on the second core entry",
            None,
            None,
            vec![Some(GOOD_AMI), Some(past_bound.as_str())],
            past_the_bound(&fleet_path(2, 2), &past_bound),
        ),
        (
            "a custom AMI far past the bound on the first core entry",
            None,
            None,
            vec![Some(far_past.as_str()), Some(GOOD_AMI)],
            past_the_bound(&fleet_path(2, 1), &far_past),
        ),
        (
            "a custom AMI whose body is the wrong width",
            Some("ami-0123456789"),
            None,
            vec![None],
            not_a_valid_ami("ami-0123456789"),
        ),
        (
            "a custom AMI whose body is not hexadecimal",
            None,
            None,
            vec![Some("ami-0123456789abcdefg")],
            not_a_valid_ami("ami-0123456789abcdefg"),
        ),
        (
            "a custom AMI with no prefix at all",
            None,
            None,
            vec![Some("my-golden-image")],
            not_a_valid_ami("my-golden-image"),
        ),
    ];

    for (case, custom_ami_id, repo_upgrade_on_boot, core_entries, expected) in rows {
        let mut members = json!({ "StepConcurrencyLevel": 0 });
        if let Some(value) = custom_ami_id {
            members["CustomAmiId"] = json!(value);
        }
        if let Some(value) = repo_upgrade_on_boot {
            members["RepoUpgradeOnBoot"] = json!(value);
        }
        let request = fleet_launch(case, &core_entries, members);
        assert_launch_refused(&emr, case, request, &expected).await;
    }

    // The same bound, on the OTHER collection a launch states its capacity in: an instance
    // group's own custom AMI, at that group's request path.
    let group_past_bound = json!({
        "Name": "a custom AMI past the bound on the second instance group",
        "ReleaseLabel": RELEASE,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "StepConcurrencyLevel": 0,
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceGroups": [
                {
                    "InstanceRole": "MASTER",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                    "CustomAmiId": GOOD_AMI,
                },
                {
                    "InstanceRole": "CORE",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                    "CustomAmiId": past_bound,
                },
            ],
        },
    });
    assert_launch_refused(
        &emr,
        "a custom AMI past the bound on the second instance group",
        group_past_bound,
        &past_the_bound("instances.instanceGroups.2.member.customAmiId", &past_bound),
    )
    .await;
}

/// RULE (the other side of the same rule): a launch whose custom AMIs are all well-formed is
/// SERVED, and the cluster reports the image it was launched with — read back through
/// `DescribeCluster`, so this is the stored record rather than the request.
#[tokio::test]
async fn a_launch_naming_well_formed_custom_amis_is_served() {
    let emr = Emr::new();
    let request = fleet_launch(
        "well-formed custom AMIs",
        &[Some(GOOD_AMI), Some(GOOD_SHORT_AMI)],
        json!({ "CustomAmiId": GOOD_AMI, "RepoUpgradeOnBoot": "SECURITY" }),
    );
    let cluster_id = emr.run_job_flow(request).await;
    let cluster = emr.describe_cluster(&cluster_id).await;
    assert_eq!(
        cluster["CustomAmiId"].as_str(),
        Some(GOOD_AMI),
        "case \"well-formed custom AMIs\": the cluster must report the image it was launched \
         with, got {cluster}"
    );
    assert_eq!(
        cluster["RepoUpgradeOnBoot"].as_str(),
        Some("SECURITY"),
        "case \"well-formed custom AMIs\": the cluster must report the repo upgrade option it \
         was launched with, got {cluster}"
    );
}

/// RULE: Kerberos attributes and a security configuration carrying a `KerberosConfiguration`
/// arrive TOGETHER — a launch bringing one half without the other is refused and launches no
/// cluster, and which half is missing is what the sentence states.
///
/// The rows span the attributes with no security configuration, with one that configures
/// encryption only, with one that configures Kerberos, and a Kerberos configuration with no
/// attributes at all.
#[tokio::test]
async fn kerberos_attributes_and_a_kerberos_security_configuration_arrive_together() {
    let emr = Emr::new();
    create_security_configuration(&emr, "kerberized", kerberos_document()).await;
    create_security_configuration(&emr, "encryption-only", encryption_only_document()).await;

    let attributes = json!({ "Realm": "EC2.INTERNAL", "KdcAdminPassword": "not-a-real-password" });
    // (case, whether the launch sets Kerberos attributes, the configuration it names, the
    //  sentence it is refused with — `None` for a launch that is served)
    let rows: Vec<(&str, bool, Option<&str>, Option<&str>)> = vec![
        ("neither half", false, None, None),
        (
            "attributes and no security configuration",
            true,
            None,
            Some(KERBEROS_NEEDS_A_SECURITY_CONFIGURATION),
        ),
        (
            "attributes beside an encryption-only configuration",
            true,
            Some("encryption-only"),
            Some(KERBEROS_NEEDS_A_KERBEROS_CONFIGURATION),
        ),
        (
            "attributes beside a configuration this account does not hold",
            true,
            Some("absent"),
            Some(KERBEROS_NEEDS_A_KERBEROS_CONFIGURATION),
        ),
        (
            "attributes beside a Kerberos configuration",
            true,
            Some("kerberized"),
            None,
        ),
        (
            "an encryption-only configuration and no attributes",
            false,
            Some("encryption-only"),
            None,
        ),
    ];

    for (case, carries_attributes, security_configuration, expected) in rows {
        let mut members = json!({});
        if carries_attributes {
            members["KerberosAttributes"] = attributes.clone();
        }
        if let Some(name) = security_configuration {
            members["SecurityConfiguration"] = json!(name);
        }
        let request = fleet_launch(case, &[None], members);
        match expected {
            Some(sentence) => assert_launch_refused(&emr, case, request, sentence).await,
            None => {
                let cluster_id = emr.run_job_flow(request).await;
                let cluster = emr.describe_cluster(&cluster_id).await;
                assert_eq!(
                    cluster["SecurityConfiguration"].as_str(),
                    security_configuration,
                    "case {case:?}: the cluster must report the security configuration it was \
                     launched with, got {cluster}"
                );
            }
        }
    }

    // The other half of the pair: a Kerberos security configuration with no attributes at all
    // is refused too, and writes no cluster.
    let case = "a Kerberos configuration and no attributes";
    let request = fleet_launch(case, &[None], json!({ "SecurityConfiguration": "kerberized" }));
    assert_launch_refused(&emr, case, request, KERBEROS_NEEDS_ATTRIBUTES).await;
}

/// RULE: a step naming a runtime role needs a cluster whose security configuration enables
/// runtime roles — a submission to a cluster that enables none is refused and queues NO step,
/// while the same step without the role, and the same step on a cluster that enables them, are
/// both accepted and read back through `ListSteps`.
#[tokio::test]
async fn a_step_naming_a_runtime_role_needs_a_cluster_that_enables_them() {
    let emr = Emr::new();
    create_security_configuration(&emr, "runtime-roles", runtime_roles_document()).await;
    let runtime_role = "arn:aws:iam::000000000000:role/StepRuntime";
    let step = |name: &str| step_config(name, "command-runner.jar", json!(["echo", "ok"]), Value::Null);

    // A cluster launched with NO security configuration enables no runtime roles.
    let plain = emr.run_job_flow(kept_alive_request("plain cluster")).await;
    await_cluster_state(&emr, &plain, "plain cluster", "WAITING").await;
    let case = "a runtime role on a cluster with no security configuration";
    let (status, payload) = emr
        .call(
            "AddJobFlowSteps",
            json!({
                "JobFlowId": plain,
                "Steps": [step(case)],
                "ExecutionRoleArn": runtime_role,
            }),
        )
        .await;
    assert_refused(case, status, &payload, "ValidationException");
    let said = message(case, &payload);
    assert_eq!(
        said, RUNTIME_ROLES_UNSUPPORTED,
        "case {case:?}: expected {RUNTIME_ROLES_UNSUPPORTED:?}, got {said:?} in {payload}"
    );
    let listed = emr.list_steps(json!({ "ClusterId": plain })).await;
    assert_eq!(
        at(&listed, &["Steps"]).as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused submission must queue no step, got {listed}"
    );

    // The same step WITHOUT the runtime role is accepted on that same cluster.
    let case = "the same step without a runtime role";
    let accepted = emr
        .ok(
            "AddJobFlowSteps",
            json!({ "JobFlowId": plain, "Steps": [step(case)] }),
        )
        .await;
    let step_ids = at(&accepted, &["StepIds"])
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        step_ids.len(),
        1,
        "case {case:?}: one submitted step answers one step id, got {accepted}"
    );
    let listed = emr.list_steps(json!({ "ClusterId": plain })).await;
    assert_eq!(
        at(&listed, &["Steps"]).as_array().map(Vec::len),
        Some(1),
        "case {case:?}: the accepted step must be queued, got {listed}"
    );

    // A cluster whose security configuration ENABLES runtime roles takes the role.
    let mut request = kept_alive_request("runtime role cluster");
    request["SecurityConfiguration"] = json!("runtime-roles");
    let enabled = emr.run_job_flow(request).await;
    await_cluster_state(&emr, &enabled, "runtime role cluster", "WAITING").await;
    let case = "a runtime role on a cluster that enables runtime roles";
    let accepted = emr
        .ok(
            "AddJobFlowSteps",
            json!({
                "JobFlowId": enabled,
                "Steps": [step(case)],
                "ExecutionRoleArn": runtime_role,
            }),
        )
        .await;
    let step_id = at(&accepted, &["StepIds"])[0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served submission answers a step id, got {accepted}"))
        .to_string();
    let described = emr
        .ok("DescribeStep", json!({ "ClusterId": enabled, "StepId": step_id }))
        .await;
    assert_eq!(
        at(&described, &["Step", "ExecutionRoleArn"]).as_str(),
        Some(runtime_role),
        "case {case:?}: the queued step must report the runtime role it was submitted with, \
         got {described}"
    );
}
