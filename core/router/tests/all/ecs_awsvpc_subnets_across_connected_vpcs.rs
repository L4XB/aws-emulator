// SPDX-License-Identifier: CC0-1.0

//! Two VPCs that a transit gateway joins are still TWO VPCs for an `awsvpc` placement.
//!
//! RULE: a placement in the `awsvpc` network mode configures ONE elastic network interface,
//! created in one subnet of one VPC — `AwsVpcConfiguration$subnets`
//! (`smithy_query(query="doc", shape="AwsVpcConfiguration", member="subnets")`) states "All
//! specified subnets must be from the same VPC". Membership of a VPC is what that rule is
//! about, and it is not reachability: a subnet of another VPC stays a subnet of another VPC
//! however the two networks are wired together, so a `subnets` list reaching two of them
//! describes an interface that could never be created. Such a placement is refused with the
//! modelled `InvalidParameterException` (HTTP 400,
//! `smithy_query(query="operation", operation="CreateService")`) stating what that member
//! requires — `All input subnets must be from the same VPC.`, fixed text with no variable part,
//! which is the sentence for the fault of the LIST and so is not the sentence that names ONE
//! offending security group — and nothing of it is stored, which the service's own describe
//! reports as a name the cluster holds nothing under.
//!
//! WHAT THIS SUITE ADDS over the one-network tables that already cover how many subnets and
//! groups a placement names and where each comes from: the networks here are CONNECTED, and
//! the second one is another service's. The account holds an application VPC and a cache VPC,
//! each attached to one transit gateway, with an ElastiCache cache subnet group placed over the
//! cache VPC's subnets — so each row's refusal or acceptance is read against two networks that
//! really can reach each other and that two different services really hold resources in.
//!
//! This suite lives beside the router because the halves belong to different services: the
//! VPCs, their subnets, their security groups, the transit gateway and its attachments are
//! Amazon EC2's resources, the cache subnet group is Amazon ElastiCache's, and the cluster and
//! the service are Amazon ECS's — all minted and read through their own operations on ONE
//! shared engine, as the production router mounts them. Nothing reaches into a state struct;
//! every assertion is a wire answer.
//!
//! The rows differ along what the rule generalises over: which of the two attached VPCs each
//! named subnet comes from, the POSITION of the subnet of the other VPC, how many subnets the
//! list names, whether the two subnets of different VPCs share an Availability Zone, and
//! whether the placement names a security group at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_elasticache_cache_subnet_group_pins_its_occupied_subnets::{
    create_subnet_group, ec2_call, ec2_vpc, elasticache,
};
use crate::query_wire::{element, elements};

/// The Region every request below is signed for, which is the Region the shared EC2 and
/// ElastiCache harness this suite calls through signs for — so the subnets a placement names
/// are subnets of the Region the placement is made in.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix of Amazon ECS's `awsJson1_1` operations.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// The cluster every placement below is made in.
const CLUSTER: &str = "tgwconnectedestate";

/// The `awsvpc`, Fargate-capable family every placement below places.
const FAMILY: &str = "tgwconnectedfamily";

/// The image the one container starts from; irrelevant to this rule, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The error code every refusal of this rule carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence a placement whose `subnets` reach two VPCs earns: no single entry is the
/// offending one, so it states the rule the member carries rather than naming a resource.
const SUBNETS_OF_ONE_VPC: &str = "All input subnets must be from the same VPC.";

/// `Failure$reason` Amazon ECS reports for a described name the cluster holds nothing under.
const MISSING: &str = "MISSING";

/// One emulator carrying Amazon EC2, Amazon ElastiCache and Amazon ECS over ONE shared engine,
/// as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticache_amazonelasticachev9::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
    router
}

