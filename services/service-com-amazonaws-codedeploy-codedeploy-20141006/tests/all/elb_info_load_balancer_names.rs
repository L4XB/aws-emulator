// SPDX-License-Identifier: CC0-1.0

//! The Classic Load Balancer a deployment group's `elbInfoList` NAMES, driven over
//! the wire through the same front door a client uses.
//!
//! RULE: `elbInfoList` holds "the load balancers to use for load balancing in a
//! deployment" when "you're using Classic Load Balancers", and each of its entries
//! carries "the name of the Classic Load Balancer" traffic is routed through
//! (`smithy_query(query="shape",shape="LoadBalancerInfo")` and
//! `smithy_query(query="shape",shape="ELBInfo")`) — so an entry that carries no name
//! names no load balancer, and a deployment group may not be written with one: the
//! call is refused with the modelled `InvalidLoadBalancerInfoException` (HTTP 400)
//! and nothing is stored, at every operation that writes a deployment group. A list
//! whose every entry carries a name, a list with no entry, and a specification that
//! names its load balancer in one of the member's other two forms are left alone.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The role every group below runs as; this suite mounts no IAM, so the account has
/// no records to resolve it against and only the load balancer specification is
/// judged.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The sentence AWS refuses a group carrying a nameless `elbInfoList` entry with.
/// Entirely fixed text for this error class.
const SENTENCE: &str = "The specification for load balancing in the deployment group is \
     invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer \
     name has been specified in elbInfoList.";

/// An `elbInfoList` of the entries given: `None` is an entry whose `name` member is
/// absent altogether.
fn elbs(names: &[Option<&str>]) -> Value {
    Value::Array(
        names
            .iter()
            .map(|name| match name {
                Some(name) => json!({"name": name}),
                None => json!({}),
            })
            .collect(),
    )
}

/// Create an application on `platform`.
async fn given_application(emulator: &Emulator, name: &str, platform: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": platform}),
        )
        .await;
}

/// Whether `emulator` holds a group under `group`, read through the group's own
/// `GetDeploymentGroup`.
async fn holds_group(emulator: &Emulator, application: &str, group: &str) -> bool {
    let (status, body) = emulator
        .call(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    if status == 200 {
        return true;
    }
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "DeploymentGroupDoesNotExistException"),
        "group {group:?}: a group this account does not hold must read as the modelled miss, \
         got {status} with {body:?}"
    );
    false
}

/// The `loadBalancerInfo` a group reads back with.
async fn stored_load_balancer_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    let read = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    read["deploymentGroupInfo"]["loadBalancerInfo"].clone()
}

