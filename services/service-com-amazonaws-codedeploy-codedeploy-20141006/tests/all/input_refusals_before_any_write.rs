// SPDX-License-Identifier: CC0-1.0

//! What an input CodeDeploy will not act on earns: a MODELLED refusal, before any
//! state is written — driven over the wire through the same front door a client
//! uses.
//!
//! RULE: a member a request SENDS has to state what the service reads it for. A
//! revision naming an S3 object has to address one, a tag filter selecting on a
//! value has to state one, a blue/green configuration has to say when its
//! replacement environment takes traffic, a per-zone percentage has to leave
//! instances on both sides of the deployment, and a filter sent empty filters on
//! nothing. Each is refused with the error its own operation models, carrying that
//! error's sentence — and a refused call writes NOTHING, so the resource it names is
//! still unknown to every read afterwards and a resource it would have changed is
//! exactly as it was.
//!
//! These cases exist so an input a user can never detect as wrong cannot be
//! accepted again: a 200 for a request the real service refuses lets an IaC or CI
//! pipeline validate clean here and fail on its first real deploy.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, seeded_group, Emulator};

/// The role every deployment group below runs as; these suites mount no IAM, so the
/// account has no records to resolve it against and only the request is judged.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// `InvalidRevisionException`: the sentence a revision whose `s3Location` addresses
/// no object is refused with. Fixed text — it names the three members that address
/// one, and nothing the request sent.
const REVISION_ADDRESSES_NO_OBJECT: &str = "Bucket, Key and BundleType must be specified";

/// `InvalidEC2TagException`: the sentence a call carrying an EC2 tag filter that
/// selects on a value while stating none is refused with. Fixed text, including the
/// space before the final period.
const EC2_TAG_VALUE_REQUIRED: &str =
    "A value must be provided for VALUE_ONLY and KEY_AND_VALUE EC2 Tags .";

/// `InvalidEC2TagException`: the sentence a call carrying an EC2 tag filter that
/// selects on a key while stating none is refused with, as the service words it.
const EC2_TAG_KEY_REQUIRED: &str =
    "A key must be provided the for KEY_ONLY and KEY_AND_VALUE EC2 Tag Filters.";

/// `InvalidBlueGreenDeploymentConfigurationException`: the sentence a blue/green
/// configuration stating no `deploymentReadyOption` is refused with.
const DEPLOYMENT_READY_OPTION_REQUIRED: &str =
    "Deployment ready option cannot be null for blue green deployment";

/// `InvalidBlueGreenDeploymentConfigurationException`: the sentence a ready option
/// that stops the deployment after no wait at all is refused with.
const STOP_DEPLOYMENT_NEEDS_A_WAIT: &str =
    "Deployment ready action cannot be set to STOP_DEPLOYMENT when timeout is set to 0 minutes.";

/// `InvalidZonalDeploymentConfigurationException`: the sentence a per-zone
/// `FLEET_PERCENT` value outside the share of a zone it can mean is refused with.
const PER_ZONE_PERCENT_OUT_OF_RANGE: &str =
    "The value of the 'Minimum health hosts per zone' setting when configured with a 'Type' \
     value of 'FLEET_PERCENT' must be positive and less than 100.";

/// Assert that `operation` refuses `request` with `code` and `message`.
async fn refused(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    request: Value,
    code: &str,
    message: &str,
) {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (400, code, Some(message)),
        "case {case:?}: expected 400 {code} {message:?} from {operation}, got {status} with \
         {body:?}"
    );
}

/// An `s3Location` revision carrying exactly the members the row names.
fn s3_revision(members: Value) -> Value {
    json!({"revisionType": "S3", "s3Location": members})
}

