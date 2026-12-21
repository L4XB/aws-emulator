// SPDX-License-Identifier: CC0-1.0

//! The MANAGED LAUNCH HOOK CodeDeploy keeps on the Auto Scaling groups a deployment
//! group deploys to, and the SERVICE ROLE that hook is kept under — driven over the
//! wire with IAM and Amazon EC2 Auto Scaling mounted beside CodeDeploy on one
//! engine.
//!
//! RULE under test: a deployment group that names Auto Scaling groups is one
//! CodeDeploy wires a lifecycle hook onto, and it does so AS the group's
//! `serviceRoleArn`. So:
//!
//! * a call that would wire such a group is refused with the modelled
//!   `InvalidRoleException` (HTTP 400) — "if an Auto Scaling group was specified,
//!   the specified service role does not grant the appropriate permissions to
//!   Amazon EC2 Auto Scaling"
//!   (`smithy_query(query="shape",shape="InvalidRoleException")`) — when the
//!   identity policies in force on that role do not grant it an Auto Scaling
//!   lifecycle-hook call the managed hook costs, naming the role and that
//!   operation; nothing is stored and no hook is installed;
//! * a call whose role IS granted them is served, and the Auto Scaling group then
//!   HOLDS one hook — read back through that service's own
//!   `DescribeLifecycleHooks` — which the deployment group reports under
//!   `AutoScalingGroup$hook`;
//! * the hook follows the wiring: an update that moves the deployment group onto
//!   another Auto Scaling group takes the hook with it, and deleting the deployment
//!   group removes it.
//!
//! The role, its policies and the Auto Scaling groups all belong to other services,
//! so every one of them is created and read through that service's own front door;
//! nothing reaches into any store.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, given_role, trust_policy, xml_field, Emulator};

/// The service principal a CodeDeploy service role has to trust.
const SERVICE_PRINCIPAL: &str = "codedeploy.amazonaws.com";

/// The transition the managed launch hook acts on, as Amazon EC2 Auto Scaling names
/// it ("to create a lifecycle hook for scale-out events, specify
/// autoscaling:EC2_INSTANCE_LAUNCHING").
const LAUNCH_TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The fixed part of the name CodeDeploy gives the hook it installs.
const HOOK_NAME_PREFIX: &str = "CodeDeploy-managed-automatic-launch-deployment-hook";

/// The sentence a call whose service role is not granted `action` is refused with.
fn missing_permission(role_arn: &str, action: &str) -> String {
    format!(
        "The service role {role_arn} doesn't have permission to perform the following \
         operation: {action}"
    )
}

/// One policy document with every statement `statements` names, in that order.
fn policy_of(statements: &[Value]) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// A statement of `effect` over `actions` and `resources`.
fn statement(effect: &str, actions: &[&str], resources: &[&str]) -> Value {
    json!({"Effect": effect, "Action": actions, "Resource": resources})
}

/// Embed `document` in the role named `name` as its inline policy, through IAM's own
/// `PutRolePolicy`, so what CodeDeploy evaluates is the very document IAM stored.
async fn put_role_policy(emulator: &Emulator, name: &str, document: &str) {
    let (status, body) = emulator
        .iam_query(
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "deployment-permissions"),
                ("PolicyDocument", document),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: PutRolePolicy must succeed, got {status} with {body}"
    );
}

/// Create a role that trusts CodeDeploy carrying `document` as an inline policy,
/// answering the ARN IAM persisted for it.
async fn given_role_with_policy(emulator: &Emulator, name: &str, document: &str) -> String {
    let role = given_role(emulator, name, &trust_policy(SERVICE_PRINCIPAL)).await;
    put_role_policy(emulator, name, document).await;
    role
}

/// The ARN Amazon EC2 Auto Scaling holds for the group `name`, read through its own
/// `DescribeAutoScalingGroups` — the resource a policy scoped to that one group
/// names.
async fn auto_scaling_group_arn(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .auto_scaling_query(
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: DescribeAutoScalingGroups must succeed, got {status} with {body}"
    );
    xml_field(&body, "AutoScalingGroupARN")
        .unwrap_or_else(|| panic!("setup {name:?}: no AutoScalingGroupARN in {body}"))
}

