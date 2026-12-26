// SPDX-License-Identifier: CC0-1.0

//! The AUTO SCALING GROUP a FleetIQ game server group is built on — with the three crates whose
//! agreement the rule needs mounted on ONE engine here, in the crate that owns the game server
//! group: Amazon GameLift Servers creates the group, Amazon EC2 Auto Scaling owns the group it is
//! linked to, and Amazon EC2 owns the launch template that group launches from.
//!
//! THE RULE UNDER TEST: `CreateGameServerGroup` "creates the game server group, creates an
//! Auto Scaling group in your Amazon Web Services account, and establishes a link between the
//! two groups" — so once the game server group reaches `ACTIVE`, the service that OWNS Auto
//! Scaling groups really holds one under the game server group's own name, launching from the
//! launch template the create named, bounded by the capacity the create asked for, spreading
//! its capacity over the instance definitions (and their weights) the create stated, buying
//! On-Demand or Spot capacity as the balancing strategy states, placed where the create said
//! to place it, and carrying the scaling policy the create asked for. The identifier the game
//! server group reports for it is the ARN THAT service minted — "[t]he Amazon EC2 Auto Scaling
//! group ARN is initially null, since the group has not yet been created[;] this value is
//! added once the game server group status reaches ACTIVE".
//!
//! The rows differ along what the rule generalises over: HOW the create names the launch
//! template (by name, and by the id Amazon EC2 minted), WHICH balancing strategy it states
//! (the default it leaves out, and On-Demand only), whether the instance definitions carry
//! capacity WEIGHTS, WHERE the instances are placed (the Region's own Availability Zones by
//! default, and a VPC subnet Amazon EC2 minted), and whether a target-tracking scaling policy
//! is asked for.
//!
//! The single-service rules — what a created group reports, and how a request that cannot
//! describe a group is refused — are asserted in `game_server_groups.rs` beside this file.
//!
//! WHY ITS OWN ROUTER. This suite stands the three services up itself rather than through
//! `hosting_loop.rs`'s shared harness because that harness is what every OTHER suite of this
//! crate drives, and one of them — `game_server_groups.rs`'s
//! `a_group_whose_auto_scaling_group_cannot_be_created_settles_in_error` — asserts what a group
//! does when the service that owns Auto Scaling groups is NOT there to create one. Mounting it
//! into the shared harness would take that rule away. The Region, the request writer and the XML
//! readers are shared all the same (`crate::hosting_loop::REGION`, `crate::aws_query_wire`), so
//! nothing here addresses a different estate, or reads an answer differently, than the suites
//! beside it.
//!
//! WHERE IT RUNS. This suite drove the same rows from `core/router/tests/all/` until the one
//! integration-test target of that crate — which links every service crate of the workspace and
//! every suite of that directory at once — reached the compiled-code limit the merge gate
//! measures, where a binary that does not link blocks every release. It needs three services and
//! no started binary, and a service crate mounts its peers the way this crate's own harness
//! already mounts Amazon S3, the token service, Amazon SNS and Amazon SQS beside GameLift, so it
//! moved here with its rows, its rule and its assertions unchanged.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The Region every suite of this crate signs for, and the one request writer and element
// readers they drive a peer service's query wire through.
use crate::aws_query_wire::{
    authorization, block_of, element, members_of, nested_members_of, opt_element, query,
};
use crate::hosting_loop::REGION;

/// The API versions an ec2Query and an awsQuery request here carries.
const EC2_VERSION: &str = "2016-11-15";
const ASG_VERSION: &str = "2011-01-01";

/// What the launch template every row creates launches: an AMI and the instance type its own
/// version names, which is what makes it a template an Auto Scaling group can be configured
/// with at all.
const IMAGE_ID: &str = "ami-00000000000000001";
const TEMPLATE_INSTANCE_TYPE: &str = "t3.micro";

/// The two instance types the game server groups below define, both of them values the model
/// admits (`smithy_query shape=GameServerGroupInstanceType`).
const INSTANCE_TYPES: [&str; 2] = ["c5.large", "m5.large"];

/// The capacity bounds every row's group is created with.
const MIN_SIZE: i64 = 1;
const MAX_SIZE: i64 = 5;

