// SPDX-License-Identifier: CC0-1.0

//! What a CodeDeploy input member outside the value set its ENUMERATED type
//! declares is refused with, driven over the wire.
//!
//! The rule under test: such a value is refused 400 with the modelled error the
//! operation declares for that member's domain — never a generic
//! `ValidationException` — and worded with the sentence that error owns, which is
//! fixed text carrying only what the request itself stated and never a Smithy member
//! path, the constraint it failed or the model's value set.
//!
//! Each table spans the class the rule generalises over: WHICH member carried the
//! value (a scalar, an element of a list, a member of a structure nested in a
//! structure, one nested in a list of lists), WHICH operation carried the member —
//! two of them take the same revision, two the same compute platform, two the same
//! rollback configuration — and WHAT the value was (a value the service does not
//! have, one it has in another case, one it keeps for itself). Every row's
//! expectation is BUILT from that row's own request rather than copied from a
//! recording.
//!
//! The wire plumbing is the lifecycle suite's shared harness
//! (`tests/all/codedeploy_lifecycle.rs`).

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, require_platform_members, s3_revision, seeded_group, Emulator,
};

/// An IAM role ARN, the shape `CreateDeploymentGroup` takes.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The `$.message` of a refused call.
fn message(body: &Value, case: &str) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a string $.message, got {body}"))
        .to_string()
}

/// Call `operation`, require HTTP 400 with `code`, and answer the message.
async fn refused(
    emulator: &Emulator,
    operation: &str,
    request: Value,
    code: &str,
    case: &str,
) -> String {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        code,
        "case {case:?}: expected {code} from {operation}, got {body:?}"
    );
    message(&body, case)
}

/// A revision stored in Amazon S3 whose bundle is named `bundle_type`.
fn revision_bundled_as(bundle_type: &str) -> Value {
    let mut revision = s3_revision("enum-bucket", "enum-key");
    revision["s3Location"]["bundleType"] = json!(bundle_type);
    revision
}

