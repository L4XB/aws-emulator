// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ModifyVerifiedAccessEndpoint`, driven over the wire the service
//! actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: a modify APPLIES THE MEMBERS THE REQUEST CARRIES to the stored Verified
//! Access endpoint, leaves every member it does not carry as it was, stamps the endpoint's
//! `LastUpdatedTime`, leaves it in the non-terminal `updating` status with the move back to
//! `active` owed to the clock, and answers the record the store now holds — so a later read of
//! the same endpoint reports what the modify left behind. Around that:
//!
//! 1. every KIND of endpoint applies exactly what the request carries, in its OWN options block
//!    and in the members shared by every kind, and the members the service owns (the endpoint
//!    id, the generated domain, the attachment type, `CreationTime`, the tags) and the ones only
//!    a create takes (the load balancer, the network interface, the CIDR, the RDS resources) are
//!    not touched;
//! 2. the answer is the store's record rather than the request echoed back, so
//!    `DescribeVerifiedAccessEndpoints` reports the same endpoint afterwards — and an endpoint
//!    moved to another group reports the instance THAT group belongs to;
//! 3. every EC2 resource the request references must be one the account holds, and each kind
//!    takes only its OWN options block: an unresolvable endpoint, group or subnet id, and a block
//!    belonging to another kind, are refused at HTTP 400 and NOTHING is applied;
//! 4. one `ClientToken` names one modification — a repeat applies nothing further, and the same
//!    token carrying a DIFFERENT request is refused rather than applied twice — and a `DryRun`
//!    reports the outcome the request would have had while writing nothing.
//!
//! Each table row is a distinct input along what the rule generalises over — which kind of
//! endpoint, which members the request carries, which reference is unresolvable and in which
//! form, which surplus block, how many port ranges — so no row is the specification. The kind
//! catalog is the model's own `VERIFIED_ACCESS_ENDPOINT_TYPE_VALUES`, so every published kind is
//! covered.
//!
//! The groups the endpoints hang off and the VPC resources their options blocks name are seeded
//! through the same insert seams the creating operations land on, the way the
//! [`super::verified_access_endpoints`] suite seeds them.

use std::time::Instant;

use ec2::ops::types::{VerifiedAccessGroup, VERIFIED_ACCESS_ENDPOINT_TYPE_VALUES};
use ec2::state::{
    availability_zones_in_region, ComAmazonawsEc2Amazonec2State as Ec2State, NetworkInterfaceSpec,
    SecurityGroupSpec, SubnetSpec, VerifiedAccessGroupRecord, MAX_CLIENT_TOKEN_CHARS,
    MAX_VERIFIED_ACCESS_ENDPOINT_PORT_RANGES, VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE,
    VERIFIED_ACCESS_ENDPOINT_STATUS_PENDING, VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING,
    VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER,
    VERIFIED_ACCESS_ENDPOINT_TYPE_NETWORK_INTERFACE, VERIFIED_ACCESS_ENDPOINT_TYPE_RDS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    as_timestamp, call, element, error_code, indexed, poll_deadline, POLL_INTERVAL,
};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The Verified Access instance the seeded group belongs to. Chosen by the test rather than
/// created: an endpoint reports the instance of its GROUP whatever that id is.
const INSTANCE_ID: &str = "vai-0123456789abcdef0";

/// A second instance, the one the OTHER group belongs to — so moving an endpoint between groups
/// has a different instance to land on.
const OTHER_INSTANCE_ID: &str = "vai-00000000000000001";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// What the seeded store holds, for the tables to name rows by.
struct Fixture {
    /// The group on [`INSTANCE_ID`] every endpoint under test hangs off.
    group_id: String,
    /// A second group, on [`OTHER_INSTANCE_ID`].
    other_group_id: String,
    /// A security group the endpoints are associated with.
    security_group_id: String,
    /// Three subnets the options blocks may name: the first two at create time, the third only
    /// through a modify.
    subnet_ids: Vec<String>,
    /// A network interface a `network-interface` endpoint targets.
    network_interface_id: String,
}

/// Stand up an emulator and seed the resources a create and a modify reference, the way the
/// creating operations would.
fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, Fixture) {
    let (router, engine) = super::ec2_query::emulator();
    let fixture = seed(&engine);
    (router, engine, fixture)
}