/// The lifecycle hooks the Auto Scaling group `name` holds, as that service's own
/// `DescribeLifecycleHooks` answers them.
async fn hooks_of(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .auto_scaling_query("DescribeLifecycleHooks", &[("AutoScalingGroupName", name)])
        .await;
    assert_eq!(
        status, 200,
        "DescribeLifecycleHooks for {name:?} must succeed, got {status} with {body}"
    );
    body
}

/// How many hooks that answer carries.
fn hook_count(hooks: &str) -> usize {
    hooks.matches("<LifecycleHookName>").count()
}

/// The `autoScalingGroups` member a read of the deployment group `group` reports.
async fn reported_auto_scaling_groups(
    emulator: &Emulator,
    application: &str,
    group: &str,
) -> Vec<Value> {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]["autoScalingGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Create the application every case below creates its groups under.
async fn given_application(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": "Server"}),
        )
        .await;
}

/// RULE: the role a deployment group names has to be granted every Auto Scaling
/// lifecycle-hook call the managed hook costs, and a role that is not is refused
/// `InvalidRoleException` naming it and the operation — with nothing stored and no
/// hook installed. A role that IS granted them is served, whether the grant names
/// the group itself or everything.
///
/// Rows differ along WHICH of the hook's calls the role is granted, along the
/// effect that decides it (a grant, nothing stated, an explicit deny over a
/// wildcard grant) and along the resource the grant is scoped to (the Auto Scaling
/// group itself, everything).
#[tokio::test]
async fn a_group_wired_to_auto_scaling_groups_needs_the_managed_hook_permissions() {
    let emulator = Emulator::with_iam();
    let application = "asg-hook-permissions";
    given_application(&emulator, application).await;

    /// The statements a row's role carries, over the ARN of the Auto Scaling group
    /// that row wires — so a row may scope its grant to that group alone.
    type Statements = Box<dyn Fn(&str) -> Vec<Value>>;
    /// One row: the case, those statements, and the operation the refusal must name
    /// (`None` for a call that is served).
    type Row<'a> = (&'a str, Statements, Option<&'a str>);
    let cases: Vec<Row> = vec![
        (
            "a role granted nothing in Amazon EC2 Auto Scaling",
            Box::new(|_| vec![statement("Allow", &["codedeploy:*"], &["*"])]),
            Some("autoscaling:PutLifecycleHook"),
        ),
        (
            "a role granted every hook call but the put",
            Box::new(|_| {
                vec![statement(
                    "Allow",
                    &[
                        "autoscaling:DeleteLifecycleHook",
                        "autoscaling:DescribeAutoScalingGroups",
                        "autoscaling:CompleteLifecycleAction",
                    ],
                    &["*"],
                )]
            }),
            Some("autoscaling:PutLifecycleHook"),
        ),
        (
            "a role granted the put but not the delete",
            Box::new(|_| vec![statement("Allow", &["autoscaling:PutLifecycleHook"], &["*"])]),
            Some("autoscaling:DeleteLifecycleHook"),
        ),
        (
            "a role whose wildcard grant is denied the put outright",
            Box::new(|_| {
                vec![
                    statement("Allow", &["autoscaling:*"], &["*"]),
                    statement("Deny", &["autoscaling:PutLifecycleHook"], &["*"]),
                ]
            }),
            Some("autoscaling:PutLifecycleHook"),
        ),
        (
            "a role granted both calls on everything",
            Box::new(|_| vec![statement("Allow", &["autoscaling:*"], &["*"])]),
            None,
        ),
        (
            "a role granted both calls on that Auto Scaling group alone",
            Box::new(|arn| {
                vec![statement(
                    "Allow",
                    &[
                        "autoscaling:PutLifecycleHook",
                        "autoscaling:DeleteLifecycleHook",
                    ],
                    &[arn],
                )]
            }),
            None,
        ),
    ];

    for (index, (case, statements, ungranted)) in cases.iter().enumerate() {
        // One Auto Scaling group per row, so the hooks read back are this row's.
        let asg = format!("asg-hook-web-{index}");
        emulator.given_auto_scaling_group(&asg).await;
        let asg_arn = auto_scaling_group_arn(&emulator, &asg).await;
        let group = format!("asg-hook-group-{index}");
        let role = given_role_with_policy(
            &emulator,
            &format!("CodeDeployHookRole{index}"),
            &policy_of(&statements(&asg_arn)),
        )
        .await;
        let (status, body) = emulator
            .call(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": role,
                    "autoScalingGroups": [asg.as_str()],
                }),
            )
            .await;

        if let Some(action) = ungranted {
            let sentence = missing_permission(&role, action);
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (400, "InvalidRoleException", Some(sentence.as_str())),
                "case {case:?}: expected 400 InvalidRoleException {sentence:?}, got {status} \
                 with {body:?}"
            );
            // The refused call stored nothing...
            let (read_status, read_body) = emulator
                .call(
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": group}),
                )
                .await;
            let not_found = format!("No Deployment Group found for name: {group}");
            assert_eq!(
                (
                    read_status,
                    error_code(&read_body).as_str(),
                    read_body["message"].as_str()
                ),
                (
                    400,
                    "DeploymentGroupDoesNotExistException",
                    Some(not_found.as_str())
                ),
                "case {case:?}: expected the refused group to resolve to nothing, got \
                 {read_status} with {read_body:?}"
            );
            // ...and installed no hook on the Auto Scaling group.
            let hooks = hooks_of(&emulator, &asg).await;
            assert_eq!(
                hook_count(&hooks),
                0,
                "case {case:?}: expected the Auto Scaling group to carry no hook, got {hooks}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
        // The hook the Auto Scaling group now holds, read through that service's
        // own front door: one hook, configured as CodeDeploy's managed launch hook.
        let hooks = hooks_of(&emulator, &asg).await;
        assert_eq!(
            hook_count(&hooks),
            1,
            "case {case:?}: expected exactly one hook to be installed, got {hooks}"
        );
        let hook_name = xml_field(&hooks, "LifecycleHookName")
            .unwrap_or_else(|| panic!("case {case:?}: no LifecycleHookName in {hooks}"));
        assert!(
            hook_name.starts_with(HOOK_NAME_PREFIX),
            "case {case:?}: expected CodeDeploy's managed hook name, got {hook_name:?}"
        );
        for (member, expected) in [
            ("LifecycleTransition", LAUNCH_TRANSITION.to_string()),
            ("HeartbeatTimeout", "600".to_string()),
            ("DefaultResult", "ABANDON".to_string()),
            ("AutoScalingGroupName", asg.clone()),
        ] {
            let answered = xml_field(&hooks, member);
            assert_eq!(
                answered.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {member} {expected:?}, got {answered:?} in {hooks}"
            );
        }
        let target = xml_field(&hooks, "NotificationTargetARN")
            .unwrap_or_else(|| panic!("case {case:?}: no NotificationTargetARN in {hooks}"));
        assert!(
            target.starts_with("arn:aws:sqs:us-east-1:"),
            "case {case:?}: expected a queue in the Region of the call, got {target:?}"
        );
        // And the deployment group reports the hook it installed, per Auto Scaling
        // group.
        let reported = reported_auto_scaling_groups(&emulator, application, &group).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected one Auto Scaling group to be reported, got {reported:?}"
        );
        assert_eq!(
            (
                reported[0]["name"].as_str(),
                reported[0]["hook"].as_str().map(str::to_string)
            ),
            (Some(asg.as_str()), Some(hook_name.clone())),
            "case {case:?}: expected the group to report the hook it installed, got {reported:?}"
        );
    }
}

