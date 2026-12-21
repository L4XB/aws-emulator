// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the NETWORK a database is placed in: whether a publicly accessible DB
//! instance may be created or modified in it, and which VPC the records taken OF a resource in
//! it report.
//!
//! Two rules, both about the VPC the DB subnet group a resource is placed in belongs to — the
//! VPC the service that OWNS subnets names for that group, which is the only VPC any of this
//! can be read from:
//!
//! 1. `PubliclyAccessible=true` asks for an instance whose "DNS endpoint resolves to the public
//!    IP address from outside of the DB instance's virtual private cloud", which a VPC with NO
//!    internet gateway attached cannot route: `CreateDBInstance` and `ModifyDBInstance` are
//!    refused with the modelled `InvalidVPCNetworkStateFault` (HTTP 400), nothing is created and
//!    nothing is changed. A VPC that HAS one serves the same request.
//! 2. `DBClusterSnapshot$VpcId` is the VPC the SOURCE CLUSTER sits in — the VPC of the DB subnet
//!    group it was created with, the very id `ec2:DescribeSubnets` and the group's own
//!    `DBSubnetGroup$VpcId` report — and never one this service minted for itself.
//!
//! Every expected value is one EC2 answered with, so no assertion recomputes what the code under
//! test computes, and every call goes over the wire through the same `MultiServiceRouter` the
//! production router uses, with Amazon EC2 — the service that owns VPCs, subnets and internet
//! gateways — mounted beside this one on the SAME engine
//! (`crate::db_subnet_group_ec2_zones::Account`).
//!
//! Nothing here waits on the clock: a transition this service owes is waited for by polling a
//! REPORTING call through this test target's one poll loop
//! (`crate::lifecycle_poll_loops::poll_until`), so what ends a wait is the CONDITION.

use service_com_amazonaws_rds_amazonrdsv19::state;

use crate::db_instances::{call, expect_error, expect_ok, subtrees, text, REGION};
use crate::db_subnet_group_ec2_zones::Account;
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The wire error `<Code>` the model binds `InvalidVPCNetworkStateFault` to
/// (`smithy_query(query="shape",shape="InvalidVPCNetworkStateFault")`: `awsQueryError` code
/// `InvalidVPCNetworkStateFault`, `httpResponseCode` 400).
const INVALID_VPC_NETWORK_STATE: &str = "InvalidVPCNetworkStateFault";

/// The wire error `<Code>` the model binds `DBInstanceNotFoundFault` to, which is what proves
/// the refused create left nothing behind.
const DB_INSTANCE_NOT_FOUND: &str = "DBInstanceNotFound";

/// The CIDR blocks this suite's VPCs take, outside every other suite's so each network can
/// exist beside them.
const VPC_CIDRS: [&str; 2] = ["10.70.0.0/16", "10.71.0.0/16"];

/// One network this suite builds: a VPC, two subnets in two zones, and the DB subnet group over
/// them.
struct Network {
    /// The VPC id EC2 minted.
    vpc: String,
    /// The DB subnet group's name.
    group: String,
    /// The subnets the group holds, as EC2 minted them.
    subnets: Vec<String>,
}

/// Build one network in `account`: a VPC at `cidr`, one subnet per zone, and a DB subnet group
/// named `group` over them. No internet gateway is attached — that is the caller's to do.
async fn network(account: &Account, index: usize, cidr: &str, group: &str) -> Network {
    let zones = account.zones().await;
    let vpc = account.create_vpc(cidr).await;
    let mut subnets = Vec::new();
    for (zone_index, zone) in zones.iter().take(2).enumerate() {
        subnets.push(
            account
                .create_subnet(
                    &vpc,
                    &format!("10.7{index}.{}.0/24", zone_index + 1),
                    zone,
                )
                .await,
        );
    }
    expect_ok(group, account.create_group(group, &subnets).await);
    Network {
        vpc,
        group: group.to_string(),
        subnets,
    }
}

