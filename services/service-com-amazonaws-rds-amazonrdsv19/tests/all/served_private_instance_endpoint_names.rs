// SPDX-License-Identifier: CC0-1.0

//! WHAT a DB instance that is not publicly accessible publishes as its endpoint, and WHICH address
//! that value resolves to.
//!
//! RULE under test: `Endpoint$Address` is "the DNS address of the DB instance", and a DB instance
//! created with `PubliclyAccessible` false is reached inside the VPC of its DB subnet group alone —
//! "the DNS endpoint resolves to the public IP address from outside of the DB instance's virtual
//! private cloud" is what the TRUE value asks for. So such an instance publishes the NAME Amazon
//! RDS gives it, and that name resolves to the PRIVATE address the instance holds on the interface
//! Amazon EC2 created for it in one of that group's subnets — an address inside that subnet's own
//! CIDR — whatever data plane this emulator answers for the instance. A PUBLICLY accessible
//! instance, which a client outside the VPC reaches, publishes the address that plane is answered
//! at instead, and a resolver is asked nothing about an address.
//!
//! The rows differ along what the rule generalises over: the ENGINE — both wires this emulator
//! serves a data plane for (MySQL and PostgreSQL) and one it serves none for — and, for each,
//! whether the instance is publicly accessible. The name every private row publishes is then held
//! to the whole rule:
//!
//! 1. it is the DNS form Amazon RDS publishes, and no address literal;
//! 2. the register every resolver of this emulator asks for the names a service published
//!    (`service_common::published_resource_names`) answers it with exactly the address EC2 assigned
//!    that instance's interface, and that address lies inside the CIDR of the subnet EC2 placed the
//!    interface in;
//! 3. the register the components that carry an in-VPC query ask
//!    (`service_common::vpc_resource_names`) answers the same name with the same address inside
//!    that VPC;
//! 4. every other name under the zone that name sits in is established NOT to exist;
//! 5. where this emulator serves the instance's engine wire, a client handed that pair reaches the
//!    instance's own plane — at the name and at the address the name resolves to
//!    (`service_common::dialable_data_planes`, the register an in-process client dials through).
//!
//! Amazon EC2 is mounted beside Amazon RDS on ONE engine and driven through the AWS SDK over the
//! router's own in-process callback (`crate::db_subnet_group_ec2_zones::Account`), so every subnet
//! id, CIDR and address in an assertion is one EC2 MINTED, read back from EC2 itself rather than
//! computed the way the code under test computes it.
//!
//! The sibling suite `crate::vpc_instance_endpoint_names` drives the in-VPC half of the rule for
//! the engines this emulator serves no plane for, and `crate::served_endpoint_authority_is_an_own_address`
//! the published pair of a resource a client outside the VPC reaches; neither covers what a PRIVATE
//! instance of a served engine publishes, which is this suite's subject.

use ::service_com_amazonaws_ec2_amazonec2::state::cidr_block_contains_address;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister,
};
use ::service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use service_com_amazonaws_rds_amazonrdsv19::state as st;

use crate::db_instances::{call_in, expect_ok, subtrees, text, REGION};
use crate::db_subnet_group_ec2_zones::Account;
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The CIDR block of the VPC this suite builds its subnets in, outside every other suite's block
/// so the networks can exist side by side.
const VPC_CIDR: &str = "10.63.0.0/16";

/// The CIDR blocks of the two subnets the DB subnet group holds, one per zone: a group must cover
/// at least two Availability Zones.
const SUBNET_CIDRS: [&str; 2] = ["10.63.1.0/24", "10.63.2.0/24"];

/// The class every instance below is created with: the smallest burstable one.
const CLASS: &str = "db.t3.micro";

/// The DB subnet group every instance below is placed in.
const GROUP: &str = "emu-privname-subnets";