/// RULE, at the group a padded name resolves to: the Auto Scaling groups are
/// resolved by the name the OWNER holds them under, so a request that states one
/// with surrounding space wires THAT group — and the deployment group reports the
/// hook installed for it beside the name as the request sent it.
#[tokio::test]
async fn a_group_named_with_surrounding_space_reports_the_hook_installed_for_it() {
    let emulator = Emulator::with_iam();
    let application = "asg-hook-padded";
    given_application(&emulator, application).await;
    let asg = "asg-hook-padded-web";
    emulator.given_auto_scaling_group(asg).await;
    let role = given_role_with_policy(
        &emulator,
        "CodeDeployPaddedRole",
        &policy_of(&[statement("Allow", &["autoscaling:*"], &["*"])]),
    )
    .await;
    let group = "asg-hook-padded-group";
    let stated = format!("  {asg}  ");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": role,
                "autoScalingGroups": [stated.as_str()],
            }),
        )
        .await;
    let hooks = hooks_of(&emulator, asg).await;
    assert_eq!(
        hook_count(&hooks),
        1,
        "case \"a padded name\": expected one hook on the group it resolves to, got {hooks}"
    );
    let hook_name = xml_field(&hooks, "LifecycleHookName").expect("the hook was installed");
    let reported = reported_auto_scaling_groups(&emulator, application, group).await;
    assert_eq!(
        (
            reported.first().and_then(|held| held["name"].as_str()),
            reported
                .first()
                .and_then(|held| held["hook"].as_str())
                .map(str::to_string)
        ),
        (Some(stated.as_str()), Some(hook_name)),
        "case \"a padded name\": expected the name as sent and the hook installed for it, got \
         {reported:?}"
    );
}