/// RULE: a revision naming an S3 object has to ADDRESS one — the bucket it is in,
/// the key it is at and the form it is packaged in — so a location stating fewer
/// than all three is refused with `InvalidRevisionException` by every operation
/// that takes a revision.
///
/// Rows differ along WHICH of the three members is missing and along whether it was
/// omitted or sent empty; the bundle types are `BundleType`'s own values
/// (`smithy_query(query="shape",shape="BundleType")`: tar | tgz | zip | YAML |
/// JSON).
#[tokio::test]
async fn an_s3_revision_that_addresses_no_object_is_refused_wherever_it_is_read() {
    let emulator = Emulator::new();
    let application = "revision-addresses";
    let group = seeded_group(&emulator, application, "Server").await;

    let incomplete: Vec<(&str, Value)> = vec![
        ("the bucket alone", s3_revision(json!({"bucket": "artifacts"}))),
        (
            "no bundle type",
            s3_revision(json!({"bucket": "artifacts", "key": "prod/app.zip"})),
        ),
        (
            "no bucket",
            s3_revision(json!({"key": "prod/app.tgz", "bundleType": "tgz"})),
        ),
        (
            "an empty bucket",
            s3_revision(json!({"bucket": "", "key": "prod/app.tgz", "bundleType": "tgz"})),
        ),
        (
            "no key",
            s3_revision(json!({"bucket": "artifacts", "bundleType": "tar"})),
        ),
        (
            "an empty key",
            s3_revision(json!({"bucket": "artifacts", "key": "", "bundleType": "tar"})),
        ),
        (
            "a location stating none of the three",
            s3_revision(json!({"version": "2sL4kqtJlcpXroDTDmJ"})),
        ),
    ];

    for (case, revision) in &incomplete {
        // Every operation the model binds `InvalidRevisionException` to and that
        // takes a `RevisionLocation`: the batch reader, the single reader, the one
        // that registers a revision and the one that deploys it.
        let calls: Vec<(&str, Value)> = vec![
            (
                "BatchGetApplicationRevisions",
                json!({"applicationName": application, "revisions": [revision]}),
            ),
            (
                "GetApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            ),
            (
                "RegisterApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            ),
            (
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": revision,
                }),
            ),
        ];
        for (operation, request) in calls {
            refused(
                &emulator,
                case,
                operation,
                request,
                "InvalidRevisionException",
                REVISION_ADDRESSES_NO_OBJECT,
            )
            .await;
        }
        // The registration the refused call would have made was not made: the
        // application's revision listing is still empty.
        let listed = emulator
            .ok(
                "ListApplicationRevisions",
                json!({"applicationName": application}),
            )
            .await;
        let revisions = listed["revisions"].as_array().cloned().unwrap_or_default();
        assert!(
            revisions.is_empty(),
            "case {case:?}: expected the refused registration to store nothing, got {revisions:?}"
        );
    }

    // A location that DOES address an object is served, and reads back: rows differ
    // along the bundle type and along whether the object's identity is narrowed by
    // a version.
    let complete: Vec<(&str, Value)> = vec![
        (
            "a zip bundle",
            s3_revision(json!({"bucket": "artifacts", "key": "prod/app.zip", "bundleType": "zip"})),
        ),
        (
            "a YAML document",
            s3_revision(
                json!({"bucket": "artifacts", "key": "prod/appspec.yaml", "bundleType": "YAML"}),
            ),
        ),
        (
            "a tgz bundle of a stated version",
            s3_revision(json!({
                "bucket": "artifacts",
                "key": "prod/app.tgz",
                "bundleType": "tgz",
                "version": "2sL4kqtJlcpXroDTDmJ",
            })),
        ),
    ];
    for (case, revision) in &complete {
        emulator
            .ok(
                "RegisterApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            )
            .await;
        let read = emulator
            .ok(
                "GetApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            )
            .await;
        assert_eq!(
            &read["revision"], revision,
            "case {case:?}: expected the registered revision to read back, got {read:?}"
        );
        let batch = emulator
            .ok(
                "BatchGetApplicationRevisions",
                json!({"applicationName": application, "revisions": [revision]}),
            )
            .await;
        assert_eq!(
            batch["revisions"][0]["revisionLocation"], *revision,
            "case {case:?}: expected the batch to answer the same revision, got {batch:?}"
        );
    }
}

/// RULE: an EC2 tag filter has to STATE every member its own `Type` selects on — a
/// value for VALUE_ONLY and KEY_AND_VALUE, a key for KEY_ONLY and KEY_AND_VALUE —
/// or it describes no tag, so both operations that write a deployment group refuse
/// it with `InvalidEC2TagException`, under either member the selector is carried on,
/// and nothing is written.
///
/// Rows differ along the filter type (`EC2TagFilterType`'s own values,
/// `smithy_query(query="shape",shape="EC2TagFilterType")`: KEY_ONLY | VALUE_ONLY |
/// KEY_AND_VALUE), along WHICH member its type needs is missing and how (omitted,
/// empty) and along where in the list the offending filter sits.
#[tokio::test]
async fn an_ec2_tag_filter_has_to_state_every_member_its_type_selects_on() {
    let emulator = Emulator::new();
    let application = "ec2-filter-value";
    // The group an update is tried against, created with a filter that DOES state
    // its value, so a refused update is visible as the filter it keeps.
    let kept = json!([{"Key": "Stage", "Value": "prod", "Type": "KEY_AND_VALUE"}]);
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let group = "ec2-filter-value-dg";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "ec2TagFilters": kept,
            }),
        )
        .await;

    // (case, the filter list the call carries, the sentence it is refused with)
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a KEY_AND_VALUE filter stating no value",
            json!([{"Key": "Stage", "Type": "KEY_AND_VALUE"}]),
            Some(EC2_TAG_VALUE_REQUIRED),
        ),
        (
            "a KEY_AND_VALUE filter whose value is empty",
            json!([{"Key": "Stage", "Value": "", "Type": "KEY_AND_VALUE"}]),
            Some(EC2_TAG_VALUE_REQUIRED),
        ),
        (
            "a VALUE_ONLY filter stating no value",
            json!([{"Key": "Stage", "Type": "VALUE_ONLY"}]),
            Some(EC2_TAG_VALUE_REQUIRED),
        ),
        (
            "a VALUE_ONLY filter whose value is empty",
            json!([{"Value": "", "Type": "VALUE_ONLY"}]),
            Some(EC2_TAG_VALUE_REQUIRED),
        ),
        (
            "a well-formed filter beside one stating no value",
            json!([
                {"Key": "Stage", "Value": "prod", "Type": "KEY_AND_VALUE"},
                {"Key": "Role", "Type": "KEY_AND_VALUE"},
            ]),
            Some(EC2_TAG_VALUE_REQUIRED),
        ),
        (
            "a KEY_AND_VALUE filter stating no key",
            json!([{"Value": "prod", "Type": "KEY_AND_VALUE"}]),
            Some(EC2_TAG_KEY_REQUIRED),
        ),
        (
            "a KEY_ONLY filter stating no key",
            json!([{"Value": "prod", "Type": "KEY_ONLY"}]),
            Some(EC2_TAG_KEY_REQUIRED),
        ),
        (
            "a KEY_ONLY filter whose key is empty",
            json!([{"Key": "", "Type": "KEY_ONLY"}]),
            Some(EC2_TAG_KEY_REQUIRED),
        ),
        (
            // The type that does not look at the value is not asked for one.
            "a KEY_ONLY filter stating only its key",
            json!([{"Key": "Stage", "Type": "KEY_ONLY"}]),
            None,
        ),
        (
            // Nor is the type that does not look at the key asked for one.
            "a VALUE_ONLY filter stating only its value",
            json!([{"Value": "prod", "Type": "VALUE_ONLY"}]),
            None,
        ),
        (
            "a KEY_AND_VALUE filter stating both members",
            json!([{"Key": "Stage", "Value": "prod", "Type": "KEY_AND_VALUE"}]),
            None,
        ),
    ];

    for (index, (case, filters, expected)) in cases.iter().enumerate() {
        // The flat list and the grouped form of the same selector are read the
        // same way, so every row is driven through both.
        let members: Vec<(&str, Value)> = vec![
            ("ec2TagFilters", filters.clone()),
            ("ec2TagSet", json!({"ec2TagSetList": [filters.clone()]})),
        ];
        for (member, value) in members {
            let created = format!("ec2-filter-{index}-{member}");
            let mut create = json!({
                "applicationName": application,
                "deploymentGroupName": created,
                "serviceRoleArn": SERVICE_ROLE,
            });
            create[member] = value.clone();
            let case = format!("{case} on {member}");

            if let Some(message) = expected {
                refused(
                    &emulator,
                    &case,
                    "CreateDeploymentGroup",
                    create,
                    "InvalidEC2TagException",
                    message,
                )
                .await;
                // The group the refused create would have made does not exist.
                let not_found = format!("No Deployment Group found for name: {created}");
                refused(
                    &emulator,
                    &case,
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": created}),
                    "DeploymentGroupDoesNotExistException",
                    &not_found,
                )
                .await;

                let mut update = json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                });
                update[member] = value;
                refused(
                    &emulator,
                    &case,
                    "UpdateDeploymentGroup",
                    update,
                    "InvalidEC2TagException",
                    message,
                )
                .await;
                // And the group the refused update named keeps the selector it had.
                let stored = emulator
                    .ok(
                        "GetDeploymentGroup",
                        json!({"applicationName": application, "deploymentGroupName": group}),
                    )
                    .await["deploymentGroupInfo"]
                    .clone();
                assert_eq!(
                    stored["ec2TagFilters"], kept,
                    "case {case:?}: expected the refused update to leave the filters where they \
                     were, got {stored:?}"
                );
                continue;
            }

            let (status, body) = emulator.call("CreateDeploymentGroup", create).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the group to be created, got {status} with {body:?}"
            );
            let stored = emulator
                .ok(
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": created}),
                )
                .await["deploymentGroupInfo"]
                .clone();
            assert!(
                stored[member] != Value::Null,
                "case {case:?}: expected the stored group to carry {member}, got {stored:?}"
            );
        }
    }
}