/// Write the referenced resources into the engine's store and report the ids they were given.
fn seed(engine: &engine::InMemoryEngine) -> Fixture {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();

    let vpc_id = guard.insert_vpc("10.0.0.0/16", false, "default", "available", REGION, Vec::new());
    let zones = availability_zones_in_region(REGION);
    let subnet_ids: Vec<String> = (0..3)
        .map(|index| {
            let zone = &zones[index];
            guard.insert_subnet(SubnetSpec {
                vpc_id: vpc_id.clone(),
                cidr_block: format!("10.0.{index}.0/24"),
                availability_zone: zone.zone_name.clone(),
                availability_zone_id: zone.zone_id.clone(),
                region: REGION.to_string(),
                state: "available".to_string(),
                default_for_az: false,
                map_public_ip_on_launch: false,
                tags: Vec::new(),
            })
        })
        .collect();
    let security_group_id = guard.insert_security_group(SecurityGroupSpec {
        vpc_id: vpc_id.clone(),
        group_name: "verified-access".to_string(),
        description: "reaches the application".to_string(),
        region: REGION.to_string(),
        tags: Vec::new(),
        ip_permissions: Vec::new(),
        ip_permissions_egress: Vec::new(),
    });
    let network_interface_id = guard
        .insert_network_interface(NetworkInterfaceSpec {
            subnet_id: subnet_ids[0].clone(),
            vpc_id,
            availability_zone: zones[0].zone_name.clone(),
            availability_zone_id: zones[0].zone_id.clone(),
            region: REGION.to_string(),
            description: "the application's interface".to_string(),
            groups: Vec::new(),
            private_ip_addresses: Vec::new(),
            interface_type: "interface".to_string(),
            attachment: None,
            requester: None,
            tags: Vec::new(),
            ..Default::default()
        })
        .expect("a seeded network interface");
    let group_id = seed_group(&mut guard, INSTANCE_ID, "the group under test");
    let other_group_id = seed_group(&mut guard, OTHER_INSTANCE_ID, "another group");

    Fixture {
        group_id,
        other_group_id,
        security_group_id,
        subnet_ids,
        network_interface_id,
    }
}

/// One Verified Access group on `instance_id`, through the writer seam
/// `CreateVerifiedAccessGroup` lands on.
fn seed_group(store: &mut Ec2State, instance_id: &str, description: &str) -> String {
    store.insert_verified_access_group(
        VerifiedAccessGroupRecord {
            view: VerifiedAccessGroup {
                verified_access_instance_id: Some(instance_id.to_string()),
                description: Some(description.to_string()),
                ..VerifiedAccessGroup::default()
            },
            ..VerifiedAccessGroupRecord::default()
        },
        REGION,
        None,
    )
}

/// The options block one KIND of endpoint is CREATED with, as its form parameters.
fn created_options(kind: &str, fixture: &Fixture) -> Params {
    match kind {
        VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER => [
            vec![
                p("LoadBalancerOptions.Protocol", "https"),
                p("LoadBalancerOptions.Port", "443"),
                p(
                    "LoadBalancerOptions.LoadBalancerArn",
                    "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/web/0a1b",
                ),
                p("LoadBalancerOptions.PortRange.1.FromPort", "8000"),
                p("LoadBalancerOptions.PortRange.1.ToPort", "8100"),
            ],
            indexed("LoadBalancerOptions.SubnetId", &[fixture.subnet_ids[0].as_str()]),
        ]
        .concat(),
        VERIFIED_ACCESS_ENDPOINT_TYPE_NETWORK_INTERFACE => vec![
            p(
                "NetworkInterfaceOptions.NetworkInterfaceId",
                fixture.network_interface_id.clone(),
            ),
            p("NetworkInterfaceOptions.Protocol", "http"),
            p("NetworkInterfaceOptions.Port", "80"),
            p("NetworkInterfaceOptions.PortRange.1.FromPort", "8000"),
            p("NetworkInterfaceOptions.PortRange.1.ToPort", "8000"),
        ],
        VERIFIED_ACCESS_ENDPOINT_TYPE_RDS => [
            vec![
                p("RdsOptions.Protocol", "tcp"),
                p("RdsOptions.Port", "5432"),
                p(
                    "RdsOptions.RdsDbInstanceArn",
                    "arn:aws:rds:us-west-2:000000000000:db:ledger",
                ),
                p("RdsOptions.RdsEndpoint", "ledger.example.test"),
            ],
            indexed("RdsOptions.SubnetId", &[fixture.subnet_ids[0].as_str()]),
        ]
        .concat(),
        // `cidr`, the remaining member of the catalog.
        _ => [
            vec![
                p("CidrOptions.Protocol", "tcp"),
                p("CidrOptions.Cidr", "10.0.1.0/24"),
                p("CidrOptions.PortRange.1.FromPort", "5000"),
                p("CidrOptions.PortRange.1.ToPort", "5000"),
            ],
            indexed("CidrOptions.SubnetId", &[fixture.subnet_ids[1].as_str()]),
        ]
        .concat(),
    }
}

