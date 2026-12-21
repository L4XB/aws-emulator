// SPDX-License-Identifier: CC0-1.0

//! Which network a project or a compute fleet may be attached to.
//!
//! RULE under test: a `vpcConfig` is ONE attachment to ONE VPC, so every subnet and every
//! security group it names has to belong to the VPC it names — a subnet belongs to exactly
//! one VPC and so does a security group, and no build environment could hold an interface
//! outside the VPC it is placed in or be governed by a group policing a different one. A
//! configuration naming a resource of another VPC is therefore refused with the modelled
//! `InvalidInputException` (HTTP 400), stating that the VPC id does not match the VPC of the
//! subnets, or of the security groups, and NOTHING is persisted: the name the refused create
//! asked for is reported as not found afterwards. The rule holds wherever that structure is
//! accepted — `CreateProject`, `UpdateProject`, `CreateFleet` and `UpdateFleet` — each of
//! which replaces it whole.
//!
//! Which VPC a subnet or a group belongs to is not this service's to know: Amazon EC2 owns
//! both, so this suite builds its network through EC2's own API over the one shared engine
//! and names the ids EC2 minted, which is the same source the handlers resolve them against.
//!
//! The rows differ along what the rule generalises over: which kind of resource belongs
//! elsewhere, whether it is the only one named or one of several, which VPC the request names
//! as its own, and a configuration naming only one kind of resource.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::project_build_lifecycle::{call, create_project_body, error_type, REGION};

/// The error a configuration EC2's records contradict is refused with, as the `__type` a
/// client branches on carries it.
const INVALID_INPUT: &str = "InvalidInputException";

/// What CodeBuild states when the SUBNETS do not belong to the VPC the request named. Fixed
/// text: no identifier of the request is echoed into it.
const SUBNET_MISMATCH: &str = "Invalid vpc config: vpc ID doesn't match vpc for the subnets";

/// What CodeBuild states when the SECURITY GROUPS do not belong to it.
const GROUP_MISMATCH: &str =
    "Invalid vpc config: vpc ID doesn't match vpc for the security groups";

/// One emulator carrying Amazon EC2 and CodeBuild over ONE shared engine, with an EC2 client
/// over the in-process callback — the very seam the handlers resolve a `vpcConfig` over.
struct Account {
    router: MultiServiceRouter,
    ec2: ::aws_sdk_ec2::Client,
}

/// Build that emulator.
fn account() -> Account {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    Account {
        router,
        ec2: ::aws_sdk_ec2::Client::from_conf(config),
    }
}

/// One VPC of the account, with one subnet and one security group EC2 minted in it.
struct Vpc {
    vpc_id: String,
    subnet_id: String,
    group_id: String,
}

impl Account {
    /// Mint a VPC over `cidr`, a subnet of `subnet_cidr` in it and a security group named
    /// `name`, each through Amazon EC2's own API — so every identifier below is one EC2
    /// really holds, reported in the VPC it really belongs to.
    async fn vpc(&self, case: &str, cidr: &str, subnet_cidr: &str, name: &str) -> Vpc {
        let created = self
            .ec2
            .create_vpc()
            .cidr_block(cidr)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create {cidr}: {error:?}"));
        let vpc_id = created
            .vpc()
            .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
            .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report the VPC it minted"))
            .to_string();
        let subnet = self
            .ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(subnet_cidr)
            .availability_zone(format!("{REGION}a"))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the subnet {subnet_cidr}: {error:?}")
            });
        let subnet_id = subnet
            .subnet()
            .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateSubnet must report the subnet it minted")
            })
            .to_string();
        let group = self
            .ec2
            .create_security_group()
            .vpc_id(&vpc_id)
            .group_name(name)
            .description(format!("the {name} group"))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the group {name}: {error:?}")
            });
        let group_id = group
            .group_id()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateSecurityGroup must report the group it minted")
            })
            .to_string();
        Vpc {
            vpc_id,
            subnet_id,
            group_id,
        }
    }
}

