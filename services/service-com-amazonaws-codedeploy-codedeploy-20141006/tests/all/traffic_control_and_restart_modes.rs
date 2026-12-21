// SPDX-License-Identifier: CC0-1.0

//! Two preconditions a write of this service answers BEFORE it stores anything,
//! over the wire, and what the reads of the refused resource then report.
//!
//! RULE 1 (the load balancer a traffic-controlled group needs): `deploymentOption`
//! states "whether to route deployment traffic behind a load balancer"
//! (`smithy_query(query="shape",shape="DeploymentStyle")`), and the load balancer
//! it puts in front of the deployment is the one `loadBalancerInfo` names, so a
//! deployment group whose materialised style sets that option to
//! WITH_TRAFFIC_CONTROL while naming neither a load balancer nor a target group
//! describes a deployment that could never move the traffic: it is refused 400
//! `InvalidLoadBalancerInfoException` rather than stored, and the group's name then
//! resolves to nothing. AWS words the refusal per platform — an Amazon ECS group is
//! told the member is required of its platform, an EC2/on-premises one is told which
//! option it set and what that option needs — and the platform whose traffic is not
//! moved BY a load balancer (Lambda, which shifts traffic on a function alias) is
//! unaffected. The same reading holds at the UPDATE, which is judged on the
//! configuration the group would END UP with, and it is served ahead of the
//! `ecsServices` gate, which resolves the group's targets against Amazon ECS.
//!
//! RULE 2 (what a restart deployment may carry): `deploymentMode` RESTART "restarts
//! the application on the target instances using the revision from the deployment
//! group's last successful deployment, without downloading a new revision", and the
//! member's documentation states what such a call may not carry — a `revision`, an
//! `updateOutdatedInstancesOnly` of `true`, and a deployment that is not an
//! EC2/On-premises in-place one
//! (`smithy_query(query="doc",shape="CreateDeploymentInput",member="deploymentMode")`).
//! Each is refused 400 with the error the model binds for that member, no
//! deployment is created, and a restart that carries none of them deploys the
//! revision the group last deployed successfully.
//!
//! The harness is the one [`super::codedeploy_lifecycle`] drives the rest of this
//! service with, and the fleet helpers are [`super::list_deployment_targets`]';
//! only the cases here are new. The rows that need Amazon ECS to hold a cluster and
//! a service run on an emulator with that service mounted beside CodeDeploy on one
//! engine, and create every one of its resources through its own front door.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, s3_revision, terminal_deployment, traffic_control_load_balancer, Emulator,
};
use crate::deployment_targets::deployable;
use crate::list_deployment_targets::{register, ALL_AT_ONCE};

/// The role every group here carries; CodeDeploy only stores it (a role of another
/// account, so no IAM record of it is needed).
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// `InvalidLoadBalancerInfoException` (HTTP 400): the sentence a group routing its
/// traffic behind a load balancer it does not name is refused with. The one
/// interpolated token is the `deploymentOption` the group states.
fn load_balancer_required(deployment_option: &str) -> String {
    format!(
        "The specification for load balancing in the deployment group is invalid. The \
         deploymentOption value is set to {deployment_option}, but no load balancer or target \
         group has been specified in loadBalancerInfo."
    )
}

/// `InvalidLoadBalancerInfoException` (HTTP 400): the sentence AWS refuses an Amazon
/// ECS group that names no load balancer with — entirely fixed text, nothing of the
/// request or of state in it.
const ECS_LOAD_BALANCER_INFO_REQUIRED: &str =
    "For ECS deployment group, loadBalancerInfo must be specified";

/// The modelled error a group whose `ecsServices` pair could not be targeted earns —
/// the refusal the load balancer precondition is ordered ahead of.
const INVALID_ECS_SERVICE: &str = "InvalidECSServiceException";

/// `InvalidRevisionException` (HTTP 400): the sentence a restart deployment handed a
/// revision is refused with. Fixed text in full.
const RESTART_TAKES_NO_REVISION: &str =
    "Revision should not be specified for a restart deployment, the target revision of the \
     deployment group will be considered for deployment";

/// Create an application on `platform`.
async fn given_application(emulator: &Emulator, application: &str, platform: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": platform}),
        )
        .await;
}