/// One row: the engine the instance runs and whether it is publicly accessible.
struct Row {
    /// What this row is a case of.
    case: &'static str,
    /// The instance's identifier.
    identifier: &'static str,
    /// `Engine`.
    engine: &'static str,
    /// `PubliclyAccessible`, which is what decides whether the instance publishes its NAME.
    publicly_accessible: bool,
    /// Whether this emulator answers a data plane for that engine's wire, which is what makes the
    /// published pair one a client of this process can open a session on.
    served_wire: bool,
}

/// The rows: both wires this emulator serves, private and public, and an engine it serves no wire
/// for.
const ROWS: &[Row] = &[
    Row {
        case: "a private MySQL instance",
        identifier: "emu-privname-mysql",
        engine: "mysql",
        publicly_accessible: false,
        served_wire: true,
    },
    Row {
        case: "a private PostgreSQL instance",
        identifier: "emu-privname-pg",
        engine: "postgres",
        publicly_accessible: false,
        served_wire: true,
    },
    Row {
        case: "a private instance of an engine this emulator serves no wire for",
        identifier: "emu-privname-oracle",
        engine: "oracle-se2",
        publicly_accessible: false,
        served_wire: false,
    },
    Row {
        case: "a publicly accessible MySQL instance",
        identifier: "emu-privname-public",
        engine: "mysql",
        publicly_accessible: true,
        served_wire: true,
    },
];

/// Attach a new internet gateway to `vpc`, through EC2's own calls: a publicly accessible DB
/// instance asks for an endpoint that "resolves to the public IP address from outside of the DB
/// instance's virtual private cloud", which a VPC with no gateway attached cannot route, so the
/// contrast row's create needs one.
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

/// The address and the subnet EC2 reports for the network interface `interface_id`: what every
/// assertion about an address is made against.
async fn ec2_interface_address(account: &Account, interface_id: &str) -> (String, String) {
    let reported = account
        .ec2
        .describe_network_interfaces()
        .network_interface_ids(interface_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("EC2 must report the network interface {interface_id}: {error:?}")
        });
    let interface = reported
        .network_interfaces()
        .iter()
        .find(|interface| interface.network_interface_id() == Some(interface_id))
        .unwrap_or_else(|| panic!("EC2 must hold the network interface {interface_id}"));
    (
        interface
            .private_ip_address()
            .unwrap_or_else(|| panic!("EC2 reports an address for {interface_id}"))
            .to_string(),
        interface
            .subnet_id()
            .unwrap_or_else(|| panic!("EC2 reports a subnet for {interface_id}"))
            .to_string(),
    )
}

/// The CIDR block EC2 reports for `subnet_id`, which the instance's address has to lie inside.
async fn ec2_subnet_cidr(account: &Account, subnet_id: &str) -> String {
    account
        .ec2
        .describe_subnets()
        .subnet_ids(subnet_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the subnet {subnet_id}: {error:?}"))
        .subnets()
        .iter()
        .find_map(|subnet| subnet.cidr_block().map(str::to_string))
        .unwrap_or_else(|| panic!("EC2 reports a CIDR block for {subnet_id}"))
}

/// The interface one stored instance holds, as this service recorded it off EC2's answer, and
/// `None` for an instance EC2 placed none for.
fn stored_interface(account: &Account, identifier: &str) -> Option<st::VpcNetworkInterface> {
    let state = st::service_state(&*account.engine).expect("this service's store");
    let held = state
        .lock()
        .db_instances
        .get(&(REGION.to_string(), identifier.to_string()))
        .and_then(|instance| instance.vpc_interface.clone());
    held
}

/// Create the instance `row` names in [`GROUP`] and answer with the `Endpoint` it publishes once
/// the clock has brought it up: the address and the port.
async fn published_endpoint(account: &Account, row: &Row) -> (String, String) {
    expect_ok(
        row.case,
        call_in(
            &account.router,
            REGION,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier".to_string(), row.identifier.to_string()),
                ("Engine".to_string(), row.engine.to_string()),
                ("DBInstanceClass".to_string(), CLASS.to_string()),
                ("AllocatedStorage".to_string(), "20".to_string()),
                ("DBSubnetGroupName".to_string(), GROUP.to_string()),
                (
                    "PubliclyAccessible".to_string(),
                    row.publicly_accessible.to_string(),
                ),
            ],
        )
        .await,
    );
    // The instance comes up on the clock; the endpoint it publishes is read once it has.
    let (settled, _) = poll_until(
        row.case,
        "the DB instance reaching available",
        || read_instance(&account.router, row.identifier),
        |status, body| status == 200 && body.contains("<DBInstanceStatus>available"),
    )
    .await;
    let reported = subtrees(&settled, "DBInstance")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {:?}: the report carries the instance", row.case));
    (text(&reported, "Address"), text(&reported, "Port"))
}