/// The `VpcId` EC2 reports for `subnet_id`: what every VPC assertion below is made against,
/// read from the owner of subnets rather than derived here.
async fn vpc_of(account: &Account, subnet_id: &str) -> String {
    account
        .ec2
        .describe_subnets()
        .subnet_ids(subnet_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the subnet {subnet_id}: {error:?}"))
        .subnets()
        .iter()
        .find(|subnet| subnet.subnet_id() == Some(subnet_id))
        .and_then(::aws_sdk_ec2::types::Subnet::vpc_id)
        .unwrap_or_else(|| panic!("EC2 must report a VPC for the subnet {subnet_id}"))
        .to_string()
}

/// Attach a new internet gateway to `vpc`, through EC2's own calls.
async fn attach_internet_gateway(account: &Account, vpc: &str) {
    let gateway = account
        .ec2
        .create_internet_gateway()
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must create an internet gateway: {error:?}"))
        .internet_gateway()
        .and_then(::aws_sdk_ec2::types::InternetGateway::internet_gateway_id)
        .expect("CreateInternetGateway must report the gateway it minted")
        .to_string();
    account
        .ec2
        .attach_internet_gateway()
        .internet_gateway_id(&gateway)
        .vpc_id(vpc)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must attach {gateway} to {vpc}: {error:?}"));
}

/// Whether EC2 reports any internet gateway attached to `vpc` — the fact the refusal is
/// grounded in, asked of the service that owns gateways so no assertion assumes it.
async fn has_internet_gateway(account: &Account, vpc: &str) -> bool {
    let filter = ::aws_sdk_ec2::types::Filter::builder()
        .name("attachment.vpc-id")
        .values(vpc)
        .build();
    !account
        .ec2
        .describe_internet_gateways()
        .filters(filter)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the gateways of {vpc}: {error:?}"))
        .internet_gateways()
        .is_empty()
}

/// `CreateDBInstance` of a `postgres` instance placed in `group`.
async fn create_instance(
    account: &Account,
    identifier: &str,
    group: &str,
    publicly_accessible: bool,
) -> (u16, String) {
    call(
        &account.router,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", identifier.to_string()),
            ("DBInstanceClass", "db.t3.micro".to_string()),
            ("Engine", "postgres".to_string()),
            ("AllocatedStorage", "20".to_string()),
            ("MasterUsername", "postgres".to_string()),
            ("MasterUserPassword", "a-strong-password-1".to_string()),
            ("DBSubnetGroupName", group.to_string()),
            ("PubliclyAccessible", publicly_accessible.to_string()),
        ],
    )
    .await
}

/// `DescribeDBClusters` for one cluster, as the status and the body.
async fn read_cluster(
    router: &::smithy_server_runtime::MultiServiceRouter,
    identifier: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// `DescribeDBClusterSnapshots` for one snapshot, as the status and the body.
///
/// A function rather than a closure body so the future it answers OWNS the parameters it was
/// built from, which is what a poll loop needs.
async fn read_snapshot(
    router: &::smithy_server_runtime::MultiServiceRouter,
    identifier: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterSnapshots",
        &[("DBClusterSnapshotIdentifier", identifier.to_string())],
    )
    .await
}

/// The sentence Amazon RDS refuses a publicly accessible database in a gateway-less VPC with,
/// read from the one place this service words it so the suite and the handler cannot drift.
fn refusal_sentence() -> String {
    state::no_internet_gateway_message()
}