/// The options block the MODIFY under test carries for one KIND, and the members the endpoint
/// must then report — every member of that kind's request block, so each block is exercised in
/// full.
fn modified_options(kind: &str, fixture: &Fixture) -> (Params, Vec<(&'static str, String)>) {
    match kind {
        VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER => (
            [
                vec![
                    p("LoadBalancerOptions.Protocol", "http"),
                    p("LoadBalancerOptions.Port", "8080"),
                    p("LoadBalancerOptions.PortRange.1.FromPort", "9000"),
                    p("LoadBalancerOptions.PortRange.1.ToPort", "9100"),
                ],
                indexed("LoadBalancerOptions.SubnetId", &[fixture.subnet_ids[2].as_str()]),
            ]
            .concat(),
            vec![
                ("protocol", "http".to_string()),
                ("port", "8080".to_string()),
                ("fromPort", "9000".to_string()),
                ("toPort", "9100".to_string()),
            ],
        ),
        VERIFIED_ACCESS_ENDPOINT_TYPE_NETWORK_INTERFACE => (
            vec![
                p("NetworkInterfaceOptions.Protocol", "https"),
                p("NetworkInterfaceOptions.Port", "8443"),
                p("NetworkInterfaceOptions.PortRange.1.FromPort", "7000"),
                p("NetworkInterfaceOptions.PortRange.1.ToPort", "7001"),
            ],
            vec![
                ("protocol", "https".to_string()),
                ("port", "8443".to_string()),
                ("fromPort", "7000".to_string()),
                ("toPort", "7001".to_string()),
            ],
        ),
        VERIFIED_ACCESS_ENDPOINT_TYPE_RDS => (
            [
                vec![
                    p("RdsOptions.Port", "6543"),
                    p("RdsOptions.RdsEndpoint", "ledger-replica.example.test"),
                ],
                indexed("RdsOptions.SubnetId", &[fixture.subnet_ids[2].as_str()]),
            ]
            .concat(),
            vec![
                ("port", "6543".to_string()),
                ("rdsEndpoint", "ledger-replica.example.test".to_string()),
                // The protocol is not a member of the RDS block a modify takes, so the endpoint
                // keeps the one its create set.
                ("protocol", "tcp".to_string()),
            ],
        ),
        _ => (
            vec![
                p("CidrOptions.PortRange.1.FromPort", "6000"),
                p("CidrOptions.PortRange.1.ToPort", "6001"),
            ],
            vec![
                ("fromPort", "6000".to_string()),
                ("toPort", "6001".to_string()),
                // Neither the CIDR nor the protocol is a member of the CIDR block a modify
                // takes, so both stay as the create set them.
                ("cidr", "10.0.1.0/24".to_string()),
                ("protocol", "tcp".to_string()),
            ],
        ),
    }
}

/// The create-only members of one KIND's options block: what no modify can move, because the
/// modelled request block carries no member for it.
fn create_only_members(kind: &str, fixture: &Fixture) -> Vec<(&'static str, String)> {
    match kind {
        VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER => vec![(
            "loadBalancerArn",
            "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/web/0a1b"
                .to_string(),
        )],
        VERIFIED_ACCESS_ENDPOINT_TYPE_NETWORK_INTERFACE => vec![(
            "networkInterfaceId",
            fixture.network_interface_id.clone(),
        )],
        VERIFIED_ACCESS_ENDPOINT_TYPE_RDS => vec![(
            "rdsDbInstanceArn",
            "arn:aws:rds:us-west-2:000000000000:db:ledger".to_string(),
        )],
        _ => vec![("cidr", "10.0.1.0/24".to_string())],
    }
}

/// Create one endpoint of `kind` on the group under test and answer `(its id, the create's
/// body)`.
async fn create_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    kind: &str,
    fixture: &Fixture,
) -> (String, String) {
    let params = [
        vec![
            p("VerifiedAccessGroupId", fixture.group_id.clone()),
            p("EndpointType", kind),
            p("AttachmentType", "vpc"),
            p("ApplicationDomain", format!("{kind}.example.test")),
            p(
                "DomainCertificateArn",
                "arn:aws:acm:us-west-2:000000000000:certificate/0a1b2c3d",
            ),
            p("EndpointDomainPrefix", "shop"),
            p("Description", format!("the {kind} endpoint")),
            p("TagSpecification.1.ResourceType", "verified-access-endpoint"),
            p("TagSpecification.1.Tag.1.Key", "Team"),
            p("TagSpecification.1.Tag.1.Value", "platform"),
        ],
        indexed("SecurityGroupId", &[fixture.security_group_id.as_str()]),
        created_options(kind, fixture),
    ]
    .concat();
    let (status, body) = call(router, REGION, "CreateVerifiedAccessEndpoint", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the create under test must succeed, got {status} with body {body}"
    );
    let endpoint_id = element(&body, "verifiedAccessEndpointId").unwrap_or_else(|| {
        panic!("case {case:?}: the create must report the endpoint it minted, got {body}")
    });
    (endpoint_id, body)
}