/// RULE: a value outside an enumerated member's value set is refused with that
/// member's own modelled error, worded with that error's own sentence.
#[tokio::test]
async fn an_enum_member_outside_its_set_states_its_own_errors_sentence() {
    let emulator = Emulator::new();
    let application = "enum-sentences";
    let group = seeded_group(&emulator, application, "Server").await;

    // (case, operation, request, the modelled error, the sentence it states)
    let cases: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "an event that triggers no automatic rollback",
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "autoRollbackConfiguration": {
                    "enabled": true,
                    "events": ["DEPLOYMENT_FAILURE", "DEPLOYMENT_TIMEOUT"],
                },
            }),
            "InvalidAutoRollbackConfigException",
            "Invalid autoRollback event: \"DEPLOYMENT_TIMEOUT\"".to_string(),
        ),
        (
            // The same member on the operation that CONFIGURES the rollback for a
            // whole deployment group: one member, one rule, one sentence.
            "an event named in the wrong case, on a group's create",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-rollback",
                "serviceRoleArn": SERVICE_ROLE,
                "autoRollbackConfiguration": {
                    "enabled": true,
                    "events": ["deployment_stop_on_alarm"],
                },
            }),
            "InvalidAutoRollbackConfigException",
            "Invalid autoRollback event: \"deployment_stop_on_alarm\"".to_string(),
        ),
        (
            "a wait a deployment is never held in",
            "ContinueDeployment",
            json!({"deploymentId": "d-ABCDEFGHI", "deploymentWaitType": "IDLE_WAIT"}),
            "InvalidDeploymentWaitTypeException",
            "Deployment Wait Type: IDLE_WAIT is invalid".to_string(),
        ),
        (
            "a wait named in the wrong case",
            "ContinueDeployment",
            json!({"deploymentId": "d-ABCDEFGHI", "deploymentWaitType": "ready_wait"}),
            "InvalidDeploymentWaitTypeException",
            "Deployment Wait Type: ready_wait is invalid".to_string(),
        ),
        (
            "a compute platform the service runs, in the wrong case",
            "CreateApplication",
            json!({"applicationName": "enum-platform", "computePlatform": "lambda"}),
            "InvalidComputePlatformException",
            "ComputePlatform 'lambda' is not valid. Valid values are [Server, Lambda, ECS, \
             Kubernetes]"
                .to_string(),
        ),
        (
            "a compute platform the service does not run at all",
            "CreateApplication",
            json!({"applicationName": "enum-platform-2", "computePlatform": "Windows"}),
            "InvalidComputePlatformException",
            "ComputePlatform 'Windows' is not valid. Valid values are [Server, Lambda, ECS, \
             Kubernetes]"
                .to_string(),
        ),
        (
            // The same member on the operation that creates a DEPLOYMENT
            // CONFIGURATION.
            "a compute platform on a deployment configuration",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-platform-config",
                "computePlatform": "Container",
            }),
            "InvalidComputePlatformException",
            "ComputePlatform 'Container' is not valid. Valid values are [Server, Lambda, ECS, \
             Kubernetes]"
                .to_string(),
        ),
        (
            "a revision bundled as something the service does not unpack",
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": revision_bundled_as("rar"),
            }),
            "InvalidRevisionException",
            "BundleType must be either tar, zip or tgz".to_string(),
        ),
        (
            // The same revision member on the operation that REGISTERS one: the
            // sentence is about the bundle, so neither the operation nor the value
            // stands in it.
            "a revision registered with another archive format as its bundle",
            "RegisterApplicationRevision",
            json!({
                "applicationName": application,
                "revision": revision_bundled_as("7z"),
            }),
            "InvalidRevisionException",
            "BundleType must be either tar, zip or tgz".to_string(),
        ),
        (
            "a minimum healthy hosts type the predefined configurations use",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-healthy-hosts",
                "minimumHealthyHosts": {"type": "MOST_CONCURRENCY", "value": 1},
            }),
            "InvalidMinimumHealthyHostValueException",
            "MOST_CONCURRENCY type is reserved for predefined deployment configurations"
                .to_string(),
        ),
        (
            // The same type, one structure deeper: per Availability Zone, which is
            // a member of the ZONAL configuration — so it is that object the
            // refusal is about, and the service names the setting rather than the
            // value it was given.
            "the per-zone type of a zonal configuration",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-healthy-hosts-zonal",
                "minimumHealthyHosts": {"type": "HOST_COUNT", "value": 1},
                "zonalConfig": {
                    "minimumHealthyHostsPerZone": {"type": "MOST_CONCURRENCY", "value": 1},
                },
            }),
            "InvalidZonalDeploymentConfigurationException",
            "The 'Type' value specified for the 'Minimum healthy hosts per zone' setting is not \
             valid."
                .to_string(),
        ),
        (
            "a way of shifting traffic the service does not have",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-traffic-routing-type",
                "trafficRoutingConfig": {"type": "TimeBasedStepwise"},
            }),
            "InvalidTrafficRoutingConfigurationException",
            "Unknown traffic routing type TimeBasedStepwise".to_string(),
        ),
        (
            "a mode no deployment runs in",
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentMode": "RESTARTED",
            }),
            "InvalidInputException",
            "RESTARTED is not a valid deploymentMode. Valid values are STANDARD and RESTART."
                .to_string(),
        ),
        (
            "a mode named in the wrong case",
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentMode": "standard",
            }),
            "InvalidInputException",
            "standard is not a valid deploymentMode. Valid values are STANDARD and RESTART."
                .to_string(),
        ),
        (
            "a tag part the service does not filter instances on",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-tag-filter",
                "serviceRoleArn": SERVICE_ROLE,
                "ec2TagFilters": [{"Key": "Name", "Value": "web", "Type": "KEY_OR_VALUE"}],
            }),
            "InvalidEC2TagException",
            "Unknown EC2 Tag Filter type provided:KEY_OR_VALUE".to_string(),
        ),
        (
            // The same filter, stated as a tag SET of tag lists and in the wrong
            // case: one member, one rule, one sentence.
            "the same, in a tag set and in the wrong case",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-tag-set",
                "serviceRoleArn": SERVICE_ROLE,
                "ec2TagSet": {"ec2TagSetList": [[
                    {"Key": "Name", "Value": "web", "Type": "key_and_value"},
                ]]},
            }),
            "InvalidEC2TagException",
            "Unknown EC2 Tag Filter type provided:key_and_value".to_string(),
        ),
        (
            "a way of provisioning a replacement environment the service has not",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-green-fleet",
                "serviceRoleArn": SERVICE_ROLE,
                "blueGreenDeploymentConfiguration": {
                    "deploymentReadyOption": {
                        "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                        "waitTimeInMinutes": 0,
                    },
                    "greenFleetProvisioningOption": {"action": "COPY_EXISTING"},
                },
            }),
            "InvalidBlueGreenDeploymentConfigurationException",
            "Invalid green fleet provisioning action: \"COPY_EXISTING\"".to_string(),
        ),
        (
            "an action on the replacement environment's readiness that none takes",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-ready-option",
                "serviceRoleArn": SERVICE_ROLE,
                "blueGreenDeploymentConfiguration": {
                    "deploymentReadyOption": {
                        "actionOnTimeout": "PAUSE_DEPLOYMENT",
                        "waitTimeInMinutes": 5,
                    },
                },
            }),
            "InvalidBlueGreenDeploymentConfigurationException",
            "Deployment ready option action can only be CONTINUE_DEPLOYMENT or STOP_DEPLOYMENT. \
             You entered PAUSE_DEPLOYMENT"
                .to_string(),
        ),
        (
            "an event the service publishes no notification for",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-sentences-trigger",
                "serviceRoleArn": SERVICE_ROLE,
                "triggerConfigurations": [{
                    "triggerName": "all",
                    "triggerTargetArn": "arn:aws:sns:us-east-1:123456789012:deployments",
                    "triggerEvents": ["DeploymentStart", "DeploymentBegin"],
                }],
            }),
            "InvalidTriggerConfigException",
            "Invalid Trigger event type".to_string(),
        ),
    ];

    for (case, operation, request, code, expected) in cases {
        let actual = refused(&emulator, operation, request, code, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("constraint") && !actual.contains("validation error"),
            "case {case:?}: expected the error's own sentence rather than the constraint \
             validator's clause, got {actual:?}"
        );
    }
}