/// RULE, at the other member that decides it: an update that replaces ONLY the
/// service role still leaves the group deploying through the hook on the Auto
/// Scaling groups it already names, so it is judged on the role it would then be
/// kept under — a role that may not keep it is refused and the group keeps the role
/// and the hook it had, while one that may is served.
#[tokio::test]
async fn an_update_that_only_replaces_the_role_is_judged_on_the_hook_it_would_keep() {
    let emulator = Emulator::with_iam();
    let application = "asg-hook-role-update";
    given_application(&emulator, application).await;
    let asg = "asg-hook-role-update-web";
    emulator.given_auto_scaling_group(asg).await;
    let granting = given_role_with_policy(
        &emulator,
        "CodeDeployGrantingRole",
        &policy_of(&[statement("Allow", &["autoscaling:*"], &["*"])]),
    )
    .await;
    let replacement = given_role_with_policy(
        &emulator,
        "CodeDeployReplacementRole",
        &policy_of(&[statement("Allow", &["autoscaling:*"], &["*"])]),
    )
    .await;
    let ungranted = given_role_with_policy(
        &emulator,
        "CodeDeployRoleWithoutHooks",
        &policy_of(&[statement("Allow", &["codedeploy:*"], &["*"])]),
    )
    .await;
    let group = "asg-hook-role-update-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": granting,
                "autoScalingGroups": [asg],
            }),
        )
        .await;
    let installed = xml_field(&hooks_of(&emulator, asg).await, "LifecycleHookName")
        .expect("the hook was installed");

    // A role that may not keep the hook is refused, and nothing of the update is
    // applied.
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "serviceRoleArn": ungranted,
            }),
        )
        .await;
    let sentence = missing_permission(&ungranted, "autoscaling:PutLifecycleHook");
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (400, "InvalidRoleException", Some(sentence.as_str())),
        "case \"an update onto a role that may not keep the hook\": expected 400 \
         InvalidRoleException {sentence:?}, got {status} with {body:?}"
    );
    let stored = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone();
    assert_eq!(
        stored["serviceRoleArn"].as_str(),
        Some(granting.as_str()),
        "case \"a refused update\": expected the group to keep the role it had, got {stored:?}"
    );
    let kept = hooks_of(&emulator, asg).await;
    assert_eq!(
        (
            hook_count(&kept),
            xml_field(&kept, "LifecycleHookName").as_deref()
        ),
        (1, Some(installed.as_str())),
        "case \"a refused update\": expected the group to keep the hook it had, got {kept}"
    );

    // And a role that may keep it is served.
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "serviceRoleArn": replacement,
            }),
        )
        .await;
    let after = hooks_of(&emulator, asg).await;
    assert_eq!(
        (
            hook_count(&after),
            xml_field(&after, "LifecycleHookName").as_deref()
        ),
        (1, Some(installed.as_str())),
        "case \"an update onto a role that may keep it\": expected the hook to stand, got {after}"
    );
}