/// One `ModifyVerifiedAccessEndpoint` call on `endpoint_id`, with `params` beside the id.
async fn modify(
    router: &MultiServiceRouter,
    endpoint_id: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = vec![p("VerifiedAccessEndpointId", endpoint_id)];
    body.extend_from_slice(params);
    call(router, REGION, "ModifyVerifiedAccessEndpoint", &body).await
}

/// The `DescribeVerifiedAccessEndpoints` body for the one endpoint `endpoint_id`.
async fn describe(router: &MultiServiceRouter, case: &str, endpoint_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeVerifiedAccessEndpoints",
        &indexed("VerifiedAccessEndpointId", &[endpoint_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back describe must succeed, got {status} with body {body}"
    );
    body
}

/// Look again until `endpoint_id` reports `wanted`, or [`poll_deadline`] passes: what is waited
/// on is the STATUS the endpoint reports, never a span of time.
async fn poll_until_status(
    router: &MultiServiceRouter,
    case: &str,
    endpoint_id: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let body = describe(router, case, endpoint_id).await;
        if element(&body, "code").as_deref() == Some(wanted) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {endpoint_id} never reached {wanted:?}, last reported {:?}",
            element(&body, "code")
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: each KIND of endpoint applies exactly the members the request carries — the shared ones
/// and the ones of its OWN options block — leaves the ones it does not carry as they were, and
/// the service's own members are not touched. The answer is the stored record, so a later
/// describe reports the same endpoint.
#[tokio::test]
async fn a_modify_applies_what_it_carries_and_leaves_the_rest() {
    for kind in VERIFIED_ACCESS_ENDPOINT_TYPE_VALUES {
        let case = format!("a {kind} endpoint reconfigured");
        let (router, _engine, fixture) = emulator();
        let (endpoint_id, created) = create_endpoint(&router, &case, kind, &fixture).await;

        let (block, expected_block) = modified_options(kind, &fixture);
        let params = [vec![p("Description", "the reconfigured endpoint")], block].concat();
        let (status, body) = modify(&router, &endpoint_id, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );

        // The members the request carried, as the response reports them.
        let mut expected = vec![
            ("verifiedAccessEndpointId", endpoint_id.clone()),
            ("description", "the reconfigured endpoint".to_string()),
            // Reconfiguring an endpoint is work the service reports as under way.
            ("code", VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING.to_string()),
        ];
        expected.extend(expected_block.iter().cloned());
        // The members the SERVICE owns and the ones only a create takes are not touched.
        expected.extend([
            ("endpointType", (*kind).to_string()),
            ("attachmentType", "vpc".to_string()),
            ("verifiedAccessGroupId", fixture.group_id.clone()),
            ("verifiedAccessInstanceId", INSTANCE_ID.to_string()),
            ("applicationDomain", format!("{kind}.example.test")),
            (
                "domainCertificateArn",
                "arn:aws:acm:us-west-2:000000000000:certificate/0a1b2c3d".to_string(),
            ),
            (
                "endpointDomain",
                element(&created, "endpointDomain").unwrap_or_default(),
            ),
            (
                "creationTime",
                element(&created, "creationTime").unwrap_or_default(),
            ),
            ("customerManagedKeyEnabled", "false".to_string()),
            ("key", "Team".to_string()),
            ("value", "platform".to_string()),
        ]);
        expected.extend(create_only_members(kind, &fixture));

        for (member, value) in &expected {
            assert_eq!(
                element(&body, member).as_deref(),
                Some(value.as_str()),
                "case {case:?}: expected {member}={value:?}, got {:?}",
                element(&body, member)
            );
        }
        assert!(
            element(&body, "deletionTime").is_none(),
            "case {case:?}: a modify deletes nothing, so the endpoint has no deletion time, got \
             {body}"
        );
        // The subnets of the block the request set: the one it named, and not the one the create
        // named — a list the request carries REPLACES the stored one rather than adding to it.
        if kind == &VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER
            || kind == &VERIFIED_ACCESS_ENDPOINT_TYPE_RDS
        {
            let reported = element(&body, "subnetIdSet").unwrap_or_default();
            assert!(
                reported.contains(&fixture.subnet_ids[2])
                    && !reported.contains(&fixture.subnet_ids[0]),
                "case {case:?}: expected the subnet the modify named in the reported set, got \
                 {reported:?}"
            );
        }
        // The last updated time is the instant this modification was applied, so it is at or
        // after the creation time the create answered.
        let last_updated = element(&body, "lastUpdatedTime").unwrap_or_default();
        let creation_time = element(&created, "creationTime").unwrap_or_default();
        assert!(
            as_timestamp(&last_updated)
                .zip(as_timestamp(&creation_time))
                .is_some_and(|(updated, created)| updated >= created),
            "case {case:?}: expected an ISO 8601 lastUpdatedTime at or after the creationTime \
             {creation_time:?}, got {last_updated:?}"
        );

        // ROUND TRIP: the answer is the STORE's record, not the request echoed back.
        let described = describe(&router, &case, &endpoint_id).await;
        for (member, value) in &expected {
            // The status is the one member a later read may legitimately have moved on, because
            // the clock owes the endpoint its way back to `active`.
            if *member == "code" {
                continue;
            }
            assert_eq!(
                element(&described, member).as_deref(),
                Some(value.as_str()),
                "case {case:?}: expected a later read to report {member}={value:?}, got {:?}",
                element(&described, member)
            );
        }
    }
}

/// RULE, at the other end of the range of requests: a modify that carries NO member beyond the
/// endpoint id applies nothing, and an endpoint whose description no caller ever set reads back
/// as empty text — the answer is a report of the stored record, not the request.
#[tokio::test]
async fn a_modify_that_carries_nothing_applies_nothing() {
    let case = "no member beyond the endpoint id";
    let (router, _engine, fixture) = emulator();
    // An endpoint with no description at all: the create carries one, so this one is created
    // through its own call.
    let params = [
        vec![
            p("VerifiedAccessGroupId", fixture.group_id.clone()),
            p("EndpointType", VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR),
            p("AttachmentType", "vpc"),
            p("CidrOptions.Protocol", "tcp"),
            p("CidrOptions.Cidr", "10.0.1.0/24"),
            p("CidrOptions.PortRange.1.FromPort", "5000"),
            p("CidrOptions.PortRange.1.ToPort", "5000"),
        ],
        indexed("CidrOptions.SubnetId", &[fixture.subnet_ids[1].as_str()]),
        indexed("SecurityGroupId", &[fixture.security_group_id.as_str()]),
    ]
    .concat();
    let (status, created) = call(&router, REGION, "CreateVerifiedAccessEndpoint", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the create under test must succeed, got {status} with body {created}"
    );
    let endpoint_id = element(&created, "verifiedAccessEndpointId").unwrap_or_default();

    let (status, body) = modify(&router, &endpoint_id, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "description").as_deref(),
        Some(""),
        "case {case:?}: expected a description no caller set to read as empty text, got {:?}",
        element(&body, "description")
    );
    for member in ["cidr", "fromPort", "protocol", "endpointDomain", "creationTime"] {
        assert_eq!(
            element(&body, member),
            element(&created, member),
            "case {case:?}: a modify carrying no member leaves {member} as it was, got {:?} \
             where the create answered {:?}",
            element(&body, member),
            element(&created, member)
        );
    }
}

/// RULE, through the resource an endpoint BELONGS to: an endpoint belongs to the instance its
/// group belongs to, so a modify that moves it to another group reports THAT group's instance,
/// and a later describe narrows by the group and the instance the endpoint has moved to.
#[tokio::test]
async fn a_moved_endpoint_reports_the_instance_of_its_new_group() {
    let case = "an endpoint moved to the other group";
    let (router, _engine, fixture) = emulator();
    let (endpoint_id, _) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;

    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[p("VerifiedAccessGroupId", fixture.other_group_id.clone())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "verifiedAccessGroupId").as_deref(),
        Some(fixture.other_group_id.as_str()),
        "case {case:?}: expected the group the request named, got {:?}",
        element(&body, "verifiedAccessGroupId")
    );
    assert_eq!(
        element(&body, "verifiedAccessInstanceId").as_deref(),
        Some(OTHER_INSTANCE_ID),
        "case {case:?}: expected the instance the new group belongs to, got {:?}",
        element(&body, "verifiedAccessInstanceId")
    );

    // A describe narrowed by the group the endpoint has LEFT no longer carries it, and one
    // narrowed by the group it moved to does.
    for (group_id, carries) in [
        (fixture.group_id.clone(), false),
        (fixture.other_group_id.clone(), true),
    ] {
        let (status, described) = call(
            &router,
            REGION,
            "DescribeVerifiedAccessEndpoints",
            &[p("VerifiedAccessGroupId", group_id.clone())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read-back describe must succeed, got {status} / {described}"
        );
        assert_eq!(
            described.contains(&endpoint_id),
            carries,
            "case {case:?}: expected the describe of group {group_id} to carry the endpoint: \
             {carries}, got {described}"
        );
    }
}

/// RULE: reconfiguring an endpoint is work the service reports as UNDER WAY — the caller that
/// reads straight back sees the transient `updating` status — and the endpoint reaches `active`
/// once the clock says so, whether or not anybody calls again.
#[tokio::test]
async fn a_modified_endpoint_reaches_active_when_the_clock_says_so() {
    let case = "an endpoint reconfigured";
    let (router, _engine, fixture) = emulator();
    let (endpoint_id, _) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;

    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[p("Description", "the reconfigured endpoint")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "code").as_deref(),
        Some(VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING),
        "case {case:?}: expected the transient status straight after the call, got {body}"
    );

    let settled = poll_until_status(
        &router,
        case,
        &endpoint_id,
        VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE,
    )
    .await;
    assert_eq!(
        element(&settled, "description").as_deref(),
        Some("the reconfigured endpoint"),
        "case {case:?}: the endpoint keeps what the modify applied once it settles, got {settled}"
    );
}