/// `InvalidAutoScalingGroupProcessToSuspendException`: the sentence a request that
/// names processes for a deployment group with no Auto Scaling group is refused
/// with.
const NO_AUTO_SCALING_GROUP: &str =
    "autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and \
     the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment \
     group, or remove the parameter.";

/// RULE: the Auto Scaling processes a deployment group asks to have suspended are
/// suspended on that group's OWN Auto Scaling groups, so a request naming processes
/// for a group that has none is refused with
/// `InvalidAutoScalingGroupProcessToSuspendException` at both operations that write
/// a group, and nothing is written; a group that HAS one keeps the processes.
///
/// Rows differ along the processes named (each of
/// `AutoScalingGroupProcess`'s own values,
/// `smithy_query(query="shape",shape="AutoScalingGroupProcess")`: AZRebalance |
/// InstanceRefresh | ScheduledActions | Terminate, several at once, and the empty
/// list that asks for no suspension at all) and along whether the group names an
/// Auto Scaling group.
#[tokio::test]
async fn suspending_a_process_needs_an_auto_scaling_group_to_suspend_it_on() {
    let emulator = Emulator::new();
    let application = "asg-processes";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;

    // (case, the processes the call names, whether the call also names an Auto
    // Scaling group, whether it is refused)
    let cases: Vec<(&str, Value, bool, bool)> = vec![
        (
            "one process for a group with an Auto Scaling group",
            json!(["Terminate"]),
            true,
            false,
        ),
        (
            "every process for a group with an Auto Scaling group",
            json!(["AZRebalance", "InstanceRefresh", "ScheduledActions", "Terminate"]),
            true,
            false,
        ),
        (
            "one process for a group with none",
            json!(["Terminate"]),
            false,
            true,
        ),
        (
            "another process for a group with none",
            json!(["ScheduledActions"]),
            false,
            true,
        ),
        (
            // An empty list asks for no suspension at all, so it needs no group
            // to suspend anything on.
            "an empty process list for a group with none",
            json!([]),
            false,
            false,
        ),
    ];

    for (index, (case, processes, with_group, is_refused)) in cases.iter().enumerate() {
        let created = format!("asg-processes-{index}");
        let mut create = json!({
            "applicationName": application,
            "deploymentGroupName": created,
            "serviceRoleArn": SERVICE_ROLE,
            "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": processes},
        });
        if *with_group {
            create["autoScalingGroups"] = json!(["asg-web"]);
            // The group the selector names is Amazon EC2 Auto Scaling's own
            // resource, created through that service before this call names it.
            emulator.given_auto_scaling_groups_of(&create).await;
        }

        if *is_refused {
            refused(
                &emulator,
                case,
                "CreateDeploymentGroup",
                create,
                "InvalidAutoScalingGroupProcessToSuspendException",
                NO_AUTO_SCALING_GROUP,
            )
            .await;
            let not_found = format!("No Deployment Group found for name: {created}");
            refused(
                &emulator,
                case,
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": created}),
                "DeploymentGroupDoesNotExistException",
                &not_found,
            )
            .await;
            continue;
        }

        let (status, body) = emulator.call("CreateDeploymentGroup", create).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
        let stored = emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": created}),
            )
            .await["deploymentGroupInfo"]
            .clone();
        assert_eq!(
            stored["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"], *processes,
            "case {case:?}: expected the stored group to carry the processes it was created with, \
             got {stored:?}"
        );
    }

    // The same reading at the operation that UPDATES a group: a group whose Auto
    // Scaling group the update removes may not keep asking for a suspension, and
    // one that has a group takes the processes.
    let group = "asg-processes-update";
    emulator.given_auto_scaling_group("asg-web").await;
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "autoScalingGroups": ["asg-web"],
            }),
        )
        .await;
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": ["Terminate"]},
            }),
        )
        .await;
    refused(
        &emulator,
        "an update that names processes while clearing the Auto Scaling groups",
        "UpdateDeploymentGroup",
        json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
            "autoScalingGroups": [],
            "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": ["AZRebalance"]},
        }),
        "InvalidAutoScalingGroupProcessToSuspendException",
        NO_AUTO_SCALING_GROUP,
    )
    .await;
    let stored = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone();
    assert_eq!(
        stored["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"],
        json!(["Terminate"]),
        "case \"a refused update\": expected the group to keep the processes it had, got {stored:?}"
    );
}