/// The `deploymentStyle` a request states, with either member left out where the
/// row names none.
fn style(deployment_type: Option<&str>, deployment_option: Option<&str>) -> Value {
    let mut style = json!({});
    if let Some(deployment_type) = deployment_type {
        style["deploymentType"] = json!(deployment_type);
    }
    if let Some(deployment_option) = deployment_option {
        style["deploymentOption"] = json!(deployment_option);
    }
    style
}

/// One row of the load balancer table: the case, the application's compute
/// platform, the style the request states, the `loadBalancerInfo` it carries, and
/// the sentence the create is refused with — `None` where the group is created.
type LoadBalancerRow = (&'static str, &'static str, Value, Value, Option<String>);

/// A `loadBalancerInfo` naming the pair an Amazon ECS deployment moves its
/// production traffic between, the form `targetGroupPairInfoList` carries.
fn target_group_pair() -> Value {
    json!({"targetGroupPairInfoList": [{
        "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
        "prodTrafficRoute": {"listenerArns": [
            "arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/lb/0/1"
        ]},
    }]})
}

/// The style an Amazon ECS group runs by, the only one that platform admits — a
/// precondition of its own, with its own error and its own suite
/// ([`super::deployment_style_precondition`]), judged ahead of this one.
fn ecs_style() -> Value {
    style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL"))
}

/// RULE 1, at the operation that CREATES a group, and what the group's own reader
/// then answers.
///
/// Rows differ along what the rule generalises over: the compute platform
/// (`ComputePlatform`: Server | Lambda | ECS), both members of the style
/// (`DeploymentType`: IN_PLACE | BLUE_GREEN, `DeploymentOption`:
/// WITH_TRAFFIC_CONTROL | WITHOUT_TRAFFIC_CONTROL, including the half-stated form
/// the server-side default completes), and the form the load balancer is named in
/// (`LoadBalancerInfo`'s three lists, an all-absent specification, and lists
/// present but empty).
#[tokio::test]
async fn a_group_routing_traffic_behind_a_load_balancer_has_to_name_one() {
    let emulator = Emulator::new();
    let pair = target_group_pair();
    let ecs_required = || Some(ECS_LOAD_BALANCER_INFO_REQUIRED.to_string());
    let rows: Vec<LoadBalancerRow> = vec![
        (
            "a Server group routing traffic with no loadBalancerInfo",
            "Server",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            Value::Null,
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a Server group routing traffic in place with no loadBalancerInfo",
            "Server",
            style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
            Value::Null,
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            // The type the request leaves unnamed is completed by the server-side
            // default, and the condition is read off the option alone.
            "a Server group naming only the traffic-controlled option",
            "Server",
            style(None, Some("WITH_TRAFFIC_CONTROL")),
            Value::Null,
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a Server group whose loadBalancerInfo names nothing at all",
            "Server",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            json!({}),
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a Server group whose loadBalancerInfo lists are present but empty",
            "Server",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            json!({
                "elbInfoList": [],
                "targetGroupInfoList": [],
                "targetGroupPairInfoList": [],
            }),
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a Server group naming a Classic Load Balancer",
            "Server",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            traffic_control_load_balancer(),
            None,
        ),
        (
            "a Server group naming a target group",
            "Server",
            style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
            json!({"targetGroupInfoList": [{"name": "tg-blue"}]}),
            None,
        ),
        (
            "a Server group naming the target group pair",
            "Server",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            pair.clone(),
            None,
        ),
        (
            "a Server group that routes no traffic behind a load balancer",
            "Server",
            style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
            Value::Null,
            None,
        ),
        (
            "a Server group stating no style at all",
            "Server",
            Value::Null,
            Value::Null,
            None,
        ),
        (
            // A Lambda deployment shifts traffic on a function ALIAS, so it reaches
            // no load balancer to name.
            "a Lambda group routing traffic with no loadBalancerInfo",
            "Lambda",
            style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            Value::Null,
            None,
        ),
        (
            "a Lambda group routing traffic in place with no loadBalancerInfo",
            "Lambda",
            style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
            Value::Null,
            None,
        ),
        (
            // An Amazon ECS deployment moves its production traffic between task
            // sets over the route loadBalancerInfo names, and AWS words the member
            // being required of that platform its own way.
            "an ECS group with no loadBalancerInfo",
            "ECS",
            ecs_style(),
            Value::Null,
            ecs_required(),
        ),
        (
            "an ECS group whose loadBalancerInfo names nothing at all",
            "ECS",
            ecs_style(),
            json!({}),
            ecs_required(),
        ),
        (
            "an ECS group whose loadBalancerInfo lists are present but empty",
            "ECS",
            ecs_style(),
            json!({
                "elbInfoList": [],
                "targetGroupInfoList": [],
                "targetGroupPairInfoList": [],
            }),
            ecs_required(),
        ),
        (
            "an ECS group naming the target group pair",
            "ECS",
            ecs_style(),
            pair.clone(),
            None,
        ),
        (
            "an ECS group naming a target group",
            "ECS",
            ecs_style(),
            json!({"targetGroupInfoList": [{"name": "tg-blue"}]}),
            None,
        ),
        (
            "an ECS group naming a Classic Load Balancer",
            "ECS",
            ecs_style(),
            traffic_control_load_balancer(),
            None,
        ),
    ];

    for (index, (case, platform, named_style, load_balancer_info, refused)) in
        rows.iter().enumerate()
    {
        let application = format!("lb-precondition-{index:02}");
        given_application(&emulator, &application, platform).await;
        let group = format!("{application}-dg");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": SERVICE_ROLE,
        });
        if !named_style.is_null() {
            request["deploymentStyle"] = named_style.clone();
        }
        if !load_balancer_info.is_null() {
            request["loadBalancerInfo"] = load_balancer_info.clone();
        }

        let (status, body) = emulator.call("CreateDeploymentGroup", request).await;
        let (read_status, read_body) = emulator
            .call(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": group}),
            )
            .await;
        match refused {
            Some(sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (
                        400,
                        "InvalidLoadBalancerInfoException",
                        Some(sentence.as_str())
                    ),
                    "case {case:?}: expected 400 InvalidLoadBalancerInfoException with \
                     {sentence:?}, got {status} with {body:?}"
                );
                // Nothing was stored for the refused create, so the name resolves
                // to no group at all.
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
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the group to be created, got {status} with {body:?}"
                );
                // The load balancer the request named is what the stored group
                // carries: every served row names either none at all or one with an
                // entry in it.
                assert_eq!(
                    (
                        read_status,
                        read_body["deploymentGroupInfo"]["deploymentGroupName"].as_str(),
                        &read_body["deploymentGroupInfo"]["loadBalancerInfo"],
                    ),
                    (200, Some(group.as_str()), load_balancer_info),
                    "case {case:?}: expected the created group to read back with the load \
                     balancer it named, got {read_status} with {read_body:?}"
                );
            }
        }
    }
}