/// RULE: every EC2 resource the request references must be one the account holds, each kind of
/// endpoint takes only its OWN options block, and a port range runs from its lower bound to its
/// upper one — each refusal is HTTP 400 with the code that states what was wrong, and NOTHING is
/// applied.
#[tokio::test]
async fn a_refused_modify_applies_nothing() {
    let (router, _engine, fixture) = emulator();
    let case = "the endpoint under test";
    // A `cidr` endpoint, so every other kind's options block is a surplus one for it.
    let (endpoint_id, created) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;
    let (deleted_endpoint_id, _) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;
    let (status, body) = call(
        &router,
        REGION,
        "DeleteVerifiedAccessEndpoint",
        &[p("VerifiedAccessEndpointId", deleted_endpoint_id.clone())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete that sets a deleting endpoint up must succeed, got {status} \
         / {body}"
    );

    // (case, the endpoint the request names, the parameters beside it, the error code).
    let rows: Vec<(&str, String, Params, &str)> = vec![
        (
            "an endpoint id of the right form that names nothing",
            "vae-0123456789abcdef0".to_string(),
            vec![p("Description", "applied to nothing")],
            "InvalidVerifiedAccessEndpointId.NotFound",
        ),
        (
            "an endpoint id of no form at all",
            "not-an-endpoint".to_string(),
            vec![p("Description", "applied to nothing")],
            "InvalidVerifiedAccessEndpointId.NotFound",
        ),
        (
            "an endpoint already on its way out",
            deleted_endpoint_id.clone(),
            vec![p("Description", "applied to nothing")],
            "InvalidVerifiedAccessEndpointId.NotFound",
        ),
        (
            "a group id that names no group",
            endpoint_id.clone(),
            vec![p("VerifiedAccessGroupId", "vagr-0123456789abcdef0")],
            "InvalidVerifiedAccessGroupId.NotFound",
        ),
        (
            "a subnet id that names no subnet",
            endpoint_id.clone(),
            vec![
                p("CidrOptions.PortRange.1.FromPort", "6000"),
                p("CidrOptions.PortRange.1.ToPort", "6000"),
                p("RdsOptions.SubnetId.1", "subnet-0123456789abcdef0"),
            ],
            // The RDS block is not this endpoint's kind, so the block is what is refused first.
            "InvalidParameterCombination",
        ),
        (
            "the load-balancer block on a cidr endpoint",
            endpoint_id.clone(),
            vec![p("LoadBalancerOptions.Port", "8080")],
            "InvalidParameterCombination",
        ),
        (
            "the network-interface block on a cidr endpoint",
            endpoint_id.clone(),
            vec![p("NetworkInterfaceOptions.Protocol", "https")],
            "InvalidParameterCombination",
        ),
        (
            "the rds block on a cidr endpoint",
            endpoint_id.clone(),
            vec![p("RdsOptions.RdsEndpoint", "ledger.example.test")],
            "InvalidParameterCombination",
        ),
        (
            "a port range whose fromPort is above its toPort",
            endpoint_id.clone(),
            vec![
                p("CidrOptions.PortRange.1.FromPort", "6001"),
                p("CidrOptions.PortRange.1.ToPort", "6000"),
            ],
            "InvalidParameterValue",
        ),
        (
            "one port range too many",
            endpoint_id.clone(),
            port_range_params(MAX_VERIFIED_ACCESS_ENDPOINT_PORT_RANGES + 1),
            "InvalidParameterValue",
        ),
        (
            "a client token past the bound",
            endpoint_id.clone(),
            vec![p("ClientToken", "t".repeat(MAX_CLIENT_TOKEN_CHARS + 1))],
            "InvalidParameterValue",
        ),
    ];

    for (case, named, params, code) in rows {
        let (status, body) = modify(&router, &named, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected the error code {code}, got {body}"
        );

        // NOTHING was applied: the endpoint under test reads back exactly as its create left it.
        let described = describe(&router, case, &endpoint_id).await;
        for member in [
            "description",
            "cidr",
            "fromPort",
            "toPort",
            "protocol",
            "lastUpdatedTime",
            "verifiedAccessGroupId",
        ] {
            assert_eq!(
                element(&described, member),
                element(&created, member),
                "case {case:?}: a refused modify applies nothing, so {member} is as the create \
                 left it, got {:?} where the create answered {:?}",
                element(&described, member),
                element(&created, member)
            );
        }
    }

    // The bound is a bound, not a refusal of the list: one range fewer is accepted.
    let (status, body) = modify(
        &router,
        &endpoint_id,
        &port_range_params(MAX_VERIFIED_ACCESS_ENDPOINT_PORT_RANGES),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the largest accepted port range list\": expected HTTP 200, got {status} with \
         body {body}"
    );

    // A subnet the account does not hold, named in the block belonging to the endpoint's OWN
    // kind, so the reference is what is refused rather than the block: a `load-balancer`
    // endpoint, whose own block takes `SubnetIds`.
    let case = "a subnet id that names no subnet, in the endpoint's own block";
    let (load_balancer_id, created) = create_endpoint(
        &router,
        case,
        VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER,
        &fixture,
    )
    .await;
    let (status, body) = modify(
        &router,
        &load_balancer_id,
        &indexed("LoadBalancerOptions.SubnetId", &["subnet-0123456789abcdef0"]),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidSubnetID.NotFound",
        "case {case:?}: expected the subnet's own refusal, got {body}"
    );
    let described = describe(&router, case, &load_balancer_id).await;
    for member in ["subnetIdSet", "lastUpdatedTime", "port", "protocol"] {
        assert_eq!(
            element(&described, member),
            element(&created, member),
            "case {case:?}: a refused modify applies nothing, so {member} is as the create left \
             it, got {:?} where the create answered {:?}",
            element(&described, member),
            element(&created, member)
        );
    }
}

/// `count` port ranges for a `cidr` endpoint's options block, as its form parameters: one
/// single-port range per entry, each inside the modelled `range 1..65535`.
fn port_range_params(count: usize) -> Params {
    (1..=count)
        .flat_map(|index| {
            let port = (1000 + index).to_string();
            [
                p(&format!("CidrOptions.PortRange.{index}.FromPort"), port.clone()),
                p(&format!("CidrOptions.PortRange.{index}.ToPort"), port),
            ]
        })
        .collect()
}

/// RULE: one `ClientToken` names one modification — a repeat applies nothing further, and the
/// same token carrying a DIFFERENT request is refused rather than applied twice — and a `DryRun`
/// reports the outcome the request would have had while writing nothing.
#[tokio::test]
async fn one_client_token_names_one_modification() {
    let case = "a repeated modification";
    let (router, _engine, fixture) = emulator();
    let (endpoint_id, created) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;

    // A dry run of the modification that follows: it reports what the request WOULD have done
    // and writes nothing, so the endpoint is still the one the create left behind.
    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[
            p("Description", "the reconfigured endpoint"),
            p("DryRun", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 412,
        "case \"a dry run\": expected the dry-run status, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case \"a dry run\": expected the dry-run refusal, got {body}"
    );
    let described = describe(&router, "a dry run", &endpoint_id).await;
    assert_eq!(
        element(&described, "description"),
        element(&created, "description"),
        "case \"a dry run\": a dry run writes nothing, got {:?}",
        element(&described, "description")
    );

    let params = vec![
        p("Description", "the reconfigured endpoint"),
        p("ClientToken", "one-modification"),
    ];
    let (status, body) = modify(&router, &endpoint_id, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first modification must succeed, got {status} with body {body}"
    );

    // Once the move the clock owes has been applied, the endpoint's status and last updated time
    // stand still — so a repeat that applied anything further would be visible as either moving.
    let settled = poll_until_status(
        &router,
        case,
        &endpoint_id,
        VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE,
    )
    .await;
    let (status, replayed) = modify(&router, &endpoint_id, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a repeat of one request is answered, got {status} with body {replayed}"
    );
    for member in ["code", "lastUpdatedTime", "description"] {
        assert_eq!(
            element(&replayed, member),
            element(&settled, member),
            "case {case:?}: a repeat applies nothing further, so {member} is as the first call \
             left it, got {:?} where the first left {:?}",
            element(&replayed, member),
            element(&settled, member)
        );
    }

    // The SAME token carrying a different request is the mismatch EC2 refuses.
    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[
            p("Description", "a different description"),
            p("ClientToken", "one-modification"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"the same token, a different request\": expected HTTP 400, got {status} with body \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        "IdempotentParameterMismatch",
        "case \"the same token, a different request\": expected the mismatch refusal, got {body}"
    );
    let described = describe(&router, "the same token, a different request", &endpoint_id).await;
    assert_eq!(
        element(&described, "description").as_deref(),
        Some("the reconfigured endpoint"),
        "case \"the same token, a different request\": nothing is applied, got {:?}",
        element(&described, "description")
    );

    // A token no modification was made under is a fresh request, whatever another call spent.
    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[
            p("Description", "a second modification"),
            p("ClientToken", "another-modification"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a second token\": expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "description").as_deref(),
        Some("a second modification"),
        "case \"a second token\": expected the second modification applied, got {body}"
    );
    assert_eq!(
        element(&body, "code").as_deref(),
        Some(VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING),
        "case \"a second token\": a modification that is applied reports the transient status, \
         got {body}"
    );
}

/// RULE, at the boundary with the create: a modify does not run before the endpoint exists — an
/// endpoint still `pending` from its create is one a modify applies to, and the status it leaves
/// is the modification's own.
#[tokio::test]
async fn a_pending_endpoint_can_be_modified() {
    let case = "an endpoint still pending from its create";
    let (router, _engine, fixture) = emulator();
    let (endpoint_id, created) =
        create_endpoint(&router, case, VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR, &fixture).await;
    assert_eq!(
        element(&created, "code").as_deref(),
        Some(VERIFIED_ACCESS_ENDPOINT_STATUS_PENDING),
        "case {case:?}: the create answers the transient status, got {created}"
    );

    let (status, body) = modify(
        &router,
        &endpoint_id,
        &[p("Description", "reconfigured while pending")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "code").as_deref(),
        Some(VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING),
        "case {case:?}: expected the modification's own status, got {body}"
    );
    let settled = poll_until_status(
        &router,
        case,
        &endpoint_id,
        VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE,
    )
    .await;
    assert_eq!(
        element(&settled, "description").as_deref(),
        Some("reconfigured while pending"),
        "case {case:?}: the endpoint keeps what the modify applied, got {settled}"
    );
}