/// The name each entry of an `elbInfoList` carries, an absent member read as the
/// empty name it is — applied to both a request's value and a read-back one, so the
/// two are compared the same way.
fn elb_names(load_balancer_info: &Value) -> Vec<String> {
    load_balancer_info["elbInfoList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE, at the operation that CREATES a group.
///
/// Rows differ along the form the missing name takes (an absent member, the empty
/// string, whitespace), where in the list the nameless entry sits, how many entries
/// the list carries, the deployment style the group runs by, and which of the
/// member's three forms the specification uses.
#[tokio::test]
async fn an_entry_that_carries_no_load_balancer_name_is_refused_before_anything_is_stored() {
    let emulator = Emulator::new();
    let application = "elb-info-names";
    given_application(&emulator, application, "Server").await;

    // (case, the deploymentStyle the request names, the loadBalancerInfo it carries,
    // whether the group is refused)
    let cases: Vec<(&str, Value, Value, bool)> = vec![
        (
            "one entry whose name member is absent, routing traffic in place",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[None])}),
            true,
        ),
        (
            "one entry whose name is the empty string",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some("")])}),
            true,
        ),
        (
            "one entry whose name is whitespace",
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some("   ")])}),
            true,
        ),
        (
            "a nameless entry behind two named ones",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some("classic-a"), Some("classic-b"), None])}),
            true,
        ),
        (
            // The entries are read whatever the group's traffic option: an entry
            // that carries no name names no load balancer either way.
            "a nameless entry on a group that routes no traffic behind a load balancer",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITHOUT_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some(""), Some("classic-a")])}),
            true,
        ),
        (
            "one named Classic Load Balancer",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some("classic-a")])}),
            false,
        ),
        (
            "three named Classic Load Balancers",
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[Some("classic-a"), Some("classic-b"), Some("classic-c")])}),
            false,
        ),
        (
            // An empty list carries no entry to read, so this row states the option
            // that needs no load balancer: a group that DOES route traffic behind
            // one and names none at all is refused for naming none, which is
            // `deployment_style_precondition`'s and the gate's own case.
            "a list with no entry to read",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITHOUT_TRAFFIC_CONTROL"}),
            json!({"elbInfoList": elbs(&[])}),
            false,
        ),
        (
            "a named target group instead of a Classic Load Balancer",
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"targetGroupInfoList": [{"name": "tg-blue"}]}),
            false,
        ),
        (
            "the target group pair an Amazon ECS deployment moves traffic between",
            json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"}),
            json!({"targetGroupPairInfoList": [{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
                "prodTrafficRoute": {"listenerArns": [
                    "arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/lb/0/1"
                ]},
            }]}),
            false,
        ),
        (
            "a specification carrying no list at all",
            json!({"deploymentType": "IN_PLACE", "deploymentOption": "WITHOUT_TRAFFIC_CONTROL"}),
            json!({}),
            false,
        ),
    ];

    for (index, (case, deployment_style, load_balancer_info, refused)) in cases.iter().enumerate() {
        let group = format!("elb-info-{index}");
        let (status, body) = emulator
            .call(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": SERVICE_ROLE,
                    "deploymentStyle": deployment_style,
                    "loadBalancerInfo": load_balancer_info,
                }),
            )
            .await;
        if *refused {
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (400, "InvalidLoadBalancerInfoException", Some(SENTENCE)),
                "case {case:?}: expected 400 InvalidLoadBalancerInfoException with \
                 {SENTENCE:?}, got {status} with {body:?}"
            );
            assert!(
                !holds_group(&emulator, application, &group).await,
                "case {case:?}: no group may exist after the refusal"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
        let stored = stored_load_balancer_info(&emulator, application, &group).await;
        let expected = elb_names(load_balancer_info);
        assert_eq!(
            elb_names(&stored),
            expected,
            "case {case:?}: expected the stored elbInfoList to read back as {expected:?}, \
             got {stored:?}"
        );
    }
}

/// RULE, at the other operation that WRITES a group's load balancer specification:
/// the same reading, and a refused update leaves the stored `loadBalancerInfo`
/// exactly as it was.
///
/// Rows differ along which members the update names — the list alone and the list
/// beside a style — and along where the nameless entry sits, so the refusal is not
/// keyed to one request shape; the last row is a replacement the service accepts, so
/// the member is not simply frozen.
#[tokio::test]
async fn an_update_may_not_move_a_group_onto_an_entry_that_carries_no_name() {
    let emulator = Emulator::new();
    let application = "elb-info-names-update";
    given_application(&emulator, application, "Server").await;
    let group = "elb-info-update-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "deploymentStyle": {
                    "deploymentType": "IN_PLACE",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                "loadBalancerInfo": {"elbInfoList": elbs(&[Some("classic-original")])},
            }),
        )
        .await;

    // (case, the members the update names besides the group, whether it is refused)
    let cases: Vec<(&str, Value, bool)> = vec![
        (
            "a replacement list whose only entry has no name member",
            json!({"loadBalancerInfo": {"elbInfoList": elbs(&[None])}}),
            true,
        ),
        (
            "a replacement list whose only entry names the empty string",
            json!({"loadBalancerInfo": {"elbInfoList": elbs(&[Some("")])}}),
            true,
        ),
        (
            "a replacement list of a named and a blank entry, beside a style",
            json!({
                "deploymentStyle": {
                    "deploymentType": "BLUE_GREEN",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                "loadBalancerInfo": {"elbInfoList": elbs(&[Some("classic-a"), Some("  ")])},
            }),
            true,
        ),
        (
            "a replacement list the service accepts",
            json!({"loadBalancerInfo": {"elbInfoList": elbs(&[Some("classic-replacement")])}}),
            false,
        ),
    ];

    let mut expected = vec!["classic-original".to_string()];
    for (case, named, refused) in cases {
        let mut request = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
        });
        for (member, value) in named.as_object().expect("the row names members") {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", request).await;
        if refused {
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (400, "InvalidLoadBalancerInfoException", Some(SENTENCE)),
                "case {case:?}: expected 400 InvalidLoadBalancerInfoException with \
                 {SENTENCE:?}, got {status} with {body:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {body:?}"
            );
            expected = elb_names(&named["loadBalancerInfo"]);
        }
        let read = stored_load_balancer_info(&emulator, application, group).await;
        assert_eq!(
            elb_names(&read),
            expected,
            "case {case:?}: expected the group to carry {expected:?}, got {read:?}"
        );
    }
}