/// Which VPC a row takes a resource from.
#[derive(Debug, Clone, Copy)]
enum Owner {
    /// The VPC the request names as its own.
    Named,
    /// The other VPC of the account.
    Other,
}

/// The `vpcConfig` a row sends: the VPC it names, the subnets it names and the groups it
/// names, each by which VPC it was minted in.
///
/// A kind of resource the row names NONE of is left out of the structure altogether, so the
/// configuration the read reports back is comparable with the one that was sent.
fn vpc_config(named: &Vpc, other: &Vpc, subnets: &[Owner], groups: &[Owner]) -> Value {
    let owner = |of: &Owner| match of {
        Owner::Named => named,
        Owner::Other => other,
    };
    let mut config = json!({"vpcId": named.vpc_id});
    if !subnets.is_empty() {
        config["subnets"] = json!(subnets
            .iter()
            .map(|of| owner(of).subnet_id.clone())
            .collect::<Vec<String>>());
    }
    if !groups.is_empty() {
        config["securityGroupIds"] = json!(groups
            .iter()
            .map(|of| owner(of).group_id.clone())
            .collect::<Vec<String>>());
    }
    config
}

/// The names `BatchGetProjects` reports it holds no project for.
async fn projects_not_found(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let (status, read) = call(router, "BatchGetProjects", json!({"names": [name]})).await;
    assert_eq!(
        status, 200,
        "BatchGetProjects {name:?}: expected 200, got {status} with {read}"
    );
    read["projectsNotFound"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(str::to_string))
        .collect()
}

/// RULE: `CreateProject` stores a `vpcConfig` exactly when every subnet and every security
/// group it names belongs to the VPC it names, and refuses one that names a resource of
/// another VPC — naming the subnets or the security groups — with nothing persisted.
#[tokio::test]
async fn a_project_is_attached_only_to_one_vpcs_own_subnets_and_groups() {
    let account = account();
    let here = account.vpc("setup", "10.0.0.0/16", "10.0.1.0/24", "here").await;
    let there = account
        .vpc("setup", "10.1.0.0/16", "10.1.1.0/24", "there")
        .await;

    /// One row: the case, which VPC the request names as its own, the subnets it names, the
    /// groups it names, and the sentence it must be refused with — `None` for a
    /// configuration that is stored.
    type Row = (
        &'static str,
        Owner,
        Vec<Owner>,
        Vec<Owner>,
        Option<&'static str>,
    );
    let rows: Vec<Row> = vec![
        (
            "a subnet and a group of the VPC itself",
            Owner::Named,
            vec![Owner::Named],
            vec![Owner::Named],
            None,
        ),
        (
            "the other VPC's own subnet and group, named as its own",
            Owner::Other,
            vec![Owner::Named],
            vec![Owner::Named],
            None,
        ),
        (
            "subnets only, of the VPC itself",
            Owner::Named,
            vec![Owner::Named],
            vec![],
            None,
        ),
        (
            "groups only, of the VPC itself",
            Owner::Named,
            vec![],
            vec![Owner::Named],
            None,
        ),
        (
            "a security group of another VPC",
            Owner::Named,
            vec![Owner::Named],
            vec![Owner::Other],
            Some(GROUP_MISMATCH),
        ),
        (
            "a security group of another VPC beside one of its own",
            Owner::Named,
            vec![Owner::Named],
            vec![Owner::Named, Owner::Other],
            Some(GROUP_MISMATCH),
        ),
        (
            "groups only, one of another VPC",
            Owner::Named,
            vec![],
            vec![Owner::Other],
            Some(GROUP_MISMATCH),
        ),
        (
            "a subnet of another VPC",
            Owner::Named,
            vec![Owner::Other],
            vec![Owner::Named],
            Some(SUBNET_MISMATCH),
        ),
        (
            "a subnet of another VPC beside one of its own",
            Owner::Named,
            vec![Owner::Named, Owner::Other],
            vec![Owner::Named],
            Some(SUBNET_MISMATCH),
        ),
        (
            // Both kinds belong elsewhere: the subnets are judged first, the order
            // `VpcConfig` lays its members out in.
            "a subnet and a group of another VPC",
            Owner::Named,
            vec![Owner::Other],
            vec![Owner::Other],
            Some(SUBNET_MISMATCH),
        ),
    ];

    for (index, (case, own, subnets, groups, refusal)) in rows.into_iter().enumerate() {
        let (named, other) = match own {
            Owner::Named => (&here, &there),
            Owner::Other => (&there, &here),
        };
        let name = format!("vpc-config-row-{index}");
        let config = vpc_config(named, other, &subnets, &groups);
        let (status, body) = call(
            &account.router,
            "CreateProject",
            create_project_body(&name, json!({"vpcConfig": config.clone()})),
        )
        .await;
        match refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the configuration {config} to be stored, got \
                     {status} with {body}"
                );
                // ROUND TRIP: what the create stored is what the read reports.
                let (read_status, read) =
                    call(&account.router, "BatchGetProjects", json!({"names": [&name]})).await;
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: expected BatchGetProjects to answer 200, got {read_status} \
                     with {read}"
                );
                assert_eq!(
                    read["projects"][0]["vpcConfig"], config,
                    "case {case:?}: expected the stored project to report {config}, got {}",
                    read["projects"][0]["vpcConfig"]
                );
            }
            Some(sentence) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected {config} to be refused with 400, got {status} with \
                     {body}"
                );
                assert_eq!(
                    error_type(&body),
                    INVALID_INPUT,
                    "case {case:?}: expected {INVALID_INPUT}, got {body}"
                );
                assert_eq!(
                    body["message"].as_str(),
                    Some(sentence),
                    "case {case:?}: expected the message {sentence:?}, got {body}"
                );
                // Nothing is persisted by a refused create: the name it asked for is one the
                // account holds no project under.
                let missing = projects_not_found(&account.router, &name).await;
                assert_eq!(
                    missing,
                    vec![name.clone()],
                    "case {case:?}: expected {name:?} to be reported as not found, got \
                     {missing:?}"
                );
            }
        }
    }
}

