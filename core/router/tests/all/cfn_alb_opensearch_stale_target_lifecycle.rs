// SPDX-License-Identifier: CC0-1.0

//! The whole ALB/OpenSearch stale-target diagnosis lifecycle, end to end over five services:
//! deploy, read the estate back, set the stale targets up, drain them and tear the stack down.
//!
//! RULE under test: **every wait this lifecycle holds a client at TERMINATES on a state the
//! emulator reports.** A stack reaches a terminal `StackStatus` and serves the outputs its
//! template declares; a stale `ip` target of a routed target group reaches the `unhealthy` its
//! group's checks decide and KEEPS it when the same target is registered again; a deregistered
//! target of a group no caller configured a drain on leaves that group under the span this
//! emulator owes a transition, so the group a client drained reads empty; and the teardown
//! releases the domain's own network interfaces. A client polling any of them sees a settled
//! value rather than one that never arrives.
//!
//! Why it matters, and the reported symptom: a diagnosis lifecycle built on this estate is a
//! chain of such polls — it deploys the stack, waits for the stale targets to be reported
//! unhealthy, reads the diagnosis, drains both groups and deletes the stack. A single wait
//! that never terminates abandons the whole chain, and a client cannot tell "still working"
//! from "will never finish": every read behind that wait is unreachable. The drain was that
//! wait — a target group no caller wrote `deregistration_delay.timeout_seconds` on held its
//! deregistered targets for the documented five minutes, and a re-registration of a target the
//! group already held threw away the verdict its health checks had reached.
//!
//! Five services on one engine, which is why this suite lives here: CloudFormation reaches
//! Amazon EC2, Elastic Load Balancing, Amazon OpenSearch Service and CloudWatch through the
//! in-process callback to create what the template declares, and the legs below are read back
//! from the services that OWN each resource rather than from the stack.
//!
//! Nothing here asserts on elapsed time: each leg polls for the state it waits on under a
//! deadline that is only there so a failure is a failure rather than a hang.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_monitored_alb_search_estate::{
    build_router, cloudformation, describe_domain, elbv2, resource_reasons, settle_stack, REGION,
};
use crate::query_wire::{
    authorization, block_of, elements, form_encode, members_of, opt_element, outputs_of,
    target_health_of,
};

/// The stack the estate is deployed as, and the token its resource names are built from.
const STACK: &str = "albos-stale-targets";
const TOKEN: &str = "albos-stale";

/// The addresses the template pre-registers with both routed groups: they are inside the
/// estate's own subnets and nothing answers on them, which is what makes them STALE.
const STALE: [&str; 2] = ["10.80.4.37", "10.80.8.112"];

/// Every output the template declares, which a client reads the estate's identity out of.
const DECLARED_OUTPUTS: &[&str] = &[
    "AlarmName",
    "AlbArn",
    "AlbDnsName",
    "ApiTgArn",
    "DashboardsTgArn",
    "DomainEndpoint",
    "DomainName",
    "TwinTgArn",
    "VpcId",
];

/// How long a leg waits for the state it polls for, and how often it looks.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(100);