/// RULE: see the module docs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_instance_publishes_a_name_that_resolves_to_its_address_in_its_subnets() {
    let account = Account::new();
    let zones = account.zones().await;
    let vpc = account.create_vpc(VPC_CIDR).await;
    let mut subnets = Vec::new();
    for (index, cidr) in SUBNET_CIDRS.iter().enumerate() {
        subnets.push(account.create_subnet(&vpc, cidr, &zones[index]).await);
    }
    expect_ok(
        "the DB subnet group",
        account.create_group(GROUP, &subnets).await,
    );
    attach_internet_gateway(&account, &vpc).await;
    let published_names = PublishedResourceNameRegister::of(&*account.engine)
        .expect("the engine vends the register of published resource names");
    let in_vpc_names = VpcResourceNameRegister::of(&*account.engine)
        .expect("the engine vends the register of in-VPC resource names");
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(&*account.engine)
        .expect("the engine vends the records of the planes it has opened");

    for row in ROWS {
        let case = row.case;
        let (published, port) = published_endpoint(&account, row).await;
        assert!(
            !published.is_empty(),
            "case {case:?}: the instance publishes an Endpoint.Address"
        );

        if row.publicly_accessible {
            // The contrast: an instance a client OUTSIDE the VPC reaches publishes the address its
            // plane is answered at, which is an address of this machine rather than a name — and a
            // resolver is asked nothing about an address.
            assert!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&published),
                "case {case:?}: expected the address this emulator answers the plane at, got \
                 {published:?}"
            );
            let answered = published_names.answer(&published);
            assert_eq!(
                answered, None,
                "case {case:?}: an address is no name this service answers for, got {answered:?}"
            );
            continue;
        }

        // 1. A private instance publishes the DNS form Amazon RDS gives it: the instance's own
        //    identifier, a server-assigned label, the Region and the endpoint domain — never an
        //    address literal.
        assert!(
            published.starts_with(&format!("{}.", row.identifier))
                && published.ends_with(&format!(".{REGION}.rds.amazonaws.com"))
                && published.parse::<std::net::IpAddr>().is_err(),
            "case {case:?}: expected the DNS form of this instance's endpoint, got {published:?}"
        );

        // 2. The instance is ON the network, and the published name resolves to the address EC2
        //    assigned its interface — which lies inside the CIDR of the subnet EC2 placed it in.
        let held = stored_interface(&account, row.identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the instance holds an interface EC2 created"));
        let (address, subnet_id) = ec2_interface_address(&account, &held.interface_id).await;
        assert!(
            subnets.contains(&subnet_id),
            "case {case:?}: the interface must sit in a subnet of the group {subnets:?}, got \
             {subnet_id:?}"
        );
        let cidr = ec2_subnet_cidr(&account, &subnet_id).await;
        assert!(
            cidr_block_contains_address(&cidr, &address),
            "case {case:?}: expected an address inside the subnet's own range {cidr:?}, got \
             {address:?}"
        );
        let expected = Some(PublishedNameAnswer::Addresses(vec![address
            .parse()
            .expect("EC2 assigns an IPv4 address")]));
        let answered = published_names.answer(&published);
        assert_eq!(
            answered, expected,
            "case {case:?}: the published name {published:?} must resolve to the instance's own \
             address {address:?}, got {answered:?}"
        );
        // The same name fully qualified and in another case is the same name.
        let qualified = format!("{}.", published.to_ascii_uppercase());
        let answered = published_names.answer(&qualified);
        assert_eq!(
            answered, expected,
            "case {case:?}: {qualified:?} names the same instance, got {answered:?}"
        );

        // 3. And inside the VPC the group's subnets are in, the same name is answered with the
        //    same address.
        let in_vpc = in_vpc_names.answer(&vpc, &published);
        assert_eq!(
            in_vpc,
            Some(InVpcNameAnswer::Addresses(vec![address
                .parse()
                .expect("EC2 assigns an IPv4 address")])),
            "case {case:?}: the name must be answered with {address:?} inside {vpc:?}, got \
             {in_vpc:?}"
        );

        // 4. Every other name under the zone that name sits in does NOT exist, which is what tells
        //    a live endpoint from one nothing published.
        let zone = published
            .splitn(3, '.')
            .nth(2)
            .unwrap_or_else(|| panic!("case {case:?}: {published:?} carries a zone"))
            .to_string();
        for (unpublished_case, unpublished) in [
            (
                "an instance identifier nothing published",
                format!("emu-privname-absent.abcdefghijkl.{zone}"),
            ),
            (
                "this instance's identifier under another minted label",
                format!("{}.abcdefghijkl.{zone}", row.identifier),
            ),
        ] {
            let answered = published_names.answer(&unpublished);
            assert!(
                matches!(answered, Some(PublishedNameAnswer::Nonexistent(ref authority))
                    if authority.zone == zone),
                "case {case:?} ({unpublished_case}): {unpublished:?} must be established not to \
                 exist under {zone:?}, got {answered:?}"
            );
        }

        // 5. And the pair a client composes from the published name is one that reaches THIS
        //    instance's own plane, at the name and at the address the name resolves to, for an
        //    engine whose wire this emulator serves.
        let port: u16 = port
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: the instance publishes a port, got {port:?}"));
        for (dialled_case, host) in [
            ("the published name", published.clone()),
            ("the address it resolves to", address.clone()),
        ] {
            let dialled = planes.dialable(&host, port);
            let served_by = dialled.as_ref().map(|dialled| dialled.served_by.clone());
            assert_eq!(
                served_by.as_deref(),
                row.served_wire.then_some("rds"),
                "case {case:?} ({dialled_case}): expected {host}:{port} to reach this service's \
                 own plane only where it serves the engine's wire, got {dialled:?}"
            );
        }
    }
}