/// RULE 1 at the other operation that WRITES a group's load balancer
/// specification: the configuration the group would END UP with is what the
/// precondition is judged on, so an update that would leave the group routing
/// traffic with no load balancer at all is refused and changes nothing, one that
/// names a load balancer with the style is served, and an update of a group that
/// already carries one needs to name neither member again.
///
/// Driven on the Amazon ECS compute platform, whose groups always route their
/// traffic behind a load balancer — the style is fixed by that platform's own
/// precondition — so what an update can take away here is the load balancer itself.
#[tokio::test]
async fn an_update_may_not_leave_a_group_routing_traffic_with_no_load_balancer() {
    let emulator = Emulator::new();
    let application = "lb-info-update";
    given_application(&emulator, application, "ECS").await;
    let group = format!("{application}-dg");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "deploymentStyle": ecs_style(),
                "loadBalancerInfo": target_group_pair(),
            }),
        )
        .await;

    // Clearing the load balancer is refused: the group would describe a traffic
    // move it could never perform.
    let case = "an all-empty loadBalancerInfo, clearing the one it carries";
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "loadBalancerInfo": {},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (
            400,
            "InvalidLoadBalancerInfoException",
            Some(ECS_LOAD_BALANCER_INFO_REQUIRED)
        ),
        "case {case:?}: expected 400 InvalidLoadBalancerInfoException with \
         {ECS_LOAD_BALANCER_INFO_REQUIRED:?}, got {status} with {body:?}"
    );
    let info = group_info(&emulator, application, &group).await;
    assert_eq!(
        (
            info["deploymentStyle"]["deploymentOption"].as_str(),
            &info["loadBalancerInfo"],
        ),
        (Some("WITH_TRAFFIC_CONTROL"), &target_group_pair()),
        "case {case:?}: expected the refused update to change nothing, got {info:?}"
    );

    // Naming the style again, WITH a load balancer, is served.
    let case = "the style and the load balancer together";
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "deploymentStyle": ecs_style(),
                "loadBalancerInfo": target_group_pair(),
            }),
        )
        .await;
    let info = group_info(&emulator, application, &group).await;
    assert_eq!(
        (
            info["deploymentStyle"]["deploymentOption"].as_str(),
            &info["loadBalancerInfo"],
        ),
        (Some("WITH_TRAFFIC_CONTROL"), &target_group_pair()),
        "case {case:?}: expected the group to route traffic through the named pair, got {info:?}"
    );

    // And an update of that group needs to name neither member again: the stored
    // load balancer is the one the condition is satisfied by.
    let case = "an unrelated update of a group that already carries one";
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "outdatedInstancesStrategy": "IGNORE",
            }),
        )
        .await;
    let info = group_info(&emulator, application, &group).await;
    assert_eq!(
        (
            info["outdatedInstancesStrategy"].as_str(),
            &info["loadBalancerInfo"],
        ),
        (Some("IGNORE"), &target_group_pair()),
        "case {case:?}: expected the stored load balancer to be kept, got {info:?}"
    );
}