/// The estate: a VPC with two private subnets and a stale one, a group for the load balancer
/// and one for the domain, an OpenSearch domain inside the VPC, an internal Application Load
/// Balancer, two `ip` target groups pre-registered with the stale addresses — one reached by
/// the listener's default action and one by a RULE of it — a twin group nothing routes to, and
/// an alarm over the load balancer's own unhealthy-host count.
fn template() -> String {
    let stale_targets = json!([{"Id": STALE[0]}, {"Id": STALE[1]}]);
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an internal ALB in front of a VPC search domain, with stale ip targets",
        "Parameters": {
            "Token": {"Type": "String"},
            "MasterPassword": {"Type": "String", "NoEcho": true},
        },
        "Resources": {
            "Vpc": {"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.80.0.0/16"}},
            "SubnetA": {"Type": "AWS::EC2::Subnet", "Properties": {
                "VpcId": {"Ref": "Vpc"},
                "CidrBlock": "10.80.4.0/24",
                "AvailabilityZone": format!("{REGION}a"),
            }},
            "SubnetB": {"Type": "AWS::EC2::Subnet", "Properties": {
                "VpcId": {"Ref": "Vpc"},
                "CidrBlock": "10.80.8.0/24",
                "AvailabilityZone": format!("{REGION}b"),
            }},
            "StaleSubnet": {"Type": "AWS::EC2::Subnet", "Properties": {
                "VpcId": {"Ref": "Vpc"},
                "CidrBlock": "10.80.12.0/24",
                "AvailabilityZone": format!("{REGION}c"),
            }},
            "AlbSg": {"Type": "AWS::EC2::SecurityGroup", "Properties": {
                "GroupDescription": "the load balancer group",
                "VpcId": {"Ref": "Vpc"},
            }},
            "DomainSg": {"Type": "AWS::EC2::SecurityGroup", "Properties": {
                "GroupDescription": "the search domain group",
                "VpcId": {"Ref": "Vpc"},
            }},
            "Domain": {"Type": "AWS::OpenSearchService::Domain", "Properties": {
                "DomainName": {"Fn::Sub": "${Token}-search"},
                "EngineVersion": "OpenSearch_2.11",
                "ClusterConfig": {"InstanceType": "t3.small.search", "InstanceCount": 2},
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10},
                "NodeToNodeEncryptionOptions": {"Enabled": true},
                "EncryptionAtRestOptions": {"Enabled": true},
                "DomainEndpointOptions": {"EnforceHTTPS": true},
                "AdvancedSecurityOptions": {
                    "Enabled": true,
                    "InternalUserDatabaseEnabled": true,
                    "MasterUserOptions": {
                        "MasterUserName": "diagnosis",
                        "MasterUserPassword": {"Ref": "MasterPassword"},
                    },
                },
                "VPCOptions": {
                    "SubnetIds": [{"Ref": "SubnetA"}],
                    "SecurityGroupIds": [{"Ref": "DomainSg"}],
                },
            }},
            "Alb": {"Type": "AWS::ElasticLoadBalancingV2::LoadBalancer", "Properties": {
                "Name": {"Fn::Sub": "${Token}-alb"},
                "Type": "application",
                // INTERNAL: the estate attaches no internet gateway to the VPC it declares.
                "Scheme": "internal",
                "SecurityGroups": [{"Ref": "AlbSg"}],
                "Subnets": [{"Ref": "SubnetA"}, {"Ref": "SubnetB"}],
            }},
            "DashboardsTg": {"Type": "AWS::ElasticLoadBalancingV2::TargetGroup", "Properties": {
                "Name": {"Fn::Sub": "${Token}-dash"},
                "Port": 443,
                "Protocol": "HTTPS",
                "TargetType": "ip",
                "VpcId": {"Ref": "Vpc"},
                "HealthCheckPath": "/_dashboards",
                "Targets": stale_targets,
            }},
            "ApiTg": {"Type": "AWS::ElasticLoadBalancingV2::TargetGroup", "Properties": {
                "Name": {"Fn::Sub": "${Token}-api"},
                "Port": 443,
                "Protocol": "HTTPS",
                "TargetType": "ip",
                "VpcId": {"Ref": "Vpc"},
                "HealthCheckPath": "/",
                "Targets": stale_targets,
            }},
            "TwinTg": {"Type": "AWS::ElasticLoadBalancingV2::TargetGroup", "Properties": {
                "Name": {"Fn::Sub": "${Token}-twin"},
                "Port": 443,
                "Protocol": "HTTPS",
                "TargetType": "ip",
                "VpcId": {"Ref": "Vpc"},
                "HealthCheckPath": "/",
                "Targets": stale_targets,
            }},
            "HttpListener": {"Type": "AWS::ElasticLoadBalancingV2::Listener", "Properties": {
                "LoadBalancerArn": {"Ref": "Alb"},
                "Port": 80,
                "Protocol": "HTTP",
                "DefaultActions": [{"Type": "forward", "TargetGroupArn": {"Ref": "DashboardsTg"}}],
            }},
            "ApiRule": {"Type": "AWS::ElasticLoadBalancingV2::ListenerRule", "Properties": {
                "ListenerArn": {"Ref": "HttpListener"},
                "Priority": 10,
                "Conditions": [{"Field": "path-pattern", "Values": ["/api/*"]}],
                "Actions": [{"Type": "forward", "TargetGroupArn": {"Ref": "ApiTg"}}],
            }},
            "UnhealthyAlarm": {"Type": "AWS::CloudWatch::Alarm", "Properties": {
                "AlarmName": {"Fn::Sub": "${Token}-unhealthy-hosts"},
                "Namespace": "AWS/ApplicationELB",
                "MetricName": "UnHealthyHostCount",
                "Statistic": "Maximum",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": 1,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                "TreatMissingData": "notBreaching",
                "Dimensions": [
                    {
                        "Name": "LoadBalancer",
                        "Value": {"Fn::GetAtt": ["Alb", "LoadBalancerFullName"]},
                    },
                    {
                        "Name": "TargetGroup",
                        "Value": {"Fn::GetAtt": ["DashboardsTg", "TargetGroupFullName"]},
                    },
                ],
            }},
        },
        "Outputs": {
            "VpcId": {"Value": {"Ref": "Vpc"}},
            "DomainName": {"Value": {"Ref": "Domain"}},
            "DomainEndpoint": {"Value": {"Fn::GetAtt": ["Domain", "DomainEndpoints.vpc"]}},
            "AlbDnsName": {"Value": {"Fn::GetAtt": ["Alb", "DNSName"]}},
            "AlbArn": {"Value": {"Ref": "Alb"}},
            "DashboardsTgArn": {"Value": {"Ref": "DashboardsTg"}},
            "ApiTgArn": {"Value": {"Ref": "ApiTg"}},
            "TwinTgArn": {"Value": {"Ref": "TwinTg"}},
            "AlarmName": {"Value": {"Ref": "UnhealthyAlarm"}},
        },
    })
    .to_string()
}