/// RULE, where it does NOT hold: nothing about Auto Scaling permissions is asked of
/// a call that wires no Auto Scaling group, and a role this emulator holds no
/// records for shows nothing either — both calls are served.
///
/// Rows differ along WHY no verdict can be reached: the request names no Auto
/// Scaling group at all, or the role it names is not one the account holds.
#[tokio::test]
async fn a_call_with_nothing_to_judge_is_served() {
    let emulator = Emulator::with_iam();
    let application = "asg-hook-no-verdict";
    given_application(&emulator, application).await;
    let asg = "asg-hook-api";
    emulator.given_auto_scaling_group(asg).await;
    // A role the account DOES hold that is granted nothing in Auto Scaling.
    let ungranted_role = given_role_with_policy(
        &emulator,
        "CodeDeployUngrantedRole",
        &policy_of(&[statement("Allow", &["codedeploy:*"], &["*"])]),
    )
    .await;
    // And an ARN naming a role no account of this emulator holds.
    let absent_role = "arn:aws:iam::123456789012:role/CodeDeployAbsentRole";

    let cases: &[(&str, &str, Option<&str>)] = &[
        (
            "a group naming no Auto Scaling group",
            ungranted_role.as_str(),
            None,
        ),
        (
            "a group naming one, under a role the account does not hold",
            absent_role,
            Some(asg),
        ),
    ];

    for (index, (case, role, named)) in cases.iter().enumerate() {
        let group = format!("asg-hook-no-verdict-{index}");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": role,
        });
        if let Some(name) = named {
            request["autoScalingGroups"] = json!([name]);
        }
        let (status, body) = emulator.call("CreateDeploymentGroup", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
    }
}

/// RULE: the managed hook follows the Auto Scaling groups the deployment group
/// deploys to — an update that moves it onto another group takes the hook with it,
/// and deleting the group removes the hook it had installed.
#[tokio::test]
async fn the_managed_hook_follows_the_groups_the_deployment_group_deploys_to() {
    let emulator = Emulator::with_iam();
    let application = "asg-hook-lifecycle";
    given_application(&emulator, application).await;
    for name in ["asg-hook-blue", "asg-hook-green"] {
        emulator.given_auto_scaling_group(name).await;
    }
    let role = given_role_with_policy(
        &emulator,
        "CodeDeployLifecycleRole",
        &policy_of(&[statement("Allow", &["autoscaling:*"], &["*"])]),
    )
    .await;
    let group = "asg-hook-lifecycle-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": role,
                "autoScalingGroups": ["asg-hook-blue"],
            }),
        )
        .await;
    let installed = hooks_of(&emulator, "asg-hook-blue").await;
    assert_eq!(
        hook_count(&installed),
        1,
        "case \"the created group\": expected one hook on the group it deploys to, got {installed}"
    );
    let first_hook = xml_field(&installed, "LifecycleHookName").expect("the hook was installed");

    // An update onto ANOTHER Auto Scaling group moves the hook: the group it left
    // holds none, the group it moved to holds one of its own.
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": ["asg-hook-green"],
            }),
        )
        .await;
    let left = hooks_of(&emulator, "asg-hook-blue").await;
    assert_eq!(
        hook_count(&left),
        0,
        "case \"the group it stopped deploying to\": expected no hook, got {left}"
    );
    let moved = hooks_of(&emulator, "asg-hook-green").await;
    assert_eq!(
        hook_count(&moved),
        1,
        "case \"the group it moved to\": expected one hook, got {moved}"
    );
    let second_hook = xml_field(&moved, "LifecycleHookName").expect("the hook was installed");
    assert_ne!(
        second_hook, first_hook,
        "case \"the group it moved to\": expected a hook of its own, got {second_hook:?}"
    );
    let reported = reported_auto_scaling_groups(&emulator, application, group).await;
    assert_eq!(
        (
            reported.len(),
            reported
                .first()
                .and_then(|held| held["hook"].as_str())
                .map(str::to_string)
        ),
        (1, Some(second_hook.clone())),
        "case \"the updated group\": expected it to report the hook it now has, got {reported:?}"
    );

    // And deleting the deployment group takes the hook with it, which is what
    // answering no `hooksNotCleanedUp` states.
    let deleted = emulator
        .ok(
            "DeleteDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    assert_eq!(
        deleted["hooksNotCleanedUp"].as_array().map(Vec::len),
        Some(0),
        "case \"the deleted group\": expected every hook to be cleaned up, got {deleted:?}"
    );
    let after = hooks_of(&emulator, "asg-hook-green").await;
    assert_eq!(
        hook_count(&after),
        0,
        "case \"the deleted group\": expected its hook to be gone, got {after}"
    );
}