/// RULE: the sentence an original-environment action outside its value set earns
/// names both actions a successful blue/green deployment can take, the action the
/// request stated, and THE COMPUTE PLATFORM THE DEPLOYMENT GROUP RUNS ON — which is
/// the application's, read from this service's own records.
#[tokio::test]
async fn a_blue_green_termination_action_names_the_groups_compute_platform() {
    let emulator = Emulator::new();
    // Rows differ along the platform the group's application runs on — each
    // platform whose groups may carry the configuration at all — and along the
    // action the request stated.
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "an action no deployment takes, on the instance platform",
            "Server",
            "DESTROY",
            "SERVER",
        ),
        (
            "an action named in the wrong case, on the instance platform",
            "Server",
            "terminate",
            "SERVER",
        ),
        (
            "an action no deployment takes, on the container platform",
            "ECS",
            "DESTROY",
            "ECS",
        ),
    ];

    for (index, (case, platform, action, named_platform)) in cases.iter().enumerate() {
        let application = format!("enum-blue-green-{index}");
        emulator
            .ok(
                "CreateApplication",
                json!({"applicationName": application, "computePlatform": platform}),
            )
            .await;
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": format!("{application}-dg"),
            "serviceRoleArn": SERVICE_ROLE,
            "blueGreenDeploymentConfiguration": {
                "terminateBlueInstancesOnDeploymentSuccess": {
                    "action": action,
                    "terminationWaitTimeInMinutes": 5,
                },
                "deploymentReadyOption": {
                    "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                    "waitTimeInMinutes": 0,
                },
            },
        });
        require_platform_members(platform, &mut request);
        let expected = format!(
            "Target termination action can only be either KEEP_ALIVE or TERMINATE and not \
             {action} for the {named_platform} blue green deployment."
        );
        let actual = refused(
            &emulator,
            "CreateDeploymentGroup",
            request,
            "InvalidBlueGreenDeploymentConfigurationException",
            case,
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE, read as the CODE alone: whichever enumerated member carried the value, the
/// refusal names the modelled error of that member's domain rather than a generic
/// `ValidationException` no operation models — so a client branching on the code
/// takes the right branch even where the error states no sentence of its own.
#[tokio::test]
async fn every_enum_member_refusal_carries_a_modelled_error_code() {
    let emulator = Emulator::new();
    let application = "enum-codes";
    seeded_group(&emulator, application, "Server").await;

    // Rows span the member groups a deployment group's and a deployment's inputs
    // carry an enumerated value under, each with the error the operations carrying
    // it declare (see the crate root's OPERATIONS.md).
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the instance tags a group selects its instances by, in a tag set",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-codes-tag-set",
                "serviceRoleArn": SERVICE_ROLE,
                "ec2TagSet": {"ec2TagSetList": [[
                    {"Key": "Name", "Value": "web", "Type": "KEY_OR_VALUE"},
                ]]},
            }),
            "InvalidEC2TagException",
        ),
        (
            // A minimum-healthy-hosts type the service does not have AT ALL is not
            // the reserved one the sentence above is about, so this refusal keeps
            // the clause naming the member — under the member's own error all the
            // same.
            "a minimum healthy hosts type the service does not have at all",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-codes-healthy-hosts",
                "minimumHealthyHosts": {"type": "HOST_PERCENT", "value": 1},
            }),
            "InvalidMinimumHealthyHostValueException",
        ),
    ];

    for (case, operation, request, code) in cases {
        let (status, body) = emulator.call(operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected 400 {code} from {operation}, got {status} {body:?}"
        );
    }
}