/// The `deploymentGroupInfo` `GetDeploymentGroup` answers for `group`.
async fn group_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// The deployment group names `ListDeploymentGroups` reports for `application`.
async fn listed_groups(emulator: &Emulator, application: &str) -> Vec<String> {
    emulator
        .ok(
            "ListDeploymentGroups",
            json!({"applicationName": application}),
        )
        .await["deploymentGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect()
}

/// One row of the ordering table: the Amazon ECS pair the group targets, the load
/// balancer it names, and the error code the create is refused with.
type OrderRow = (&'static str, &'static str, Value, Value, Option<&'static str>);

/// Create `cluster` and one service named `service` in it through Amazon ECS's OWN
/// front door, so CodeDeploy's `ecsServices` gate resolves the pair against the
/// records that service wrote.
///
/// The smallest service that API accepts: a registered task definition and a
/// desired count of zero, so nothing is placed and no transition is owed. It names
/// no deployment controller, so Amazon ECS deploys it by its own rolling update —
/// a pair that LOADS and is then refused for the controller it is deployed by,
/// which is the second of the two `ecsServices` refusals the table below orders the
/// load balancer ahead of.
async fn given_ecs_service(emulator: &Emulator, cluster: &str, service: &str) {
    emulator
        .ecs_ok("CreateCluster", json!({"clusterName": cluster}))
        .await;
    let family = format!("{cluster}-{service}");
    emulator
        .ecs_ok(
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "containerDefinitions": [
                    {"name": "app", "image": "public.ecr.aws/nginx/nginx:latest", "memory": 128}
                ],
            }),
        )
        .await;
    emulator
        .ecs_ok(
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": service,
                "taskDefinition": family,
                "desiredCount": 0,
            }),
        )
        .await;
}