/// One Amazon EC2 action that must succeed, answered with its XML body.
async fn ec2(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> String {
    let reply = ec2_call(router, action, members).await;
    assert_eq!(
        reply.status, 200,
        "setup: EC2 {action} must succeed, got {} with {}",
        reply.status, reply.body
    );
    reply.body
}

/// One answer of Amazon ECS: its HTTP status and its body as JSON (`Value::Null` when the
/// answer is not JSON at all).
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The bare shape name of the `awsJson` error code, or `""` on success.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The error envelope's message, or `""` when the answer carries none.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// Call one Amazon ECS operation over its `awsJson1_1` wire.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> Reply {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/ecs\
                 /aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("serialize the request body"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Reply {
        status: response.status().as_u16(),
        body: serde_json::from_slice(response.body()).unwrap_or(Value::Null),
    }
}

/// One Amazon ECS call that must be served, answered with its body.
async fn ecs_ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let reply = ecs(router, operation, body).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected ECS {operation} to answer 200, got {} with {}",
        reply.status, reply.body
    );
    reply.body
}

/// The list member of a body, an absent one reading as empty.
fn list(body: &Value, member: &str) -> Vec<Value> {
    body.get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The ids a stored configuration's `subnets` or `securityGroups` reports.
fn ids(configured: &Value, member: &str) -> Vec<String> {
    list(configured, member)
        .iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The two connected networks of the account, and what each holds.
struct Estate {
    router: MultiServiceRouter,
    /// The application VPC's two subnets, in zone order.
    app_subnets: Vec<String>,
    /// A security group of the application VPC.
    app_group: String,
    /// The cache VPC's two subnets, in zone order.
    cache_subnets: Vec<String>,
    /// A security group of the cache VPC.
    cache_group: String,
}

/// A security group of `vpc`, minted by Amazon EC2's own action.
async fn security_group(router: &MultiServiceRouter, name: &str, vpc: &str) -> String {
    element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", name),
                ("GroupDescription", "a group of this network"),
                ("VpcId", vpc),
            ],
        )
        .await,
        "groupId",
    )
}

/// Build the estate the rows are read against: an application VPC and a cache VPC, each
/// attached to ONE transit gateway, the cache VPC's subnets held by an ElastiCache cache subnet
/// group, and an Amazon ECS cluster with an `awsvpc` revision to place.
///
/// Every grounds this suite leans on is asserted here off the owning service's own read: that
/// the two VPCs really are attached to the one gateway (so they really can reach each other),
/// and that the cache subnet group really sits in the second VPC (so that VPC really is another
/// service's network) — never assumed.
async fn estate() -> Estate {
    let case = "the estate";
    let router = emulator();
    let zone_a = format!("{REGION}a");
    let zone_b = format!("{REGION}b");
    let zones = [zone_a.as_str(), zone_b.as_str()];

    let app = ec2_vpc(&router, 40, &zones).await;
    let cache = ec2_vpc(&router, 41, &zones).await;
    let app_group = security_group(&router, "tgwc-app-group", &app.id).await;
    let cache_group = security_group(&router, "tgwc-cache-group", &cache.id).await;

    // The two networks are WIRED TOGETHER: one transit gateway, with each VPC attached to it
    // through a subnet of its own.
    let gateway = element(&ec2(&router, "CreateTransitGateway", &[]).await, "transitGatewayId");
    let mut attachments = Vec::new();
    for (vpc, subnet) in [(&app.id, &app.subnets[0]), (&cache.id, &cache.subnets[0])] {
        attachments.push(element(
            &ec2(
                &router,
                "CreateTransitGatewayVpcAttachment",
                &[
                    ("TransitGatewayId", gateway.as_str()),
                    ("VpcId", vpc.as_str()),
                    ("SubnetIds.1", subnet.as_str()),
                ],
            )
            .await,
            "transitGatewayAttachmentId",
        ));
    }
    let described = ec2(
        &router,
        "DescribeTransitGatewayVpcAttachments",
        &[
            ("TransitGatewayAttachmentIds.1", attachments[0].as_str()),
            ("TransitGatewayAttachmentIds.2", attachments[1].as_str()),
        ],
    )
    .await;
    let mut attached: Vec<String> = elements(&described, "vpcId");
    attached.sort();
    let mut expected = vec![app.id.clone(), cache.id.clone()];
    expected.sort();
    assert_eq!(
        attached, expected,
        "case {case:?}: expected both VPCs to be attached to the transit gateway, got {described}"
    );
    let joined: Vec<String> = elements(&described, "transitGatewayId");
    assert_eq!(
        joined,
        vec![gateway.clone(), gateway.clone()],
        "case {case:?}: expected both attachments to join the one gateway, got {described}"
    );

    // And the second network is the CACHE's: a cache subnet group of Amazon ElastiCache placed
    // over its subnets, which that service reports sitting in that VPC.
    create_subnet_group(&router, case, "tgwc-cache-group-placement", &cache.subnets).await;
    let group_read = elasticache(
        &router,
        "DescribeCacheSubnetGroups",
        &[("CacheSubnetGroupName", "tgwc-cache-group-placement")],
    )
    .await;
    assert_eq!(
        group_read.status, 200,
        "case {case:?}: the cache subnet group must be readable, got {} with {}",
        group_read.status, group_read.body
    );
    assert_eq!(
        element(&group_read.body, "VpcId"),
        cache.id,
        "case {case:?}: expected the cache subnet group in the cache VPC, got {}",
        group_read.body
    );

    ecs_ok(&router, "CreateCluster", json!({ "clusterName": CLUSTER }), case).await;
    ecs_ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{ "name": "web", "image": IMAGE, "memory": 128 }],
        }),
        case,
    )
    .await;

    Estate {
        router,
        app_subnets: app.subnets,
        app_group,
        cache_subnets: cache.subnets,
        cache_group,
    }
}