/// The metric a FleetIQ scaling policy tracks, spelled out here rather than imported so a
/// wrong constant in the implementation cannot make this test pass: "[t]he scaling policy uses
/// the metric `PercentUtilizedGameServers`" (`CreateGameServerGroupInput$AutoScalingPolicy`).
const PERCENT_UTILIZED_GAME_SERVERS: &str = "PercentUtilizedGameServers";

/// How long a row waits for the game server group's activation to settle, and how often it
/// looks meanwhile. The deadline is generous and only here so a failure is a failure rather
/// than a hang: what is asserted is the CONDITION, never the wall clock.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// The three services whose agreement this rule needs, on ONE engine — GameLift beside the
/// service that owns Auto Scaling groups and the service that owns launch templates — the way
/// `core/router/src/lib.rs` mounts them. Each claims only requests scoped to its own signing
/// name, so every call below reaches the service it is addressed to.
pub(crate) fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_gamelift_gamelift::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_autoscaling_autoscaling_2011_01_01::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// Call one Amazon GameLift Servers operation over the awsJson1_1 wire its model declares.
pub(crate) async fn gamelift(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("gamelift.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("GameLift.{operation}"))
        .header("authorization", authorization("gamelift"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon GameLift Servers operation that must succeed.
pub(crate) async fn gamelift_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = gamelift(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with body {answered}"
    );
    answered
}

/// One Amazon EC2 action that must succeed.
pub(crate) async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "ec2", EC2_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must succeed, got {status} with body {body}"
    );
    body
}

/// One Amazon EC2 Auto Scaling action that must succeed.
pub(crate) async fn autoscaling(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "autoscaling", ASG_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must succeed, got {status} with body {body}"
    );
    body
}

/// One subnet of one VPC, created through Amazon EC2 itself so the id a group places into is
/// one that service minted.
async fn seed_subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = element(
        &ec2(router, case, "CreateVpc", &[("CidrBlock", "10.0.0.0/16")]).await,
        "vpcId",
    );
    element(
        &ec2(
            router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.0.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    )
}

/// How a row's create NAMES the launch template its group launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TemplateNamed {
    /// "A readable identifier for an existing Amazon EC2 launch template."
    ByName,
    /// "A unique identifier for an existing Amazon EC2 launch template" — the id Amazon EC2
    /// minted for it.
    ById,
}

