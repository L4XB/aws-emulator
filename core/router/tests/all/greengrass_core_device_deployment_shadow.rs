// SPDX-License-Identifier: CC0-1.0

//! How a Greengrass V2 deployment REACHES the devices it was created for, across the three
//! services that carry it.
//!
//! `greengrassv2:CreateDeployment` takes "the ARN of the target IoT thing or thing group"
//! and answers an `iotJobId`/`iotJobArn`, "the ID of the IoT job that applies the
//! deployment to target devices". The two target kinds are delivered by different
//! machinery, and that is the rule these rows pin:
//!
//! * a deployment to a thing GROUP is rolled out by an IoT JOB — so the create reports that
//!   job's identity, and each device the group holds gains that job's own execution,
//!   `QUEUED` when it is created, which the IoT control plane answers for;
//! * a deployment to ONE thing carries no IoT job at all — neither `iotJobId` nor
//!   `iotJobArn` is reported — and is delivered by publishing it as the DESIRED state of
//!   that device's reserved `AWSManagedGreengrassV2Deployment` named shadow, where the
//!   Greengrass nucleus reads its next deployment: `state.desired` holds exactly
//!   `desiredStatus` (`COMPLETED`) and `fleetConfig`, a JSON document naming the
//!   deployment, its components and the configuration ARN of this revision of the target's
//!   deployment. A device that is merely a MEMBER of a targeted group gains no such shadow.
//!
//! And the target a deployment may name at all: Greengrass takes neither a core device nor
//! a thing group whose NAME carries a `:`, even though the IoT control plane itself holds
//! things under such names — the refusal is the modelled `ValidationException` (HTTP 400),
//! and nothing is recorded or published for the refused target.
//!
//! Only Greengrass V2, the IoT control plane and the IoT data plane mounted on ONE engine
//! — what `core/router` ships — makes any of this observable: the deployment is created in
//! one service, the device's work exists in another and the device's shadow in a third.
//! The harness (the router, the deployment calls and the answer readers) is the one
//! `all/greengrass_deployment_iot_job.rs` owns, so a deployment request is built and read
//! one way across both suites.

use serde_json::{json, Value};

use crate::greengrass_deployment_iot_job::{thing_arn, thing_group_arn, Emulator};

/// The account every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";
/// The region every request in this suite is signed for, which is the one the sibling
/// suite's harness signs.
const REGION: &str = "us-east-1";

/// The reserved named shadow a core device's next deployment is published to.
const MANAGED_SHADOW: &str = "AWSManagedGreengrassV2Deployment";

/// The status a published deployment asks the device to reach.
const DESIRED_STATUS_COMPLETED: &str = "COMPLETED";

/// The status a job execution carries when it is created — `JobExecutionStatus`'s
/// `QUEUED`.
const QUEUED: &str = "QUEUED";

/// One row of the single-device delivery table: the device, the components the deployment
/// names, the name the creator gave it, and which revision of that device's deployment
/// this is.
struct DeviceCase {
    case: &'static str,
    thing_name: &'static str,
    deployment_name: Option<&'static str>,
    components: Vec<(&'static str, &'static str)>,
    revision: u32,
}

/// The components map a `CreateDeployment` request carries.
fn components_request(components: &[(&'static str, &'static str)]) -> Value {
    Value::Object(
        components
            .iter()
            .map(|(name, version)| {
                ((*name).to_string(), json!({ "componentVersion": version }))
            })
            .collect(),
    )
}

/// The components map the published deployment carries: one entry per component, naming
/// the version to run.
fn components_published(components: &[(&'static str, &'static str)]) -> Value {
    Value::Object(
        components
            .iter()
            .map(|(name, version)| ((*name).to_string(), json!({ "version": version })))
            .collect(),
    )
}