/// One row: the subnets and the security groups a placement names, and the sentence it earns —
/// `None` when ONE of the two connected VPCs holds every subnet it names, so it is made.
struct Row {
    case: &'static str,
    subnets: Vec<String>,
    groups: Vec<String>,
    refusal: Option<&'static str>,
}

/// The rows: which attached VPC each named subnet comes from, the position of the subnet of the
/// other one, how many subnets are named, whether two subnets of different VPCs share a zone,
/// and whether a security group is named at all — with the rows inside ONE of the two connected
/// networks as the controls that show what a refusal reports is the second VPC rather than the
/// connectivity or the shape of the request.
fn rows(estate: &Estate) -> Vec<Row> {
    let app = &estate.app_subnets;
    let cache = &estate.cache_subnets;
    vec![
        Row {
            case: "one subnet of the attached application VPC",
            subnets: vec![app[0].clone()],
            groups: vec![estate.app_group.clone()],
            refusal: None,
        },
        Row {
            case: "both subnets of the attached application VPC",
            subnets: vec![app[0].clone(), app[1].clone()],
            groups: vec![estate.app_group.clone()],
            refusal: None,
        },
        Row {
            case: "both subnets of the attached cache VPC",
            subnets: vec![cache[0].clone(), cache[1].clone()],
            groups: vec![estate.cache_group.clone()],
            refusal: None,
        },
        Row {
            case: "a cache-VPC subnet of the same zone after an application-VPC subnet",
            subnets: vec![app[0].clone(), cache[0].clone()],
            groups: vec![estate.app_group.clone()],
            refusal: Some(SUBNETS_OF_ONE_VPC),
        },
        Row {
            case: "a cache-VPC subnet of another zone after an application-VPC subnet",
            subnets: vec![app[0].clone(), cache[1].clone()],
            groups: vec![estate.app_group.clone()],
            refusal: Some(SUBNETS_OF_ONE_VPC),
        },
        Row {
            case: "a cache-VPC subnet before an application-VPC subnet",
            subnets: vec![cache[0].clone(), app[0].clone()],
            groups: vec![estate.cache_group.clone()],
            refusal: Some(SUBNETS_OF_ONE_VPC),
        },
        Row {
            case: "both application-VPC subnets and one of the cache VPC",
            subnets: vec![app[0].clone(), app[1].clone(), cache[1].clone()],
            groups: vec![estate.app_group.clone()],
            refusal: Some(SUBNETS_OF_ONE_VPC),
        },
        Row {
            case: "the two attached subnets and no security group at all",
            subnets: vec![app[0].clone(), cache[0].clone()],
            groups: Vec::new(),
            refusal: Some(SUBNETS_OF_ONE_VPC),
        },
    ]
}