/// RULE: the same membership rule gates every operation that ACCEPTS a `vpcConfig` —
/// `UpdateProject`, `CreateFleet` and `UpdateFleet` beside the create — and a refused call
/// leaves the resource it named exactly as it was.
#[tokio::test]
async fn every_operation_that_accepts_a_vpc_config_applies_the_same_rule() {
    let account = account();
    let here = account.vpc("setup", "10.0.0.0/16", "10.0.1.0/24", "here").await;
    let there = account
        .vpc("setup", "10.1.0.0/16", "10.1.1.0/24", "there")
        .await;
    let own = vpc_config(&here, &there, &[Owner::Named], &[Owner::Named]);
    let cross_subnet = vpc_config(&here, &there, &[Owner::Other], &[Owner::Named]);
    let cross_group = vpc_config(&here, &there, &[Owner::Named], &[Owner::Other]);

    // The project and the fleet each operation below addresses, both stored with a
    // configuration of the VPC's own resources.
    let (status, created) = call(
        &account.router,
        "CreateProject",
        create_project_body("vpc-config-updates", json!({"vpcConfig": own.clone()})),
    )
    .await;
    assert_eq!(
        status, 200,
        "the project this suite updates must be created, got {status} with {created}"
    );
    let (status, fleet) = call(
        &account.router,
        "CreateFleet",
        json!({
            "name": "vpc-config-fleet",
            "baseCapacity": 1,
            "environmentType": "LINUX_CONTAINER",
            "computeType": "BUILD_GENERAL1_SMALL",
            "vpcConfig": own.clone(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fleet this suite updates must be created, got {status} with {fleet}"
    );
    let fleet_arn = fleet["fleet"]["arn"]
        .as_str()
        .expect("CreateFleet must report the fleet's ARN")
        .to_string();

    /// One row: the case, the operation, the request it sends with `vpcConfig` filled in,
    /// and the sentence it must be refused with.
    type Row = (&'static str, &'static str, Value, &'static str);
    let rows: Vec<Row> = vec![
        (
            "an update replacing a project's network with another VPC's subnet",
            "UpdateProject",
            json!({"name": "vpc-config-updates", "vpcConfig": cross_subnet.clone()}),
            SUBNET_MISMATCH,
        ),
        (
            "an update replacing a project's network with another VPC's group",
            "UpdateProject",
            json!({"name": "vpc-config-updates", "vpcConfig": cross_group.clone()}),
            GROUP_MISMATCH,
        ),
        (
            "a fleet created in another VPC's subnet",
            "CreateFleet",
            json!({
                "name": "vpc-config-refused-fleet",
                "baseCapacity": 1,
                "environmentType": "LINUX_CONTAINER",
                "computeType": "BUILD_GENERAL1_SMALL",
                "vpcConfig": cross_subnet.clone(),
            }),
            SUBNET_MISMATCH,
        ),
        (
            "a fleet created with another VPC's group",
            "CreateFleet",
            json!({
                "name": "vpc-config-refused-fleet",
                "baseCapacity": 1,
                "environmentType": "LINUX_CONTAINER",
                "computeType": "BUILD_GENERAL1_SMALL",
                "vpcConfig": cross_group.clone(),
            }),
            GROUP_MISMATCH,
        ),
        (
            "an update replacing a fleet's network with another VPC's subnet",
            "UpdateFleet",
            json!({"arn": fleet_arn, "vpcConfig": cross_subnet.clone()}),
            SUBNET_MISMATCH,
        ),
        (
            "an update replacing a fleet's network with another VPC's group",
            "UpdateFleet",
            json!({"arn": fleet_arn, "vpcConfig": cross_group.clone()}),
            GROUP_MISMATCH,
        ),
    ];

    for (case, operation, body, sentence) in rows {
        let (status, answer) = call(&account.router, operation, body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to refuse {body} with 400, got {status} with \
             {answer}"
        );
        assert_eq!(
            error_type(&answer),
            INVALID_INPUT,
            "case {case:?}: expected {INVALID_INPUT}, got {answer}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(sentence),
            "case {case:?}: expected the message {sentence:?}, got {answer}"
        );
    }

    // A refused update leaves the resource it named exactly as it was.
    let (status, read) = call(
        &account.router,
        "BatchGetProjects",
        json!({"names": ["vpc-config-updates"]}),
    )
    .await;
    assert_eq!(status, 200, "the project must still be read back, got {read}");
    assert_eq!(
        read["projects"][0]["vpcConfig"], own,
        "the refused updates must leave the project attached to {own}, got {}",
        read["projects"][0]["vpcConfig"]
    );
    let (status, read) = call(
        &account.router,
        "BatchGetFleets",
        json!({"names": [fleet_arn]}),
    )
    .await;
    assert_eq!(status, 200, "the fleet must still be read back, got {read}");
    assert_eq!(
        read["fleets"][0]["vpcConfig"], own,
        "the refused updates must leave the fleet attached to {own}, got {}",
        read["fleets"][0]["vpcConfig"]
    );
    // And the fleet the refused create asked for was never minted: a NAME the account holds
    // no fleet under resolves to nothing at all (`crate::fleet_lifecycle` owns that rule).
    let (status, read) = call(
        &account.router,
        "BatchGetFleets",
        json!({"names": ["vpc-config-refused-fleet"]}),
    )
    .await;
    assert_eq!(status, 200, "the fleet read must answer, got {read}");
    assert_eq!(
        read["fleets"],
        json!([]),
        "the refused creates must have minted no fleet, got {read}"
    );
}