/// RULE 1: `PubliclyAccessible=true` is refused for a DB subnet group whose VPC has no internet
/// gateway attached — on the create and on the modify — and is served once the VPC has one. The
/// rows differ along the one fact the rule reads: whether the owner of gateways names a gateway
/// for the VPC the group belongs to.
#[tokio::test]
async fn a_publicly_accessible_instance_needs_an_internet_gateway_on_its_vpc() {
    let account = Account::new();
    let gateway_less = network(&account, 0, VPC_CIDRS[0], "emu-pub-no-gateway").await;
    let routed = network(&account, 1, VPC_CIDRS[1], "emu-pub-with-gateway").await;
    attach_internet_gateway(&account, &routed.vpc).await;

    // (case, the network, whether EC2 names a gateway for it, the instance identifier)
    let rows = [
        (
            "a VPC with no internet gateway attached",
            &gateway_less,
            false,
            "emu-pub-refused",
        ),
        (
            "a VPC with one attached",
            &routed,
            true,
            "emu-pub-served",
        ),
    ];

    for (case, built, expected_gateway, identifier) in rows {
        // The fact the rule reads, asked of the service that owns gateways.
        let attached = has_internet_gateway(&account, &built.vpc).await;
        assert_eq!(
            attached, expected_gateway,
            "case {case:?}: expected EC2 to report a gateway={expected_gateway}, got {attached}"
        );

        let answered = create_instance(&account, identifier, &built.group, true).await;
        if attached {
            let created = expect_ok(case, answered);
            assert_eq!(
                text(&created, "PubliclyAccessible"),
                "true",
                "case {case:?}: the instance is created publicly accessible, got {created}"
            );
            continue;
        }
        let body = expect_error(case, answered, 400, INVALID_VPC_NETWORK_STATE);
        assert_eq!(
            text(&body, "Message"),
            refusal_sentence(),
            "case {case:?}: expected Amazon RDS's sentence for a gateway-less VPC, got {body}"
        );
        // And NOTHING was created: the identifier the refused create named resolves to no
        // instance at all.
        expect_error(
            case,
            read_instance(&account.router, identifier).await,
            404,
            DB_INSTANCE_NOT_FOUND,
        );
    }

    // The same request with `PubliclyAccessible=false` is served in the gateway-less VPC: the
    // refusal is about reaching the instance from outside the VPC, not about the group.
    let private = "emu-pub-private";
    let created = expect_ok(
        "a private instance in the gateway-less VPC",
        create_instance(&account, private, &gateway_less.group, false).await,
    );
    assert_eq!(
        text(&created, "PubliclyAccessible"),
        "false",
        "a private instance is created in a VPC with no gateway, got {created}"
    );
    let (available, _) = poll_until(
        "a private instance in the gateway-less VPC",
        "the instance becomes available",
        || read_instance(&account.router, private),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    assert_eq!(
        text(&available, "PubliclyAccessible"),
        "false",
        "the available instance is not publicly accessible, got {available}"
    );

    // And TURNING IT ON is refused the same way, with the instance left exactly as it was.
    let modified = call(
        &account.router,
        "ModifyDBInstance",
        &[
            ("DBInstanceIdentifier", private.to_string()),
            ("PubliclyAccessible", "true".to_string()),
            ("ApplyImmediately", "true".to_string()),
        ],
    )
    .await;
    let body = expect_error(
        "turning public access on in a gateway-less VPC",
        modified,
        400,
        INVALID_VPC_NETWORK_STATE,
    );
    assert_eq!(
        text(&body, "Message"),
        refusal_sentence(),
        "the modify carries the same sentence as the create, got {body}"
    );
    let unchanged = expect_ok(
        "the instance after the refused modify",
        read_instance(&account.router, private).await,
    );
    assert_eq!(
        (
            text(&unchanged, "PubliclyAccessible"),
            text(&unchanged, "DBInstanceStatus")
        ),
        ("false".to_string(), "available".to_string()),
        "the refused modify changed nothing, got {unchanged}"
    );
}

/// RULE 2: the `VpcId` an available DB cluster snapshot reports is the VPC of the source
/// cluster's DB subnet group, as the owner of subnets names it — the same id the group itself
/// reports, and not one this service minted from the Region.
#[tokio::test]
async fn a_cluster_snapshot_reports_the_vpc_of_its_source_clusters_subnet_group() {
    let account = Account::new();
    let built = network(&account, 0, VPC_CIDRS[0], "emu-snap-vpc-group").await;
    let expected = vpc_of(&account, &built.subnets[0]).await;
    // The group's own answer, which a client correlating a backup with its network reads.
    let group = expect_ok(
        "the group the cluster is created in",
        account.describe_group(&built.group).await,
    );
    assert_eq!(
        text(&group, "VpcId"),
        expected,
        "the group reports the VPC EC2 named for its subnets, got {group}"
    );

    let cluster = "emu-snap-vpc-cluster";
    expect_ok(
        "the source cluster",
        call(
            &account.router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", cluster.to_string()),
                ("Engine", "aurora-postgresql".to_string()),
                ("MasterUsername", "postgres".to_string()),
                ("MasterUserPassword", "a-strong-password-1".to_string()),
                ("DBSubnetGroupName", built.group.clone()),
            ],
        )
        .await,
    );
    // The snapshot is taken once the cluster is available: a cluster still being created holds
    // no settled data to snapshot, which is its own modelled refusal.
    poll_until(
        "the source cluster",
        "the cluster becomes available",
        || read_cluster(&account.router, cluster),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    let snapshot = "emu-snap-vpc-snapshot";
    expect_ok(
        "the manual snapshot",
        call(
            &account.router,
            "CreateDBClusterSnapshot",
            &[
                ("DBClusterSnapshotIdentifier", snapshot.to_string()),
                ("DBClusterIdentifier", cluster.to_string()),
            ],
        )
        .await,
    );
    // The snapshot is reported once the clock has made it available, which is the state the
    // rule is about: a client correlates a backup with its network after it has finished.
    let (available, _) = poll_until(
        "the manual cluster snapshot",
        "the snapshot becomes available",
        || read_snapshot(&account.router, snapshot),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    let reported = subtrees(&available, "DBClusterSnapshot");
    assert_eq!(
        reported.len(),
        1,
        "exactly one snapshot is reported, got {available}"
    );
    let reported = &reported[0];
    assert_eq!(
        text(reported, "VpcId"),
        expected,
        "the snapshot reports the VPC of its source cluster's subnet group, got {reported}"
    );
    assert_eq!(
        text(reported, "PercentProgress"),
        "100",
        "the available snapshot has finished, got {reported}"
    );
    // And it is not the id this service mints from the Region alone, which is what the defect
    // reported: a client resolving THAT id finds no VPC in the account.
    assert_ne!(
        text(reported, "VpcId"),
        state::region_vpc_id(REGION),
        "the snapshot reports the VPC EC2 issued, not one minted from the Region, got {reported}"
    );
}