/// The instance the modification below acts on, created reachable from outside its VPC.
const MODIFIED: &str = "emu-privname-modified";

/// RULE, over the MODIFICATION of the member that decides it: `ModifyDBInstance` changing
/// `PubliclyAccessible` moves what the instance publishes with it — to the NAME its own VPC answers
/// with its private address once it is reachable only there, and back to the address its plane is
/// answered at once it is reachable from outside — and the pair it publishes NOW is a pair that
/// reaches this instance's own plane.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_modification_moves_what_the_instance_publishes_and_what_reaches_its_plane() {
    let account = Account::new();
    let zones = account.zones().await;
    let vpc = account.create_vpc("10.64.0.0/16").await;
    let mut subnets = Vec::new();
    for (index, cidr) in ["10.64.1.0/24", "10.64.2.0/24"].iter().enumerate() {
        subnets.push(account.create_subnet(&vpc, cidr, &zones[index]).await);
    }
    let group = "emu-privname-modified-subnets";
    expect_ok(
        "the DB subnet group",
        account.create_group(group, &subnets).await,
    );
    attach_internet_gateway(&account, &vpc).await;
    let published_names = PublishedResourceNameRegister::of(&*account.engine)
        .expect("the engine vends the register of published resource names");
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(&*account.engine)
        .expect("the engine vends the records of the planes it has opened");

    let case = "an instance created reachable from outside its VPC";
    expect_ok(
        case,
        call_in(
            &account.router,
            REGION,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier".to_string(), MODIFIED.to_string()),
                ("Engine".to_string(), "mysql".to_string()),
                ("DBInstanceClass".to_string(), CLASS.to_string()),
                ("AllocatedStorage".to_string(), "20".to_string()),
                ("DBSubnetGroupName".to_string(), group.to_string()),
                ("PubliclyAccessible".to_string(), "true".to_string()),
            ],
        )
        .await,
    );
    let (settled, _) = poll_until(
        case,
        "the DB instance reaching available",
        || read_instance(&account.router, MODIFIED),
        |status, body| status == 200 && body.contains("<DBInstanceStatus>available"),
    )
    .await;
    let reported = subtrees(&settled, "DBInstance")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the report carries the instance"));
    let served_address = text(&reported, "Address");
    let port: u16 = text(&reported, "Port")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the instance publishes a port"));
    assert!(
        ::service_common::data_plane_addressing::names_the_loopback_interface(&served_address),
        "case {case:?}: expected the address this emulator answers the plane at, got \
         {served_address:?}"
    );

    // The address EC2 assigned the instance's interface, which is what its name stands for once it
    // is reachable only inside the VPC.
    let held = stored_interface(&account, MODIFIED)
        .unwrap_or_else(|| panic!("case {case:?}: the instance holds an interface EC2 created"));
    let (address, _subnet) = ec2_interface_address(&account, &held.interface_id).await;

    // (case, the value the modification sets, whether the instance then publishes its name)
    let rows: &[(&str, &str, bool)] = &[
        (
            "made reachable only inside its VPC",
            "false",
            true,
        ),
        (
            "made reachable from outside it again",
            "true",
            false,
        ),
    ];
    for (case, publicly_accessible, publishes_a_name) in rows {
        expect_ok(
            case,
            call_in(
                &account.router,
                REGION,
                "ModifyDBInstance",
                &[
                    ("DBInstanceIdentifier".to_string(), MODIFIED.to_string()),
                    (
                        "PubliclyAccessible".to_string(),
                        (*publicly_accessible).to_string(),
                    ),
                    ("ApplyImmediately".to_string(), "true".to_string()),
                ],
            )
            .await,
        );
        let (settled, _) = poll_until(
            case,
            "the modified DB instance settling back to available",
            || read_instance(&account.router, MODIFIED),
            |status, body| status == 200 && body.contains("<DBInstanceStatus>available"),
        )
        .await;
        let reported = subtrees(&settled, "DBInstance")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the report carries the instance"));
        let published = text(&reported, "Address");
        if *publishes_a_name {
            assert!(
                published.starts_with(&format!("{MODIFIED}."))
                    && published.parse::<std::net::IpAddr>().is_err(),
                "case {case:?}: expected the DNS form of this instance's endpoint, got \
                 {published:?}"
            );
            let answered = published_names.answer(&published);
            assert_eq!(
                answered,
                Some(PublishedNameAnswer::Addresses(vec![address
                    .parse()
                    .expect("EC2 assigns an IPv4 address")])),
                "case {case:?}: the published name {published:?} must resolve to the instance's \
                 own address {address:?}, got {answered:?}"
            );
        } else {
            assert_eq!(
                published, served_address,
                "case {case:?}: expected the address this emulator answers the plane at, got \
                 {published:?}"
            );
            let answered = published_names.answer(&format!("{MODIFIED}.{}", held.vpc_id));
            assert!(
                !matches!(answered, Some(PublishedNameAnswer::Addresses(_))),
                "case {case:?}: no name of this instance resolves to an address while it publishes \
                 one, got {answered:?}"
            );
        }
        // Whichever it publishes, the pair a client composes from it reaches this instance's own
        // plane — an endpoint nothing answers at is no endpoint.
        let dialled = planes.dialable(&published, port);
        let served_by = dialled.as_ref().map(|dialled| dialled.served_by.clone());
        assert_eq!(
            served_by.as_deref(),
            Some("rds"),
            "case {case:?}: expected {published}:{port} to reach this service's own plane, got \
             {dialled:?}"
        );
    }
}