/// RULE: a name a request asks CodeDeploy to suspend has to be one of the four
/// processes it suspends during a deployment, and the refusal tells apart a process
/// Auto Scaling HAS but a deployment may not suspend from a name that is no process
/// at all — the reading a suspendable name in the wrong case gets, the names being
/// case sensitive.
///
/// Rows differ along the name sent: a suspendable one mis-cased, an Auto Scaling
/// process outside CodeDeploy's four, and a name no Auto Scaling group has.
#[tokio::test]
async fn a_process_name_outside_the_four_is_refused_with_the_reason_it_is_not_one() {
    let emulator = Emulator::new();
    let application = "asg-process-names";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let group = "asg-process-names-dg";
    emulator.given_auto_scaling_group("asg-web").await;
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "autoScalingGroups": ["asg-web"],
            }),
        )
        .await;

    // The valid values both sentences end with, in the order the model lists them
    // (`smithy_query(query="shape",shape="AutoScalingGroupProcess")`).
    let valid = "Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate.";

    // (case, the names the call sends, the opening of the sentence it earns)
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "a suspendable process in the wrong case",
            json!(["terminate"]),
            format!("Invalid Auto Scaling process names to suspend: 'terminate'. Process names \
                     are case sensitive. {valid}"),
        ),
        (
            "an Auto Scaling process a deployment may not suspend",
            json!(["Launch"]),
            format!(
                "These Auto Scaling processes cannot be suspended during a deployment: 'Launch'. \
                 {valid}"
            ),
        ),
        (
            "a name no Auto Scaling group has",
            json!(["Reboot"]),
            format!(
                "Invalid Auto Scaling process names to suspend: 'Reboot'. Process names are case \
                 sensitive. {valid}"
            ),
        ),
        (
            "a suspendable process beside one that may not be suspended",
            json!(["Terminate", "HealthCheck"]),
            format!(
                "These Auto Scaling processes cannot be suspended during a deployment: \
                 'HealthCheck'. {valid}"
            ),
        ),
    ];

    for (index, (case, processes, expected)) in cases.iter().enumerate() {
        for (operation, request) in [
            (
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": format!("{group}-{index}"),
                    "serviceRoleArn": SERVICE_ROLE,
                    "autoScalingGroups": ["asg-web"],
                    "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": processes},
                }),
            ),
            (
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": processes},
                }),
            ),
        ] {
            refused(
                &emulator,
                case,
                operation,
                request,
                "InvalidAutoScalingGroupProcessToSuspendException",
                expected,
            )
            .await;
        }
    }
}