/// One row: what the create states, and what the Auto Scaling group must then be.
struct Row {
    case: &'static str,
    /// The name BOTH groups carry.
    name: &'static str,
    named: TemplateNamed,
    /// `BalancingStrategy` the create states, or `None` to leave it out.
    balancing_strategy: Option<&'static str>,
    /// The capacity weight each instance definition states, or `None` for a definition that
    /// states none.
    weights: [Option<&'static str>; 2],
    /// The weight each override of the Auto Scaling group must then carry.
    expected_weights: [&'static str; 2],
    /// `InstancesDistribution$OnDemandPercentageAboveBaseCapacity` the group must carry.
    expected_on_demand_percentage: &'static str,
    /// Whether the create places the instances in a subnet of its own.
    places_in_a_subnet: bool,
    /// The target value a scaling policy is asked for with, or `None` for a create that asks
    /// for none.
    target_value: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a group naming its launch template by name, stating no strategy, no weights \
               and no placement",
        name: "fleetiq-by-name",
        named: TemplateNamed::ByName,
        balancing_strategy: None,
        weights: [None, None],
        // "If no weight value is specified for an instance type, it is set to the default
        // value 1."
        expected_weights: ["1", "1"],
        // The default strategy buys Spot capacity, so none of the capacity above the base is
        // On-Demand.
        expected_on_demand_percentage: "0",
        places_in_a_subnet: false,
        target_value: None,
    },
    Row {
        case: "a group naming its launch template by id, buying On-Demand capacity only, \
               weighting both types, placed in its own subnet and scaled by a policy",
        name: "fleetiq.by-id",
        named: TemplateNamed::ById,
        balancing_strategy: Some("ON_DEMAND_ONLY"),
        weights: [Some("2"), Some("17")],
        expected_weights: ["2", "17"],
        expected_on_demand_percentage: "100",
        places_in_a_subnet: true,
        target_value: Some("75"),
    },
];

/// The game server group a read reports, once its activation has settled out of `NEW`. Waits
/// for the CONDITION under a generous deadline, and fails as a timeout rather than letting a
/// group that never settled be read as a wrong status.
async fn settled_group(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = gamelift_ok(
            router,
            case,
            "DescribeGameServerGroup",
            &json!({"GameServerGroupName": name}),
        )
        .await;
        let group = read["GameServerGroup"].clone();
        if group["Status"].as_str() != Some("NEW") {
            return group;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's activation never settled out of NEW, got {group}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_game_server_group_builds_its_auto_scaling_group_from_its_launch_template() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        // The launch template the group's instances come up from, created in the service that
        // OWNS launch templates, so the template the group resolves is one Amazon EC2 holds.
        let template_name = format!("{}-template", row.name);
        let created_template = ec2(
            &router,
            case,
            "CreateLaunchTemplate",
            &[
                ("LaunchTemplateName", template_name.as_str()),
                ("LaunchTemplateData.ImageId", IMAGE_ID),
                ("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
            ],
        )
        .await;
        let template_id = element(&created_template, "launchTemplateId");

        let subnet = match row.places_in_a_subnet {
            true => Some(seed_subnet(&router, case).await),
            false => None,
        };

        let mut request = json!({
            "GameServerGroupName": row.name,
            "RoleArn": format!("arn:aws:iam::{}:role/gamelift-fleetiq", engine::emulator_account_id()),
            "MinSize": MIN_SIZE,
            "MaxSize": MAX_SIZE,
            "LaunchTemplate": match row.named {
                TemplateNamed::ByName => json!({"LaunchTemplateName": &template_name}),
                TemplateNamed::ById => json!({"LaunchTemplateId": &template_id}),
            },
            "InstanceDefinitions": INSTANCE_TYPES
                .iter()
                .zip(row.weights)
                .map(|(instance_type, weight)| match weight {
                    Some(weight) => json!({"InstanceType": instance_type, "WeightedCapacity": weight}),
                    None => json!({"InstanceType": instance_type}),
                })
                .collect::<Vec<Value>>(),
        });
        if let Some(strategy) = row.balancing_strategy {
            request["BalancingStrategy"] = json!(strategy);
        }
        if let Some(subnet) = subnet.as_deref() {
            request["VpcSubnets"] = json!([subnet]);
        }
        if let Some(target_value) = row.target_value {
            request["AutoScalingPolicy"] = json!({
                "TargetTrackingConfiguration": {
                    "TargetValue": target_value.parse::<f64>().expect("a target value"),
                },
            });
        }

        let created = gamelift_ok(&router, case, "CreateGameServerGroup", &request).await;
        let group = created["GameServerGroup"].clone();
        assert_eq!(
            group["Status"].as_str(),
            Some("NEW"),
            "case {case:?}: expected the created group in NEW, got {group}"
        );
        assert!(
            group["AutoScalingGroupArn"].is_null(),
            "case {case:?}: the Auto Scaling group ARN is null until the group is ACTIVE, got \
             {group}"
        );

        // "ACTIVE - The game server group has been successfully created", which is when the
        // Auto Scaling group's ARN is reported.
        let settled = settled_group(&router, case, row.name).await;
        assert_eq!(
            settled["Status"].as_str(),
            Some("ACTIVE"),
            "case {case:?}: expected the group to reach ACTIVE, got {settled}"
        );
        let reported_arn = settled["AutoScalingGroupArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an ACTIVE group must report its Auto Scaling group ARN, got {settled}")
            })
            .to_string();

        // What the service that OWNS Auto Scaling groups really holds under that name.
        let described = autoscaling(
            &router,
            case,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.name)],
        )
        .await;
        assert_eq!(
            element(&described, "AutoScalingGroupName"),
            row.name,
            "case {case:?}: Auto Scaling must hold a group of the game server group's own \
             name, got {described}"
        );
        assert_eq!(
            element(&described, "AutoScalingGroupARN"),
            reported_arn,
            "case {case:?}: the ARN the game server group reports must be the one Auto Scaling \
             minted, got {described}"
        );
        assert_eq!(
            element(&described, "MinSize"),
            MIN_SIZE.to_string(),
            "case {case:?}: expected the group's MinSize, got {described}"
        );
        assert_eq!(
            element(&described, "MaxSize"),
            MAX_SIZE.to_string(),
            "case {case:?}: expected the group's MaxSize, got {described}"
        );

        // The launch source: the game server group's instance definitions are the types the
        // Auto Scaling group spreads its capacity over, so the group launches through a mixed
        // instances policy over the template the create named.
        let policy = block_of(&described, "MixedInstancesPolicy").unwrap_or_else(|| {
            panic!("case {case:?}: expected a MixedInstancesPolicy on the group, got {described}")
        });
        let specification = block_of(policy, "LaunchTemplateSpecification").unwrap_or_else(|| {
            panic!("case {case:?}: expected the policy's launch template, got {policy}")
        });
        match row.named {
            TemplateNamed::ByName => assert_eq!(
                opt_element(specification, "LaunchTemplateName").as_deref(),
                Some(template_name.as_str()),
                "case {case:?}: expected the group to launch from the template the create \
                 named, got {specification}"
            ),
            TemplateNamed::ById => assert_eq!(
                opt_element(specification, "LaunchTemplateId").as_deref(),
                Some(template_id.as_str()),
                "case {case:?}: expected the group to launch from the template the create \
                 named, got {specification}"
            ),
        }
        let overrides = block_of(policy, "Overrides").unwrap_or_else(|| {
            panic!("case {case:?}: expected the policy's instance-type overrides, got {policy}")
        });
        let reported: Vec<(String, String)> = members_of(overrides)
            .into_iter()
            .map(|member| {
                (
                    opt_element(member, "InstanceType").unwrap_or_default(),
                    opt_element(member, "WeightedCapacity").unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = INSTANCE_TYPES
            .iter()
            .zip(row.expected_weights)
            .map(|(instance_type, weight)| ((*instance_type).to_string(), weight.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the overrides {expected:?}, got {reported:?}"
        );
        let distribution = block_of(policy, "InstancesDistribution").unwrap_or_else(|| {
            panic!("case {case:?}: expected the policy's instances distribution, got {policy}")
        });
        assert_eq!(
            opt_element(distribution, "OnDemandPercentageAboveBaseCapacity").as_deref(),
            Some(row.expected_on_demand_percentage),
            "case {case:?}: expected the balancing strategy's own distribution, got \
             {distribution}"
        );

        // WHERE the group places its instances.
        match subnet.as_deref() {
            Some(subnet) => assert_eq!(
                opt_element(&described, "VPCZoneIdentifier").as_deref(),
                Some(subnet),
                "case {case:?}: expected the group to place into the subnet the create named, \
                 got {described}"
            ),
            None => {
                let zones = block_of(&described, "AvailabilityZones").unwrap_or_else(|| {
                    panic!("case {case:?}: expected the group's zones, got {described}")
                });
                let placed: Vec<&str> = members_of(zones);
                assert!(
                    placed.contains(&format!("{REGION}a").as_str()),
                    "case {case:?}: a group placed by default spans the Region's own zones, \
                     got {placed:?}"
                );
            }
        }

        // The scaling policy the create asked for, on the group that owns it.
        let policies = autoscaling(
            &router,
            case,
            "DescribePolicies",
            &[("AutoScalingGroupName", row.name)],
        )
        .await;
        let put = block_of(&policies, "ScalingPolicies").map_or_else(Vec::new, nested_members_of);
        match row.target_value {
            Some(target_value) => {
                assert_eq!(
                    put.len(),
                    1,
                    "case {case:?}: expected the one scaling policy the create asked for, got \
                     {policies}"
                );
                let policy = put[0];
                assert_eq!(
                    opt_element(policy, "PolicyType").as_deref(),
                    Some("TargetTrackingScaling"),
                    "case {case:?}: expected a target-tracking policy, got {policy}"
                );
                assert_eq!(
                    opt_element(policy, "MetricName").as_deref(),
                    Some(PERCENT_UTILIZED_GAME_SERVERS),
                    "case {case:?}: expected the policy to track the FleetIQ metric, got {policy}"
                );
                let tracked = opt_element(policy, "TargetValue").unwrap_or_default();
                assert_eq!(
                    tracked.parse::<f64>().ok(),
                    target_value.parse::<f64>().ok(),
                    "case {case:?}: expected the target value the create stated, got {policy}"
                );
            }
            None => assert!(
                put.is_empty(),
                "case {case:?}: a create asking for no scaling policy must put none, got \
                 {policies}"
            ),
        }
    }
}
