// SPDX-License-Identifier: CC0-1.0

//! How `UpdateDeploymentGroup` WORDS a request member CodeDeploy will not take,
//! driven over the wire through the same front door a client uses (the harness in
//! [`crate::codedeploy_lifecycle`]).
//!
//! The rule every case here checks: a member the service refuses is answered with
//! the modelled error shape the operation declares for THAT member, carrying that
//! error's own sentence for the constraint the value failed — about the kind of
//! name or the kind of value, never an echo of the value and the constraint
//! expression, and never a generic `ValidationException`.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The service role the group here is created with.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The application and group every case addresses.
const APPLICATION: &str = "refusal-sentences";
/// See [`APPLICATION`].
const GROUP: &str = "refusal-sentences-dg";

/// The modelled maximum length of a `DeploymentGroupName` and of a
/// `DeploymentConfigName` (`smithy_query(query="operation",
/// operation="UpdateDeploymentGroup")`: both len 1..100).
///
/// Deliberately a second copy of the model's figure: the sentences below state
/// the published limit, so reading it out of the implementation would make this
/// suite agree with whatever the service happens to say.
const MAX_NAME_LENGTH: usize = 100;

/// The sentence `InvalidDeploymentGroupNameException` carries for a name outside
/// the character set `DeploymentGroupName`'s modelled pattern admits
/// (`^[A-Za-z0-9+=,.@_-]*$`).
const GROUP_NAME_CHARACTERS: &str = "Deployment Group name contains invalid characters.";

/// The sentence `InvalidDeploymentConfigNameException` carries for a name outside
/// the character set `DeploymentConfigName`'s modelled pattern admits (the same
/// pattern).
const CONFIG_NAME_CHARACTERS: &str = "Deployment Config name contains invalid characters.";

/// One row: the case name, the members written over the update request, the error
/// code it earns and the sentence that error states.
type RefusalCase<'a> = (&'a str, Value, &'a str, String);

/// Create the application and the group every case addresses.
async fn seed(emulator: &Emulator) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": APPLICATION, "computePlatform": "Server"}),
        )
        .await;
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": APPLICATION,
                "deploymentGroupName": GROUP,
                "serviceRoleArn": ROLE,
            }),
        )
        .await;
}

/// RULE: a name or a value `UpdateDeploymentGroup` will not take is refused with
/// the modelled error for that member, stating the constraint it failed in that
/// error's own words.
///
/// Rows differ along what the rule generalises over: WHICH member carried the
/// value (the group's current name, its rename target, the deployment
/// configuration, each member of the deployment style), WHICH constraint it
/// failed (character set, maximum length, value set), and — within the character
/// set — which character outside it the name carries and where it sits.
#[tokio::test]
async fn a_refused_member_states_the_constraint_it_failed() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let too_long = "n".repeat(MAX_NAME_LENGTH + 1);
    // The published value sets of the two deployment-style members
    // (`smithy_query(query="shape",shape="DeploymentType,DeploymentOption")`),
    // written out here so the sentences state the model's values rather than the
    // service's.
    let types = "IN_PLACE or BLUE_GREEN";
    let options = "WITH_TRAFFIC_CONTROL or WITHOUT_TRAFFIC_CONTROL";
    let cases: Vec<RefusalCase<'_>> = vec![
        (
            "the rename target carries a separator",
            json!({"newDeploymentGroupName": format!("{GROUP}/renamed")}),
            "InvalidDeploymentGroupNameException",
            GROUP_NAME_CHARACTERS.to_string(),
        ),
        (
            "the rename target carries a space",
            json!({"newDeploymentGroupName": "renamed group"}),
            "InvalidDeploymentGroupNameException",
            GROUP_NAME_CHARACTERS.to_string(),
        ),
        (
            "the current name leads with a character outside the set",
            json!({"currentDeploymentGroupName": "*leading"}),
            "InvalidDeploymentGroupNameException",
            GROUP_NAME_CHARACTERS.to_string(),
        ),
        (
            "the current name carries a non-ASCII letter",
            json!({"currentDeploymentGroupName": "caf\u{e9}"}),
            "InvalidDeploymentGroupNameException",
            GROUP_NAME_CHARACTERS.to_string(),
        ),
        (
            "the rename target is one character past the limit",
            json!({"newDeploymentGroupName": too_long.clone()}),
            "InvalidDeploymentGroupNameException",
            format!("Deployment Group names have a maximum length of {MAX_NAME_LENGTH}."),
        ),
        (
            "the configuration name carries a space",
            json!({"deploymentConfigName": "CodeDeployDefault OneAtATime"}),
            "InvalidDeploymentConfigNameException",
            CONFIG_NAME_CHARACTERS.to_string(),
        ),
        (
            "the configuration name carries a slash",
            json!({"deploymentConfigName": "CodeDeployDefault/OneAtATime"}),
            "InvalidDeploymentConfigNameException",
            CONFIG_NAME_CHARACTERS.to_string(),
        ),
        (
            "the configuration name is one character past the limit",
            json!({"deploymentConfigName": too_long.clone()}),
            "InvalidDeploymentConfigNameException",
            format!("Deployment configuration names have a maximum length of {MAX_NAME_LENGTH}"),
        ),
        (
            "a deployment type outside the value set",
            json!({"deploymentStyle": {"deploymentType": "ROLLING"}}),
            "InvalidDeploymentStyleException",
            format!("Deployment type can only be {types}"),
        ),
        (
            "a deployment type in the wrong case",
            json!({"deploymentStyle": {"deploymentType": "in_place"}}),
            "InvalidDeploymentStyleException",
            format!("Deployment type can only be {types}"),
        ),
        (
            "a deployment option outside the value set",
            json!({"deploymentStyle": {
                "deploymentType": "IN_PLACE",
                "deploymentOption": "WITH_TRAFFIC_MIRRORING",
            }}),
            "InvalidDeploymentStyleException",
            format!("Deployment option can only be {options}"),
        ),
    ];

    for (case, patch, code, sentence) in &cases {
        let mut request = json!({
            "applicationName": APPLICATION,
            "currentDeploymentGroupName": GROUP,
        });
        for (member, value) in patch.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} and {body:?}"
        );
        let answered = error_code(&body);
        assert_eq!(
            answered, *code,
            "case {case:?}: expected {code}, got {answered} and {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(sentence.as_str()),
            "case {case:?}: expected the sentence {sentence:?}, got {body:?}"
        );
    }
}

/// RULE: a name AT the published limit, and a style naming only published values,
/// are accepted — the refusals above are about the values outside the published
/// bounds, not about the members carrying them.
#[tokio::test]
async fn a_value_inside_the_published_bounds_is_taken() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let at_the_limit = "n".repeat(MAX_NAME_LENGTH);
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": APPLICATION,
                "currentDeploymentGroupName": GROUP,
                "newDeploymentGroupName": at_the_limit,
                "deploymentStyle": {
                    "deploymentType": "IN_PLACE",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                // The style this update names routes the deployment's traffic
                // behind a load balancer, so it names one: a group routing traffic
                // behind a load balancer it does not name is refused.
                "loadBalancerInfo": crate::codedeploy_lifecycle::traffic_control_load_balancer(),
            }),
        )
        .await;

    let info = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": APPLICATION, "deploymentGroupName": at_the_limit}),
        )
        .await["deploymentGroupInfo"]
        .clone();
    assert_eq!(
        info["deploymentGroupName"].as_str(),
        Some(at_the_limit.as_str()),
        "case {at_the_limit:?}: expected the renamed group to read back, got {info:?}"
    );
}