/// One Amazon EC2 ec2Query call, for the one leg that reads the domain's own interfaces.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2", REGION))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    String::from_utf8_lossy(response.body()).to_string()
}

/// The identifiers of the in-use interfaces Amazon OpenSearch Service placed in the VPC for
/// `domain`, filtered the way a client looks for them: by the description that service gives
/// them and by their status.
async fn domain_interfaces(router: &MultiServiceRouter, domain: &str) -> Vec<String> {
    let described = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[
            ("Filter.1.Name", "description"),
            ("Filter.1.Value.1", &format!("ES {domain}")),
            ("Filter.2.Name", "status"),
            ("Filter.2.Value.1", "in-use"),
        ],
    )
    .await;
    elements(&described, "networkInterfaceId")
}

/// The `address -> state` map `DescribeTargetHealth` reports for one target group.
async fn target_states(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let body = elbv2(
        router,
        "the estate's target health",
        "DescribeTargetHealth",
        &[("TargetGroupArn", arn)],
    )
    .await;
    let list = block_of(&body, "TargetHealthDescriptions").unwrap_or_default();
    members_of(list)
        .into_iter()
        .filter_map(|member| {
            let id = elements(block_of(member, "Target")?, "Id")
                .into_iter()
                .next()?;
            let state = elements(target_health_of(member), "State")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some((id, state))
        })
        .collect()
}