/// RULE: a `blueGreenDeploymentConfiguration` a group would CARRY has to state a
/// `deploymentReadyOption` that can happen — when the replacement environment starts
/// taking traffic, and not an option that stops the deployment the instant it is
/// ready — so both operations that write a deployment group refuse one that does not
/// with `InvalidBlueGreenDeploymentConfigurationException`, and nothing is written.
///
/// Rows differ along which of the configuration's other options are filled in
/// (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`:
/// terminateBlueInstancesOnDeploymentSuccess, deploymentReadyOption,
/// greenFleetProvisioningOption), along the ready option's own action
/// (`DeploymentReadyAction`: CONTINUE_DEPLOYMENT | STOP_DEPLOYMENT) and wait, and
/// along the deployment style the call states.
#[tokio::test]
async fn a_blue_green_configuration_has_to_state_a_ready_option_that_can_happen() {
    let emulator = Emulator::new();
    let application = "blue-green-ready-option";
    let group = seeded_group(&emulator, application, "Server").await;

    let terminating = json!({
        "terminateBlueInstancesOnDeploymentSuccess": {
            "action": "TERMINATE",
            "terminationWaitTimeInMinutes": 30,
        }
    });
    let provisioning = json!({"greenFleetProvisioningOption": {"action": "DISCOVER_EXISTING"}});
    let ready = json!({
        "deploymentReadyOption": {"actionOnTimeout": "CONTINUE_DEPLOYMENT", "waitTimeInMinutes": 0}
    });

    // (case, the configuration the call carries, the style it states — null for
    // none, the sentence it is refused with)
    let cases: Vec<(&str, Value, Value, Option<&str>)> = vec![
        (
            "the termination option alone, under the blue/green style",
            terminating.clone(),
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            Some(DEPLOYMENT_READY_OPTION_REQUIRED),
        ),
        (
            // The member is absent whatever style stands beside it.
            "the termination option alone, under the in-place style",
            terminating.clone(),
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITHOUT_TRAFFIC_CONTROL"}),
            Some(DEPLOYMENT_READY_OPTION_REQUIRED),
        ),
        (
            "the provisioning option alone, under no stated style",
            provisioning.clone(),
            Value::Null,
            Some(DEPLOYMENT_READY_OPTION_REQUIRED),
        ),
        (
            "an all-empty configuration",
            json!({}),
            Value::Null,
            Some(DEPLOYMENT_READY_OPTION_REQUIRED),
        ),
        (
            "a ready option stopping the deployment after no wait",
            json!({
                "deploymentReadyOption": {
                    "actionOnTimeout": "STOP_DEPLOYMENT",
                    "waitTimeInMinutes": 0,
                }
            }),
            Value::Null,
            Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
        ),
        (
            // The wait carries the member's modelled default of 0, so an unstated
            // wait is a wait of none.
            "a ready option stopping the deployment with no wait stated",
            json!({"deploymentReadyOption": {"actionOnTimeout": "STOP_DEPLOYMENT"}}),
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
        ),
        (
            "a ready option stopping the deployment after one minute",
            json!({
                "deploymentReadyOption": {
                    "actionOnTimeout": "STOP_DEPLOYMENT",
                    "waitTimeInMinutes": 1,
                }
            }),
            Value::Null,
            None,
        ),
        (
            // The wait bounds the stopping action alone, so continuing after no
            // wait is what rerouting straight away IS.
            "the ready option alone, continuing after no wait",
            ready.clone(),
            Value::Null,
            None,
        ),
        (
            "every option the configuration holds",
            json!({
                "terminateBlueInstancesOnDeploymentSuccess": terminating
                    ["terminateBlueInstancesOnDeploymentSuccess"],
                "greenFleetProvisioningOption": provisioning["greenFleetProvisioningOption"],
                "deploymentReadyOption": ready["deploymentReadyOption"],
            }),
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            None,
        ),
    ];

    for (index, (case, configuration, style, expected)) in cases.iter().enumerate() {
        let created = format!("blue-green-ready-{index}");
        let mut create = json!({
            "applicationName": application,
            "deploymentGroupName": created,
            "serviceRoleArn": SERVICE_ROLE,
            "blueGreenDeploymentConfiguration": configuration,
        });
        if !style.is_null() {
            create["deploymentStyle"] = style.clone();
        }
        crate::codedeploy_lifecycle::require_platform_members("Server", &mut create);
        if let Some(message) = expected {
            refused(
                &emulator,
                case,
                "CreateDeploymentGroup",
                create,
                "InvalidBlueGreenDeploymentConfigurationException",
                message,
            )
            .await;
            let not_found = format!("No Deployment Group found for name: {created}");
            refused(
                &emulator,
                case,
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": created}),
                "DeploymentGroupDoesNotExistException",
                &not_found,
            )
            .await;
            refused(
                &emulator,
                case,
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "blueGreenDeploymentConfiguration": configuration,
                }),
                "InvalidBlueGreenDeploymentConfigurationException",
                message,
            )
            .await;
            let stored = emulator
                .ok(
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": group}),
                )
                .await["deploymentGroupInfo"]
                .clone();
            assert!(
                stored["blueGreenDeploymentConfiguration"].is_null(),
                "case {case:?}: expected the refused update to put no configuration on the group, \
                 got {stored:?}"
            );
            continue;
        }

        let (status, body) = emulator.call("CreateDeploymentGroup", create).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
        let stored = emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": created}),
            )
            .await["deploymentGroupInfo"]
            .clone();
        assert_eq!(
            stored["blueGreenDeploymentConfiguration"]["deploymentReadyOption"],
            configuration["deploymentReadyOption"],
            "case {case:?}: expected the stored configuration to carry the ready option it was \
             created with, got {stored:?}"
        );
    }
}