/// The `fleetConfig` member of a published deployment, parsed: the member carries the
/// document as JSON TEXT, not as a nested object.
fn fleet_config(shadow: &Value) -> Value {
    let text = shadow
        .pointer("/state/desired/fleetConfig")
        .and_then(Value::as_str)
        .unwrap_or_default();
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// The members `state.desired` carries, sorted — the member ORDER of a stored document is
/// not part of the rule, the member SET is.
fn desired_members(shadow: &Value) -> Vec<String> {
    let mut members: Vec<String> = shadow
        .pointer("/state/desired")
        .and_then(Value::as_object)
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default();
    members.sort();
    members
}

/// RULE: a deployment to ONE core device carries no IoT job and is delivered by publishing
/// it to that device's managed named shadow, whose desired state is exactly the status the
/// device is to reach and the deployment it is to apply.
///
/// The rows differ along what the rule generalises over: how many components the deployment
/// names (one, several, none), whether its creator named it, and which revision of the
/// device's deployment it is — the first, whose shadow does not exist beforehand, and a
/// later one, which replaces what the device was last handed.
#[tokio::test]
async fn a_deployment_to_one_core_device_is_published_to_its_managed_named_shadow() {
    let emulator = Emulator::new();

    let cases = vec![
        DeviceCase {
            case: "one component, a named deployment",
            thing_name: "MyGreengrassCore",
            deployment_name: Some("hello-world-rollout"),
            components: vec![("com.example.HelloWorld", "1.0.0")],
            revision: 1,
        },
        DeviceCase {
            case: "a second revision for the same device",
            thing_name: "MyGreengrassCore",
            deployment_name: Some("hello-world-rollout-2"),
            components: vec![("com.example.HelloWorld", "1.1.0")],
            revision: 2,
        },
        DeviceCase {
            case: "several components",
            thing_name: "Edge_core-1",
            deployment_name: Some("fleet-wide"),
            components: vec![
                ("com.example.App", "2.1.0"),
                ("aws.greengrass.Cli", "2.9.1"),
            ],
            revision: 1,
        },
        DeviceCase {
            case: "no components, and no name",
            thing_name: "BareCore",
            deployment_name: None,
            components: Vec::new(),
            revision: 1,
        },
    ];

    for case in &cases {
        let target_arn = thing_arn(case.thing_name);
        emulator.ensure_target(&target_arn).await;

        // The managed shadow does not exist until the first deployment is published to it.
        if case.revision == 1 {
            let before = emulator
                .get_thing_shadow(case.thing_name, MANAGED_SHADOW)
                .await;
            assert_eq!(
                (before.status, before.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {:?}: before the deployment the managed shadow must not exist, got {} {:?}",
                case.case,
                before.status,
                before.body
            );
            assert_eq!(
                before.text("/message"),
                format!("No shadow exists with name: '{MANAGED_SHADOW}'"),
                "case {:?}: the not-found must name the shadow addressed, got {:?}",
                case.case,
                before.body
            );
        }

        let mut request = json!({
            "targetArn": target_arn,
            "components": components_request(&case.components),
        });
        if let Some(deployment_name) = case.deployment_name {
            request["deploymentName"] = json!(deployment_name);
        }
        let created = emulator.create_deployment(request).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: CreateDeployment must answer 201, got {} {:?}",
            case.case, created.status, created.body
        );
        let deployment_id = created.text("/deploymentId");
        assert!(
            !deployment_id.is_empty(),
            "case {:?}: the create reports a deploymentId, got {:?}",
            case.case,
            created.body
        );
        // No IoT job: a single-device deployment is not rolled out by one, so the client
        // that branches on these members takes the single-device branch.
        assert_eq!(
            (
                created.body.get("iotJobId"),
                created.body.get("iotJobArn")
            ),
            (None, None),
            "case {:?}: a single-device deployment reports no IoT job, got {:?}",
            case.case,
            created.body
        );

        // …and the deployment is where the device reads it.
        let shadow = emulator
            .get_thing_shadow(case.thing_name, MANAGED_SHADOW)
            .await;
        assert_eq!(
            shadow.status, 200,
            "case {:?}: the managed shadow must exist after the deployment, got {} {:?}",
            case.case, shadow.status, shadow.body
        );
        assert_eq!(
            desired_members(&shadow.body),
            vec!["desiredStatus".to_string(), "fleetConfig".to_string()],
            "case {:?}: the desired state carries exactly those two members, got {:?}",
            case.case,
            shadow.body
        );
        assert_eq!(
            shadow.text("/state/desired/desiredStatus"),
            DESIRED_STATUS_COMPLETED,
            "case {:?}: expected {DESIRED_STATUS_COMPLETED}, got {:?}",
            case.case,
            shadow.body
        );
        let published = fleet_config(&shadow.body);
        let expected_name = case.deployment_name.map_or_else(
            || format!("Deployment for {}", case.thing_name),
            str::to_string,
        );
        assert_eq!(
            (
                published.get("deploymentId").and_then(Value::as_str),
                published.get("deploymentName").and_then(Value::as_str),
                published.get("configurationArn").and_then(Value::as_str),
                published.get("components"),
            ),
            (
                Some(deployment_id.as_str()),
                Some(expected_name.as_str()),
                Some(
                    format!(
                        "arn:aws:greengrass:{REGION}:{ACCOUNT}:configuration:thing/{}:{}",
                        case.thing_name, case.revision
                    )
                    .as_str()
                ),
                Some(&components_published(&case.components)),
            ),
            "case {:?}: expected the deployment the create recorded, got {published:?}",
            case.case
        );
    }
}

/// RULE: a deployment to a thing GROUP is rolled out by an IoT job, so each device the
/// group holds gains that job's own `QUEUED` execution and NO managed deployment shadow —
/// which the device's own deployment, published to that shadow, is told apart from.
#[tokio::test]
async fn a_group_deployment_queues_its_members_work_and_writes_them_no_shadow() {
    let emulator = Emulator::new();

    let group = "factory-floor";
    let member = "floor-core-1";
    let directly_deployed = "bench-core-1";
    emulator.ensure_target(&thing_group_arn(group)).await;
    emulator.ensure_target(&thing_arn(member)).await;
    emulator.ensure_target(&thing_arn(directly_deployed)).await;
    emulator.add_thing_to_thing_group(group, member).await;

    let created = emulator
        .create_deployment(json!({
            "targetArn": thing_group_arn(group),
            "deploymentName": "floor-rollout",
            "components": { "com.example.App": { "componentVersion": "1.0.0" } },
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateDeployment for the group must answer 201, got {} {:?}",
        created.status, created.body
    );
    let iot_job_id = created.text("/iotJobId");
    assert_eq!(
        (
            !iot_job_id.is_empty(),
            created.text("/iotJobArn"),
        ),
        (
            true,
            format!("arn:aws:iot:{REGION}:{ACCOUNT}:job/{iot_job_id}"),
        ),
        "case {:?}: a group deployment reports the job that rolls it out, got {:?}",
        "the group deployment",
        created.body
    );

    // The member's own work under that job exists in the plane that owns executions.
    let execution = emulator.describe_job_execution(member, &iot_job_id).await;
    assert_eq!(
        (execution.status, execution.text("/execution/status")),
        (200, QUEUED.to_string()),
        "case {:?}: the group's device is handed the job's execution, got {} {:?}",
        "the member's execution",
        execution.status,
        execution.body
    );
    assert_eq!(
        (
            execution.text("/execution/jobId"),
            execution.text("/execution/thingArn"),
        ),
        (iot_job_id.clone(), thing_arn(member)),
        "case {:?}: the execution is of that job on that device, got {:?}",
        "the member's execution",
        execution.body
    );

    // A device that is only a MEMBER of the targeted group gains no managed shadow: the
    // group's deployment reaches it as a job execution, not as a published deployment.
    let member_shadow = emulator.get_thing_shadow(member, MANAGED_SHADOW).await;
    assert_eq!(
        (member_shadow.status, member_shadow.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "case {:?}: a group member keeps no managed deployment shadow, got {} {:?}",
        "the member's shadow",
        member_shadow.status,
        member_shadow.body
    );

    // …while a deployment created FOR one device does publish that device's own shadow,
    // carrying its own deployment and nobody else's.
    let direct = emulator
        .create_deployment(json!({
            "targetArn": thing_arn(directly_deployed),
            "deploymentName": "bench-rollout",
        }))
        .await;
    assert_eq!(
        direct.status, 201,
        "CreateDeployment for the device must answer 201, got {} {:?}",
        direct.status, direct.body
    );
    let direct_shadow = emulator
        .get_thing_shadow(directly_deployed, MANAGED_SHADOW)
        .await;
    assert_eq!(
        (
            direct_shadow.status,
            fleet_config(&direct_shadow.body)
                .get("deploymentId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        (200, direct.text("/deploymentId")),
        "case {:?}: the device's shadow carries its own deployment, got {} {:?}",
        "the direct deployment",
        direct_shadow.status,
        direct_shadow.body
    );
    // The group's member is still without one afterwards.
    let member_shadow = emulator.get_thing_shadow(member, MANAGED_SHADOW).await;
    assert_eq!(
        member_shadow.status, 404,
        "case {:?}: another device's deployment must not publish this one's shadow, got {} {:?}",
        "the member's shadow after the direct deployment",
        member_shadow.status,
        member_shadow.body
    );
}

/// RULE: Greengrass takes no target whose thing or thing-group NAME carries a `:`, however
/// readily the IoT control plane holds a record under that name: the refusal is the
/// modelled `ValidationException` (HTTP 400), and nothing is recorded or published for it.
///
/// The rows differ along what the rule generalises over: both target kinds, a colon at
/// either end of a name and inside it, beside the colon-free names of both kinds, which are
/// accepted.
#[tokio::test]
async fn a_target_whose_name_carries_a_colon_is_refused() {
    let emulator = Emulator::new();

    // (case, the name, whether it is a thing group, whether Greengrass deploys to it)
    let rows: [(&str, &str, bool, bool); 7] = [
        ("a colon inside a core device name", "ggcn:abcd", false, false),
        ("a leading colon", ":ggcn", false, false),
        ("a trailing colon", "ggcn:", false, false),
        ("two colons", "gg:cn:1", false, false),
        ("a colon in a thing group name", "fleet:one", true, false),
        ("a colon-free core device name", "ggcn-abcd", false, true),
        ("a colon-free thing group name", "fleet-one", true, true),
    ];

    for (case, name, is_group, accepted) in rows {
        let target_arn = if is_group {
            thing_group_arn(name)
        } else {
            thing_arn(name)
        };
        // The IoT control plane itself holds the record, colon and all.
        emulator.ensure_target(&target_arn).await;

        let created = emulator
            .create_deployment(json!({
                "targetArn": target_arn,
                "deploymentName": "colon-check",
            }))
            .await;
        if accepted {
            assert_eq!(
                created.status, 201,
                "case {case:?}: a colon-free target must be accepted, got {} {:?}",
                created.status, created.body
            );
        } else {
            assert_eq!(
                (created.status, created.error_code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {} {:?}",
                created.status,
                created.body
            );
            let message = created.text("/message");
            let expected = format!(
                "targetArn is invalid: we currently do not support `:` in the Greengrass \
                 core device name or the Iot thing group name{target_arn}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected the restriction and the target it refused, got \
                 {message:?}"
            );
        }

        // Nothing is recorded for a refused target, and a refused core device keeps no
        // managed deployment shadow; an accepted one has exactly its own deployment.
        let listed = emulator
            .list_deployments(&format!("targetArn={}", target_arn.replace(':', "%3A")))
            .await;
        let deployments = listed
            .body
            .pointer("/deployments")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            (listed.status, deployments),
            (200, usize::from(accepted)),
            "case {case:?}: expected {} deployment(s) for the target, got {} {:?}",
            usize::from(accepted),
            listed.status,
            listed.body
        );
        if !is_group {
            let shadow = emulator.get_thing_shadow(name, MANAGED_SHADOW).await;
            let expected_status = if accepted { 200 } else { 404 };
            assert_eq!(
                shadow.status, expected_status,
                "case {case:?}: the managed shadow exists exactly for an accepted target, \
                 got {} {:?}",
                shadow.status, shadow.body
            );
        }
    }
}