/// Look at both routed groups until every stale address in each reports `wanted`.
async fn both_groups_reaching(router: &MultiServiceRouter, groups: [&str; 2], wanted: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut seen: Vec<BTreeMap<String, String>> = Vec::new();
        for group in groups {
            seen.push(target_states(router, group).await);
        }
        if seen.iter().all(|states| {
            STALE
                .iter()
                .all(|address| states.get(*address).map(String::as_str) == Some(wanted))
        }) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case the stale targets of both routed groups: expected every one to reach \
             {wanted:?}, got {seen:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Look at both routed groups until neither holds a registration any longer, which is what a
/// client that drains a group before tearing it down waits on.
async fn both_groups_draining_empty(router: &MultiServiceRouter, groups: [&str; 2]) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut seen: Vec<BTreeMap<String, String>> = Vec::new();
        for group in groups {
            seen.push(target_states(router, group).await);
        }
        if seen.iter().all(BTreeMap::is_empty) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case draining both routed groups: expected both to read empty, got {seen:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Register the stale addresses with `group`, as a client re-stating what it already has does.
async fn register_stale(router: &MultiServiceRouter, group: &str) {
    elbv2(
        router,
        "re-registering the stale addresses",
        "RegisterTargets",
        &[
            ("TargetGroupArn", group),
            ("Targets.member.1.Id", STALE[0]),
            ("Targets.member.2.Id", STALE[1]),
        ],
    )
    .await;
}

/// Deregister the stale addresses from `group`.
async fn deregister_stale(router: &MultiServiceRouter, group: &str) {
    elbv2(
        router,
        "draining the stale addresses",
        "DeregisterTargets",
        &[
            ("TargetGroupArn", group),
            ("Targets.member.1.Id", STALE[0]),
            ("Targets.member.2.Id", STALE[1]),
        ],
    )
    .await;
}

#[tokio::test]
async fn the_alb_opensearch_stale_target_lifecycle_settles_at_every_wait() {
    let router = build_router();
    let body = template();

    // Phase 1 — deploy.
    let (status, created) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", body.as_str()),
            ("Parameters.member.1.ParameterKey", "Token"),
            ("Parameters.member.1.ParameterValue", TOKEN),
            ("Parameters.member.2.ParameterKey", "MasterPassword"),
            ("Parameters.member.2.ParameterValue", "Aa1!aaaaaaaa"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case deploy: expected 200 from CreateStack, got {status} with {created}"
    );

    let described = settle_stack(&router, "deploy", STACK).await;
    let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "case deploy: expected the estate to deploy, got {stack_status:?} with reasons {:?}",
        resource_reasons(&router, STACK).await
    );

    let outputs = outputs_of(&described);
    for key in DECLARED_OUTPUTS {
        assert!(
            outputs.get(*key).is_some_and(|value| !value.is_empty()),
            "case deploy: expected the stack to serve {key:?}, got {outputs:?}"
        );
    }
    let dashboards = outputs["DashboardsTgArn"].clone();
    let api = outputs["ApiTgArn"].clone();
    let twin = outputs["TwinTgArn"].clone();
    let domain = outputs["DomainName"].clone();

    // Phase 2 — set up: the domain is active, it holds the interfaces a client reads its
    // in-VPC addresses from, and the stale targets of both ROUTED groups — one reached by the
    // listener's default action, one by a rule of it — reach the unhealthy verdict.
    let reported = describe_domain(&router, "setup", &domain).await;
    assert_eq!(
        reported.get("Processing").and_then(serde_json::Value::as_bool),
        Some(false),
        "case setup: the deployed domain is reported settled, got {reported}"
    );
    let interfaces = domain_interfaces(&router, &domain).await;
    assert!(
        !interfaces.is_empty(),
        "case setup: the active domain holds at least one in-use interface, found none"
    );

    both_groups_reaching(&router, [&dashboards, &api], "unhealthy").await;
    let twin_states = target_states(&router, &twin).await;
    for address in STALE {
        assert_eq!(
            twin_states.get(address).map(String::as_str),
            Some("unused"),
            "case setup: a target of the group nothing routes to is checked by nothing, \
             got {twin_states:?}"
        );
    }

    // ...and a client that registers the stale addresses AGAIN re-states what the groups
    // already hold: the verdict their checks reached stands rather than being started over.
    for group in [&dashboards, &api] {
        register_stale(&router, group).await;
    }
    for group in [&dashboards, &api] {
        let states = target_states(&router, group).await;
        for address in STALE {
            assert_eq!(
                states.get(address).map(String::as_str),
                Some("unhealthy"),
                "case setup: re-registering a target the group holds keeps the verdict its \
                 checks reached, got {states:?}"
            );
        }
    }

    // Phase 3 — clean up: both routed groups drain to empty, which is the wait a client makes
    // before tearing the estate down. Neither group configured a deregistration delay.
    for group in [&dashboards, &api] {
        deregister_stale(&router, group).await;
    }
    both_groups_draining_empty(&router, [&dashboards, &api]).await;

    // Phase 4 — destroy: the stack is torn down and the domain's own interfaces go with it.
    let (status, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case destroy: expected 200 from DeleteStack, got {status} with {deleted}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (code, body) = cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        // A deleted stack is not resolvable by name at all, which is the other terminal answer
        // a client polling a teardown accepts.
        if code != 200 || reported == "DELETE_COMPLETE" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case destroy: expected the stack to reach a terminal status, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = domain_interfaces(&router, &domain).await;
        if held.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case destroy: expected the domain's interfaces to be released, got {held:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}