/// RULE 1 (the ORDER the two refusals are served in): the load balancer
/// precondition is judged before the group's `ecsServices` are resolved against
/// Amazon ECS, so a group naming no load balancer is refused for the load balancer
/// whether the pair it targets exists or not — and the Amazon ECS refusal is what a
/// group that DOES name a load balancer and a pair that cannot be targeted earns.
///
/// Two services have to agree for these rows to hold — CodeDeploy judges the
/// precondition, Amazon ECS owns the cluster and the service the group's
/// `ecsServices` names — so they run on an emulator with both mounted on one
/// engine, and every Amazon ECS resource is created through that service's own
/// front door.
#[tokio::test]
async fn the_load_balancer_precondition_is_served_ahead_of_the_ecs_services_gate() {
    let emulator = Emulator::with_ecs();
    let application = "lb-info-order";
    let cluster = "prod";
    let service = "web";
    given_ecs_service(&emulator, cluster, service).await;
    given_application(&emulator, application, "ECS").await;

    let held = json!([{"clusterName": cluster, "serviceName": service}]);
    let ghost = json!([{"clusterName": "ghost-cluster", "serviceName": "ghost-service"}]);
    let rows: Vec<OrderRow> = vec![
        (
            "a pair the account holds, no load balancer",
            "dg-held-no-lb",
            held.clone(),
            Value::Null,
            Some("InvalidLoadBalancerInfoException"),
        ),
        (
            "a pair the account does not hold, no load balancer",
            "dg-ghost-no-lb",
            ghost.clone(),
            Value::Null,
            Some("InvalidLoadBalancerInfoException"),
        ),
        (
            "a pair the account does not hold, with a load balancer",
            "dg-ghost-with-lb",
            ghost,
            target_group_pair(),
            Some(INVALID_ECS_SERVICE),
        ),
        (
            // The pair LOADS — Amazon ECS holds that service — and is then refused
            // for the controller it is deployed by, which is the precondition
            // [`super::ecs_service_deployment_controller`] spans. Either way the
            // refusal is the Amazon ECS one, which is what this table orders the
            // load balancer ahead of.
            "a pair the account holds, with a load balancer",
            "dg-held-with-lb",
            held,
            target_group_pair(),
            Some(INVALID_ECS_SERVICE),
        ),
        (
            "no Amazon ECS pair at all, with a load balancer",
            "dg-no-pair-with-lb",
            json!([]),
            target_group_pair(),
            None,
        ),
    ];

    let mut served: Vec<String> = Vec::new();
    for (case, group, ecs_services, load_balancer_info, refusal) in rows {
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": SERVICE_ROLE,
            "deploymentStyle": ecs_style(),
            "ecsServices": ecs_services,
        });
        if !load_balancer_info.is_null() {
            request["loadBalancerInfo"] = load_balancer_info;
        }
        let (status, body) = emulator.call("CreateDeploymentGroup", request).await;
        match refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the group to be created, got {status} with {body:?}"
                );
                served.push(group.to_string());
            }
            Some("InvalidLoadBalancerInfoException") => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (
                        400,
                        "InvalidLoadBalancerInfoException",
                        Some(ECS_LOAD_BALANCER_INFO_REQUIRED),
                    ),
                    "case {case:?}: expected 400 InvalidLoadBalancerInfoException with \
                     {ECS_LOAD_BALANCER_INFO_REQUIRED:?}, got {status} with {body:?}"
                );
            }
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, expected),
                    "case {case:?}: expected 400 {expected}, got {status} with {body:?}"
                );
            }
        }
    }

    let listed = listed_groups(&emulator, application).await;
    assert_eq!(
        listed, served,
        "case \"the groups the application holds\": expected only the served rows' groups, got \
         {listed:?}"
    );
}