/// RULE: the modelled error for the instances a blue/green deployment takes as its
/// replacement environment carries NO sentence at all, so the response states that
/// error and nothing else — neither the constraint validator's clause nor an empty
/// message of its own.
#[tokio::test]
async fn the_replacement_environment_error_states_no_sentence() {
    let emulator = Emulator::new();
    let application = "enum-target-instances";
    let group = seeded_group(&emulator, application, "Server").await;

    // Rows differ along WHICH member of the replacement environment carried the
    // value and how deeply it was nested: the tag filters it selects instances by,
    // and a tag set of such lists.
    let cases: Vec<(&str, Value)> = vec![
        (
            "the tag filters it selects instances by",
            json!({"tagFilters": [{"Key": "Name", "Value": "web", "Type": "KEY_OR_VALUE"}]}),
        ),
        (
            "a tag set of tag lists",
            json!({"ec2TagSet": {"ec2TagSetList": [[
                {"Key": "Name", "Value": "web", "Type": "KEY_VALUE"},
            ]]}}),
        ),
    ];

    for (case, target_instances) in cases {
        let (status, body) = emulator
            .call(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "targetInstances": target_instances,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidTargetInstancesException"),
            "case {case:?}: expected 400 InvalidTargetInstancesException, got {status} {body:?}"
        );
        assert!(
            body.get("message").is_none() && body.get("Message").is_none(),
            "case {case:?}: expected the error to carry no sentence, got {body:?}"
        );
    }
}

/// RULE, the other side of the same one: a value the enumerated member DOES list is
/// no refusal at all, so the rule above cannot be satisfied by refusing the member
/// outright.
#[tokio::test]
async fn a_value_the_set_lists_is_served() {
    let emulator = Emulator::new();
    let application = "enum-accepted";
    let group = seeded_group(&emulator, application, "Server").await;

    // Rows carry, for the members the tables above refuse, a value the model's own
    // value set lists: every event that does trigger a rollback, an archive the
    // bundle sentence names, a type a caller may set, and an action a successful
    // blue/green deployment takes.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "every event that does trigger an automatic rollback",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": format!("{group}-rollback"),
                "serviceRoleArn": SERVICE_ROLE,
                "autoRollbackConfiguration": {
                    "enabled": true,
                    "events": [
                        "DEPLOYMENT_FAILURE",
                        "DEPLOYMENT_STOP_ON_ALARM",
                        "DEPLOYMENT_STOP_ON_REQUEST",
                    ],
                },
            }),
        ),
        (
            "a revision bundled as a compressed tar archive",
            "RegisterApplicationRevision",
            json!({
                "applicationName": application,
                "revision": revision_bundled_as("tgz"),
            }),
        ),
        (
            "a minimum healthy hosts type a caller may set",
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": "enum-accepted-config",
                "minimumHealthyHosts": {"type": "FLEET_PERCENT", "value": 75},
            }),
        ),
        (
            "an original-environment action a successful deployment takes",
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "enum-accepted-group",
                "serviceRoleArn": SERVICE_ROLE,
                "blueGreenDeploymentConfiguration": {
                    "terminateBlueInstancesOnDeploymentSuccess": {
                        "action": "KEEP_ALIVE",
                        "terminationWaitTimeInMinutes": 5,
                    },
                    "deploymentReadyOption": {
                        "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                        "waitTimeInMinutes": 0,
                    },
                },
            }),
        ),
    ];

    for (case, operation, request) in cases {
        let (status, body) = emulator.call(operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to be served, got {status} {body:?}"
        );
    }
}
