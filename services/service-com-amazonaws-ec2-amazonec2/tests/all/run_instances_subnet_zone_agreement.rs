// SPDX-License-Identifier: CC0-1.0

//! A LAUNCH that names a subnet AND an Availability Zone must name that subnet's own zone.
//!
//! The rule: "the ID of the subnet to launch the instance into" (`RunInstancesRequest$SubnetId`)
//! and "the Availability Zone of the instance" (`Placement$AvailabilityZone`) name ONE place,
//! because a subnet is in exactly one Availability Zone (`Subnet$AvailabilityZone`). A launch
//! whose two members disagree has asked for a placement no subnet it named can serve, so it is
//! refused with HTTP 400 `InvalidParameterValue` — the value the request gave, the parameter it
//! gave it under and the zone the SUBNET is in — and nothing is launched; a launch whose members
//! agree, and one that names no zone at all, is served into the subnet's zone.
//!
//! The rows span what that generalises over rather than the one pair a recording carries: either
//! spelling of the zone (`AvailabilityZone` and `AvailabilityZoneId`), both directions of the
//! disagreement across the Region's published zones, a zone left empty (which names no zone), and
//! the agreeing pairs beside them.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: which image a launch resolves is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The zone names and zone ids the Region publishes, read through
/// `DescribeAvailabilityZones` rather than written down here.
async fn published_zones(router: &MultiServiceRouter, case: &str) -> (Vec<String>, Vec<String>) {
    let body = ok(router, case, "DescribeAvailabilityZones", &[]).await;
    let names = elements(&body, "zoneName");
    let ids = elements(&body, "zoneId");
    assert!(
        names.len() > 1 && names.len() == ids.len(),
        "case {case:?}: the Region must publish several zones, each with an id, got {names:?} \
         and {ids:?}"
    );
    (names, ids)
}

/// How many instances the account holds, so a refused launch can be shown to have created none.
async fn instance_count(router: &MultiServiceRouter, case: &str) -> usize {
    let body = ok(router, case, "DescribeInstances", &[]).await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, "instanceState").is_some()
        })
        .count()
}

/// The zone `DescribeInstances` reports in the placement of `instance_id`.
async fn placed_zone(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    let parsed = document(case, &body);
    let placement = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "placement")
        .unwrap_or_else(|| panic!("case {case:?}: the instance must report a placement: {body}"));
    child_text(placement, "availabilityZone")
        .unwrap_or_else(|| panic!("case {case:?}: the placement must name a zone: {body}"))
}

/// The VPC and the subnet one row launches into: a subnet of its own per row, so the rows cannot
/// collide over an address range.
async fn subnet_in_zone(
    router: &MultiServiceRouter,
    case: &str,
    prefix: u8,
    zone: &str,
) -> String {
    let body = ok(
        router,
        case,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{prefix}.0.0/16"))],
    )
    .await;
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}"));
    let body = ok(
        router,
        case,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{prefix}.1.0/24")),
            param("AvailabilityZone", zone),
        ],
    )
    .await;
    element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"))
}

/// The sentence EC2 refuses a launch whose zone disagrees with its subnet with.
fn refusal(requested: &str, parameter: &str, subnet_id: &str, held: &str) -> String {
    format!(
        "Value ({requested}) for parameter {parameter} is invalid. Subnet '{subnet_id}' is in \
         the availability zone {held}"
    )
}

/// A launch whose `Placement` names a zone the named subnet is not in is refused, and launches
/// nothing.
#[tokio::test]
async fn a_zone_that_disagrees_with_the_named_subnet_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the published catalog";
    let (zones, zone_ids) = published_zones(&router, case).await;
    let last = zones.len() - 1;

    // (case, the zone the subnet is created in, the member the launch names, the value it
    // carries, the parameter the refusal names, the zone the subnet is in as the refusal spells
    // it)
    let rows: Vec<(String, usize, &str, String, &str, String)> = vec![
        (
            "the Region's first subnet named with its last zone".to_string(),
            0,
            "Placement.AvailabilityZone",
            zones[last].clone(),
            "availabilityZone",
            zones[0].clone(),
        ),
        (
            "the Region's last subnet named with its first zone".to_string(),
            last,
            "Placement.AvailabilityZone",
            zones[0].clone(),
            "availabilityZone",
            zones[last].clone(),
        ),
        (
            "the zone named by ID, disagreeing with the subnet".to_string(),
            0,
            "Placement.AvailabilityZoneId",
            zone_ids[last].clone(),
            "availabilityZoneId",
            zone_ids[0].clone(),
        ),
    ];

    for (index, (row, zone_index, member, value, parameter, held)) in rows.into_iter().enumerate() {
        let case = row.as_str();
        // A fresh VPC per row, so the launch is refused for the zone and for nothing else.
        let prefix = 80u8 + u8::try_from(index).expect("few rows");
        let subnet_id = subnet_in_zone(&router, case, prefix, &zones[zone_index]).await;
        let before = instance_count(&router, case).await;
        let (status, body) = call(
            &router,
            REGION,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
                param(member, &value),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {case:?}: expected the parameter-value code, got {body}"
        );
        let expected = refusal(&value, parameter, &subnet_id, &held);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            instance_count(&router, case).await,
            before,
            "case {case:?}: a refused launch must leave the account's instances alone"
        );
    }
}

/// A launch whose zone AGREES with its subnet — under either spelling, or named not at all, or
/// left empty — is served, and the instance runs in the subnet's zone.
#[tokio::test]
async fn a_zone_that_agrees_with_the_named_subnet_is_served() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the published catalog";
    let (zones, zone_ids) = published_zones(&router, case).await;
    let last = zones.len() - 1;

    // (case, the zone the subnet is created in, the extra members the launch carries)
    let rows: Vec<(String, usize, Vec<Param>)> = vec![
        (
            "the subnet's own zone, by name".to_string(),
            0,
            vec![param("Placement.AvailabilityZone", &zones[0])],
        ),
        (
            "the subnet's own zone, by id".to_string(),
            last,
            vec![param("Placement.AvailabilityZoneId", &zone_ids[last])],
        ),
        (
            "no zone at all: the subnet decides".to_string(),
            last,
            Vec::new(),
        ),
        (
            "an empty zone, which names none".to_string(),
            0,
            vec![param("Placement.AvailabilityZone", "")],
        ),
    ];

    for (index, (row, zone_index, extra)) in rows.into_iter().enumerate() {
        let case = row.as_str();
        let prefix = 90u8 + u8::try_from(index).expect("few rows");
        let subnet_id = subnet_in_zone(&router, case, prefix, &zones[zone_index]).await;
        let mut params = vec![
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &subnet_id),
        ];
        params.extend(extra);
        let body = ok(&router, case, "RunInstances", &params).await;
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
        let placed = placed_zone(&router, case, &instance_id).await;
        assert_eq!(
            placed, zones[zone_index],
            "case {case:?}: expected the instance in the subnet's zone {:?}, got {placed:?}",
            zones[zone_index]
        );
    }
}