/// RULE: a filter member a request SENDS filters on something — one sent empty is
/// refused with the error that member models, rather than ignored and answered with
/// an unfiltered listing.
///
/// Rows differ along the operation and the member (`s3KeyPrefix` ->
/// `InvalidKeyPrefixFilterException`, `externalId` ->
/// `InvalidExternalIdException`), along what else the request filters on, and along
/// the form of the empty value.
#[tokio::test]
async fn a_filter_sent_empty_is_refused_rather_than_ignored() {
    let emulator = Emulator::new();
    let application = "empty-filters";
    let group = seeded_group(&emulator, application, "Server").await;
    emulator
        .ok(
            "RegisterApplicationRevision",
            json!({
                "applicationName": application,
                "revision": s3_revision(
                    json!({"bucket": "artifacts", "key": "prod/app.zip", "bundleType": "zip"}),
                ),
            }),
        )
        .await;

    // (case, the operation, the request, the error it earns, its sentence)
    let refusals: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "an empty key prefix alone",
            "ListApplicationRevisions",
            json!({"applicationName": application, "s3KeyPrefix": ""}),
            "InvalidKeyPrefixFilterException",
            "S3 object key prefix filter is specified but missing",
        ),
        (
            // The bucket the prefix filters within does not make an empty prefix
            // a prefix.
            "an empty key prefix beside a bucket",
            "ListApplicationRevisions",
            json!({"applicationName": application, "s3Bucket": "artifacts", "s3KeyPrefix": ""}),
            "InvalidKeyPrefixFilterException",
            "S3 object key prefix filter is specified but missing",
        ),
        (
            "an empty key prefix beside the other filters",
            "ListApplicationRevisions",
            json!({
                "applicationName": application,
                "s3Bucket": "artifacts",
                "s3KeyPrefix": "",
                "deployed": "ignore",
                "sortBy": "registerTime",
            }),
            "InvalidKeyPrefixFilterException",
            "S3 object key prefix filter is specified but missing",
        ),
        (
            "an empty external id alone",
            "ListDeployments",
            json!({"externalId": ""}),
            "InvalidExternalIdException",
            "External Id can not be empty.",
        ),
        (
            "an empty external id beside the deployment group pair",
            "ListDeployments",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "externalId": "",
            }),
            "InvalidExternalIdException",
            "External Id can not be empty.",
        ),
        (
            "an external id of nothing but space",
            "ListDeployments",
            json!({"externalId": "  "}),
            "InvalidExternalIdException",
            "External Id can not be empty.",
        ),
    ];

    for (case, operation, request, code, message) in refusals {
        refused(&emulator, case, operation, request, code, message).await;
    }

    // A filter that DOES state something is served and filters: rows differ along
    // the member and along whether the value matches anything.
    let served: Vec<(&str, &str, Value, &str, usize)> = vec![
        (
            "a key prefix the registered revision is under",
            "ListApplicationRevisions",
            json!({"applicationName": application, "s3Bucket": "artifacts", "s3KeyPrefix": "prod/"}),
            "revisions",
            1,
        ),
        (
            "a key prefix nothing is under",
            "ListApplicationRevisions",
            json!({
                "applicationName": application,
                "s3Bucket": "artifacts",
                "s3KeyPrefix": "staging/",
            }),
            "revisions",
            0,
        ),
        (
            "no key prefix at all, so nothing is filtered",
            "ListApplicationRevisions",
            json!({"applicationName": application}),
            "revisions",
            1,
        ),
        (
            "an external id no deployment is linked to",
            "ListDeployments",
            json!({"externalId": "stack/never-linked"}),
            "deployments",
            0,
        ),
        (
            "no external id at all, so nothing is filtered",
            "ListDeployments",
            json!({}),
            "deployments",
            0,
        ),
    ];

    for (case, operation, request, member, expected) in served {
        let body = emulator.ok(operation, request).await;
        let listed = body[member].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed.len(),
            expected,
            "case {case:?}: expected {expected} entries from {operation}, got {listed:?}"
        );
    }
}