/// One row of the restart table: the case, the members the create carries beside
/// the mode, the error code it earns and the sentence that error states — `None`
/// for a create the service serves.
type RestartRow = (
    &'static str,
    Value,
    Option<(&'static str, Option<String>)>,
);

/// RULE 2, at the operation that creates a deployment, and what the deployment
/// listing then reports.
///
/// Rows differ along what the rule generalises over: each member the mode excludes
/// (the revision in both of the forms it is named in, the outdated-instances-only
/// flag, and both together), the mode itself (RESTART, STANDARD, named by neither),
/// and a standard deployment carrying every one of them.
#[tokio::test]
async fn a_restart_deployment_refuses_the_members_its_mode_excludes() {
    let emulator = Emulator::new();
    register(&emulator, "restart-host", &[("Fleet", "deployable")]).await;
    let application = "restart-precondition";
    given_application(&emulator, application, "Server").await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": SERVICE_ROLE,
        "deploymentConfigName": ALL_AT_ONCE,
    });
    for (member, value) in deployable().as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    emulator.ok("CreateDeploymentGroup", request).await;

    let rows: Vec<RestartRow> = vec![
        (
            "a restart handed an S3 revision",
            json!({
                "deploymentMode": "RESTART",
                "revision": s3_revision("my-bucket", "app.zip"),
            }),
            Some((
                "InvalidRevisionException",
                Some(RESTART_TAKES_NO_REVISION.to_string()),
            )),
        ),
        (
            // The clause is about the member, not about the location inside it.
            "a restart handed a GitHub revision",
            json!({
                "deploymentMode": "RESTART",
                "revision": {
                    "revisionType": "GitHub",
                    "gitHubLocation": {"repository": "acme/app", "commitId": "0f1e2d3"},
                },
            }),
            Some((
                "InvalidRevisionException",
                Some(RESTART_TAKES_NO_REVISION.to_string()),
            )),
        ),
        (
            "a restart asking for the outdated instances only",
            json!({"deploymentMode": "RESTART", "updateOutdatedInstancesOnly": true}),
            Some(("InvalidUpdateOutdatedInstancesOnlyValueException", None)),
        ),
        (
            "a restart carrying both excluded members",
            json!({
                "deploymentMode": "RESTART",
                "revision": s3_revision("my-bucket", "app.zip"),
                "updateOutdatedInstancesOnly": true,
            }),
            Some((
                "InvalidRevisionException",
                Some(RESTART_TAKES_NO_REVISION.to_string()),
            )),
        ),
        (
            "a standard deployment carrying every one of them",
            json!({
                "deploymentMode": "STANDARD",
                "revision": s3_revision("my-bucket", "app.zip"),
                "updateOutdatedInstancesOnly": true,
            }),
            None,
        ),
        (
            "a deployment naming no mode at all",
            json!({"revision": s3_revision("my-bucket", "app.zip")}),
            None,
        ),
        (
            // A restart may ask for the flag the mode excludes as `false`: the
            // clause is about setting it to `true`. It comes last, so the group
            // has a successful deployment whose revision it restarts.
            "a restart declining the outdated instances only",
            json!({"deploymentMode": "RESTART", "updateOutdatedInstancesOnly": false}),
            None,
        ),
    ];

    for (case, members, expected) in rows {
        // One deployment of a group runs at a time, so each row waits for the
        // deployment the row before it created (if any) to settle first.
        let listed_before = listed_deployments(&emulator, application, &group).await;
        for id in &listed_before {
            terminal_deployment(&emulator, id, case).await;
        }
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
        });
        for (member, value) in members.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("CreateDeployment", request).await;
        let listed_after = listed_deployments(&emulator, application, &group).await;
        match expected {
            Some((code, sentence)) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, code),
                    "case {case:?}: expected 400 {code}, got {status} with {body:?}"
                );
                if let Some(sentence) = sentence {
                    assert_eq!(
                        body["message"].as_str(),
                        Some(sentence.as_str()),
                        "case {case:?}: expected the sentence {sentence:?}, got {body:?}"
                    );
                }
                // No deployment was created for the refused call, so the listing
                // reports exactly what it did before it.
                assert_eq!(
                    listed_after, listed_before,
                    "case {case:?}: expected the refused create to list no deployment, got \
                     {listed_after:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the deployment to be created, got {status} with \
                     {body:?}"
                );
                assert_eq!(
                    listed_after.len(),
                    listed_before.len() + 1,
                    "case {case:?}: expected the created deployment to be listed, got \
                     {listed_after:?}"
                );
            }
        }
    }
}

/// The deployment ids `ListDeployments` answers for one application and group.
async fn listed_deployments(emulator: &Emulator, application: &str, group: &str) -> Vec<String> {
    emulator
        .ok(
            "ListDeployments",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deployments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

/// RULE 2, the other half: a restart deployment carries no revision because the
/// service resolves one for it — "the revision from the deployment group's last
/// successful deployment" — so the deployment it creates reads back carrying that
/// revision, and a group that has deployed nothing successfully has nothing to
/// restart.
#[tokio::test]
async fn a_restart_deployment_runs_the_revision_the_group_last_deployed() {
    let emulator = Emulator::new();
    register(&emulator, "restart-run-host", &[("Fleet", "deployable")]).await;
    let application = "restart-run";
    given_application(&emulator, application, "Server").await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": SERVICE_ROLE,
        "deploymentConfigName": ALL_AT_ONCE,
    });
    for (member, value) in deployable().as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    emulator.ok("CreateDeploymentGroup", request).await;

    // A group whose deployments have never succeeded holds no revision to restart.
    let (status, body) = emulator
        .call(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentMode": "RESTART",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "RevisionRequiredException"),
        "case \"a group with nothing to restart\": expected 400 RevisionRequiredException, got \
         {status} with {body:?}"
    );

    // The revision the group's own deployment deployed, which a restart is then
    // the restart OF.
    let revision = s3_revision("restart-bucket", "orders.zip");
    let standard = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": revision,
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let settled = terminal_deployment(&emulator, &standard, "the standard deployment").await;
    assert_eq!(
        settled["status"].as_str(),
        Some("Succeeded"),
        "case \"the standard deployment\": expected it to succeed, got {settled:?}"
    );

    let restarted = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentMode": "RESTART",
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let info = emulator
        .ok("GetDeployment", json!({"deploymentId": restarted}))
        .await["deploymentInfo"]
        .clone();
    assert_eq!(
        (info["deploymentMode"].as_str(), &info["revision"]),
        (Some("RESTART"), &revision),
        "case \"the restart\": expected the mode and the group's last successful revision, got \
         {info:?}"
    );
}