/// The `networkConfiguration` a row sends, with `securityGroups` left out of the request
/// entirely when the row names none.
fn configuration(subnets: &[String], groups: &[String]) -> Value {
    let mut awsvpc = json!({ "subnets": subnets });
    if !groups.is_empty() {
        awsvpc["securityGroups"] = json!(groups);
    }
    json!({ "awsvpcConfiguration": awsvpc })
}

/// The `awsvpcConfiguration` the cluster's service `name` reports, read back through
/// `DescribeServices`, and `None` for a name the cluster holds no service under — which the
/// same call has to report as a failure carrying the reason it uses for a described resource it
/// found nothing for.
async fn stored_configuration(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
) -> Option<Value> {
    let described = ecs_ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    if let Some(service) = list(&described, "services").first() {
        return Some(service["networkConfiguration"]["awsvpcConfiguration"].clone());
    }
    let failures = list(&described, "failures");
    assert_eq!(
        failures.len(),
        1,
        "case {case:?}: expected the unheld name reported as one failure, got {described}"
    );
    assert_eq!(
        failures[0]["reason"].as_str().unwrap_or_default(),
        MISSING,
        "case {case:?}: expected the unheld name reported {MISSING}, got {described}"
    );
    let arn = failures[0]["arn"].as_str().unwrap_or_default().to_string();
    let tail = format!("service/{CLUSTER}/{name}");
    assert!(
        arn.ends_with(&tail),
        "case {case:?}: expected the failure to name {tail:?}, got {arn:?}"
    );
    None
}

#[tokio::test]
async fn a_service_cannot_place_its_interface_across_two_connected_vpcs() {
    let estate = estate().await;
    let router = &estate.router;

    for (index, row) in rows(&estate).iter().enumerate() {
        let case = row.case;
        let name = format!("tgwcsvc{index}");
        let reply = ecs(
            router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": name,
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "launchType": "FARGATE",
                "networkConfiguration": configuration(&row.subnets, &row.groups),
            }),
        )
        .await;

        let Some(expected) = row.refusal else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the service to be created, got {} with {}",
                reply.status, reply.body
            );
            // What one VPC holds is stored, so the accepted configuration reads back through
            // the service's own describe exactly as it was named.
            let configured = stored_configuration(router, &name, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be stored"));
            assert_eq!(
                ids(&configured, "subnets"),
                row.subnets,
                "case {case:?}: expected the subnets to read back, got {configured}"
            );
            assert_eq!(
                ids(&configured, "securityGroups"),
                row.groups,
                "case {case:?}: expected the security groups to read back, got {configured}"
            );
            continue;
        };

        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected a placement across two VPCs to be refused, got {} with {}",
            reply.status, reply.body
        );
        assert_eq!(
            (reply.error_code().as_str(), reply.message()),
            (INVALID_PARAMETER, expected),
            "case {case:?}: expected {expected:?}, got {}",
            reply.body
        );
        // The refused create stored nothing: the name it asked for holds no service, which the
        // describe above asserts is reported as the missing resource it is.
        let stored = stored_configuration(router, &name, case).await;
        assert!(
            stored.is_none(),
            "case {case:?}: expected no service stored under {name}, got {stored:?}"
        );
    }
}