/// RULE: the per-zone minimum healthy hosts of a `zonalConfig` stated as
/// `FLEET_PERCENT` is a share of ONE Availability Zone that must remain available,
/// so it has to be positive and below 100 — every other value is refused with
/// `InvalidZonalDeploymentConfigurationException` and no configuration is created.
///
/// Rows cover each published bound and one past it on each side
/// (`smithy_query(query="shape",shape="MinimumHealthyHostsPerZone")`, whose `type`
/// is `MinimumHealthyHostsPerZoneType`: HOST_COUNT | FLEET_PERCENT).
#[tokio::test]
async fn a_per_zone_percentage_has_to_be_positive_and_below_a_hundred() {
    let emulator = Emulator::new();

    // (case, the per-zone value, whether it is refused)
    let cases: Vec<(&str, i64, bool)> = vec![
        ("the lowest share there is", 1, false),
        ("half of the zone", 50, false),
        ("one inside the top bound", 99, false),
        ("nothing of the zone", 0, true),
        ("the whole zone", 100, true),
        ("one past the top bound", 101, true),
        ("far past the top bound", 10_000, true),
        ("one below the bottom bound", -1, true),
        ("far below the bottom bound", -4_096, true),
    ];

    for (index, (case, value, is_refused)) in cases.iter().enumerate() {
        let name = format!("per-zone-percent-{index}");
        let request = json!({
            "deploymentConfigName": name,
            "computePlatform": "Server",
            "zonalConfig": {
                "monitorDurationInSeconds": 60,
                "minimumHealthyHostsPerZone": {"type": "FLEET_PERCENT", "value": value},
            },
        });

        if *is_refused {
            refused(
                &emulator,
                case,
                "CreateDeploymentConfig",
                request,
                "InvalidZonalDeploymentConfigurationException",
                PER_ZONE_PERCENT_OUT_OF_RANGE,
            )
            .await;
            // The configuration the refused create would have made does not exist.
            let not_found = format!("No deployment configuration found for name: {name}");
            refused(
                &emulator,
                case,
                "GetDeploymentConfig",
                json!({"deploymentConfigName": name}),
                "DeploymentConfigDoesNotExistException",
                &not_found,
            )
            .await;
            continue;
        }

        let (status, body) = emulator.call("CreateDeploymentConfig", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the configuration to be created, got {status} with {body:?}"
        );
        let read = emulator
            .ok("GetDeploymentConfig", json!({"deploymentConfigName": name}))
            .await;
        let stored = &read["deploymentConfigInfo"]["zonalConfig"]["minimumHealthyHostsPerZone"];
        assert_eq!(
            (stored["type"].as_str(), stored["value"].as_i64()),
            (Some("FLEET_PERCENT"), Some(*value)),
            "case {case:?}: expected the per-zone pair to read back, got {read:?}"
        );
    }

    // A per-zone minimum stated as a COUNT of instances is a different setting and
    // keeps its own reading: a count carries no percentage bound.
    let name = "per-zone-host-count";
    emulator
        .ok(
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": name,
                "computePlatform": "Server",
                "zonalConfig": {"minimumHealthyHostsPerZone": {"type": "HOST_COUNT", "value": 100}},
            }),
        )
        .await;
    let read = emulator
        .ok("GetDeploymentConfig", json!({"deploymentConfigName": name}))
        .await;
    let stored = &read["deploymentConfigInfo"]["zonalConfig"]["minimumHealthyHostsPerZone"];
    assert_eq!(
        (stored["type"].as_str(), stored["value"].as_i64()),
        (Some("HOST_COUNT"), Some(100)),
        "case \"a per-zone count of a hundred instances\": expected it to read back, got {read:?}"
    );
}

/// The longest wait a zonal monitor duration may describe, in seconds: twelve
/// hours, which the sentence a longer one is refused with states.
const MAX_MONITOR_DURATION_SECONDS: i64 = 12 * 60 * 60;

/// The sentence a zonal monitor duration outside the wait it can describe is
/// refused with: fixed text but for the member it is about.
fn monitor_duration_out_of_range(member: &str) -> String {
    format!(
        "The value of the '{member}' setting must not be negative and must not exceed 12 hours."
    )
}

/// RULE: each monitor duration a `zonalConfig` states is a wait CodeDeploy performs
/// between Availability Zones, so it can be neither negative nor longer than the
/// service waits at all — twelve hours — and one outside that is refused with
/// `InvalidZonalDeploymentConfigurationException` naming the setting.
///
/// Rows cover both durations the configuration carries
/// (`smithy_query(query="shape",shape="ZonalConfig")`:
/// firstZoneMonitorDurationInSeconds, monitorDurationInSeconds), each on its
/// published bounds and one past them on each side.
#[tokio::test]
async fn a_zonal_monitor_duration_has_to_be_a_wait_the_service_performs() {
    let emulator = Emulator::new();

    for member in ["firstZoneMonitorDurationInSeconds", "monitorDurationInSeconds"] {
        // (case, the duration the configuration states, whether it is refused)
        let cases: Vec<(&str, i64, bool)> = vec![
            ("no wait at all", 0, false),
            ("a minute", 60, false),
            ("the longest wait there is", MAX_MONITOR_DURATION_SECONDS, false),
            (
                "one second past the longest wait",
                MAX_MONITOR_DURATION_SECONDS + 1,
                true,
            ),
            ("a week", 7 * 24 * 60 * 60, true),
            ("one second below zero", -1, true),
            ("far below zero", -4_096, true),
        ];

        for (index, (case, seconds, is_refused)) in cases.iter().enumerate() {
            let name = format!("zonal-{member}-{index}");
            let case = format!("{case} as {member}");
            let request = json!({
                "deploymentConfigName": name,
                "computePlatform": "Server",
                "zonalConfig": {member: seconds},
            });

            if *is_refused {
                refused(
                    &emulator,
                    &case,
                    "CreateDeploymentConfig",
                    request,
                    "InvalidZonalDeploymentConfigurationException",
                    &monitor_duration_out_of_range(member),
                )
                .await;
                let not_found = format!("No deployment configuration found for name: {name}");
                refused(
                    &emulator,
                    &case,
                    "GetDeploymentConfig",
                    json!({"deploymentConfigName": name}),
                    "DeploymentConfigDoesNotExistException",
                    &not_found,
                )
                .await;
                continue;
            }

            let (status, body) = emulator.call("CreateDeploymentConfig", request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the configuration to be created, got {status} with \
                 {body:?}"
            );
            let read = emulator
                .ok("GetDeploymentConfig", json!({"deploymentConfigName": name}))
                .await;
            assert_eq!(
                read["deploymentConfigInfo"]["zonalConfig"][member].as_i64(),
                Some(*seconds),
                "case {case:?}: expected the duration to read back, got {read:?}"
            );
        }
    }
}
