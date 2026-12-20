// SPDX-License-Identifier: CC0-1.0

//! The ERROR IDENTITY — the `<Code>` and the `<Message>` — this service answers for a request
//! it refuses, over the wire EC2 speaks (`ec2Query`, through the shared [`super::ec2_query`]
//! harness).
//!
//! RULE: an ec2Query error carries the `<Code>` the documented error set gives that failure
//! and a `<Message>` whose text is the same for every caller, with only the request's and the
//! store's values substituted into it — never a code for a neighbouring failure and never a
//! sentence composed by this service. A client branches on the code and operator tooling
//! matches the text, so each of the rules below is asserted as the identity of a CLASS of
//! failure rather than as one recorded answer:
//!
//! * a launch template version a request carries with NO value in it is a parameter the
//!   request did not supply — `MissingParameter`, in the sentence that states that rule;
//! * a Capacity Reservation CREATE states the instance count it was given beside the range
//!   that count has to sit in, where the allocation operations state the range alone;
//! * an allocation the source reservation has not the unused capacity for states what is
//!   available and what was asked for;
//! * an internet-gateway attachment is refused by the NETWORK first — a VPC that already has
//!   one is a bad `VpcId`, whichever gateway the request named — and only a gateway spoken for
//!   by another network is the association conflict;
//! * a private IPv4 address of the subnet's own block that AWS reserves is reported as
//!   reserved, not as outside the block, and an address another interface holds that the
//!   request may not move is reported as assigned-and-not-movable rather than as in use;
//! * an AMI id an image copy cannot read is malformed, in the one quoted-id sentence this
//!   service answers that code with, and only a readable id the account can see no image for
//!   is reported absent;
//! * a `KmsKeyId` named without `Encrypted` is a parameter DEPENDENCY, wherever the pair
//!   appears.
//!
//! Each table row is one input, and the rows differ along what the rule generalises over: the
//! operation asked, the value's size and sign, the form of an id, which side of a pair holds,
//! and which address of a block is named. No row is the specification.

use ec2::state::availability_zones_in_region;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// An AMI the account can see, read out of the service's own catalog rather than written
/// here, so a copy below is refused for the member under test rather than for its source.
async fn a_visible_ami(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(router, case, "DescribeImages", &[]).await;
    elements(&body, "imageId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog reports at least one AMI: {body}"))
}

/// One row of a table that drives several OPERATIONS over one rule: the case, the operation,
/// and the fields the request carries beside the value under test.
type OperationRow = (&'static str, &'static str, Vec<(String, String)>);

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// The first Availability Zone of [`REGION`], read from the service rather than written here.
fn zone() -> String {
    availability_zones_in_region(REGION)[0].zone_name.clone()
}

/// One call, as its HTTP status and body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call that must succeed, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert one refusal: its status, EC2 error code and the exact sentence it carries.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    expected_code: &str,
    expected_message: &str,
) {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, expected_code,
        "case {case:?}: expected the code {expected_code:?} from {action}, got {code:?} in {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected_message,
        "case {case:?}: expected the message {expected_message:?} from {action}, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// A launch template version with no value in it
// ---------------------------------------------------------------------------

/// EC2's sentence for a launch template version a request carried empty: fixed text end to
/// end. Written here rather than read from the service, so the suite pins the WIRE text.
const EMPTY_VERSION_MESSAGE: &str = "The launch template version number cannot be empty.";

/// A launch template of two versions, created over EC2's own wire; answers its id.
async fn template_with_two_versions(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    image_id: &str,
) -> String {
    let body = ok(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", image_id),
        ],
    )
    .await;
    let launch_template_id =
        element(&body, "launchTemplateId").unwrap_or_else(|| panic!("case {case:?}: {body}"));
    ok(
        router,
        case,
        "CreateLaunchTemplateVersion",
        &[
            p("LaunchTemplateId", &launch_template_id),
            p("LaunchTemplateData.KeyName", "a-key"),
        ],
    )
    .await;
    launch_template_id
}

/// RULE: a launch template version member that arrives with no value in it is a version the
/// request did not supply, which EC2 answers `MissingParameter` with the sentence that states
/// that rule — whichever operation read the member, and whatever else the request named.
///
/// The rows are the operations that read a version word and the member each reads it from, so
/// the rule is shown to belong to the member and not to one operation. `RunInstances` is not a
/// row: "Default: the default version of the launch template"
/// (`LaunchTemplateSpecification$Version`) makes an absent version a documented default, so a
/// launch reads an empty one as the absent member rather than as a version to resolve.
#[tokio::test]
async fn a_launch_template_version_with_no_value_is_a_missing_parameter() {
    let router = emulator();
    let case = "an empty launch template version";
    let image_id = a_visible_ami(case, &router).await;
    let launch_template_id =
        template_with_two_versions(case, &router, "empty.version", &image_id).await;

    // (case, the operation, the fields beside the empty version)
    let rows: Vec<OperationRow> = vec![
        (
            "the read of a template's versions",
            "DescribeLaunchTemplateVersions",
            vec![
                p("LaunchTemplateId", &launch_template_id),
                p("LaunchTemplateVersion.1", ""),
            ],
        ),
        (
            "the read, with a version it holds named beside the empty one",
            "DescribeLaunchTemplateVersions",
            vec![
                p("LaunchTemplateId", &launch_template_id),
                p("LaunchTemplateVersion.1", "1"),
                p("LaunchTemplateVersion.2", ""),
            ],
        ),
        (
            "the write that inherits a source version's parameters",
            "CreateLaunchTemplateVersion",
            vec![
                p("LaunchTemplateId", &launch_template_id),
                p("SourceVersion", ""),
                p("LaunchTemplateData.KeyName", "another-key"),
            ],
        ),
        (
            "the delete of named versions",
            "DeleteLaunchTemplateVersions",
            vec![
                p("LaunchTemplateId", &launch_template_id),
                p("LaunchTemplateVersion.1", ""),
            ],
        ),
    ];

    for (row, action, params) in rows {
        refused(
            &router,
            row,
            action,
            &params,
            "MissingParameter",
            EMPTY_VERSION_MESSAGE,
        )
        .await;
    }

    // The template still holds both versions: every refusal above read and wrote nothing.
    let described = ok(
        &router,
        case,
        "DescribeLaunchTemplateVersions",
        &[p("LaunchTemplateId", &launch_template_id)],
    )
    .await;
    assert_eq!(
        elements(&described, "versionNumber"),
        vec!["2".to_string(), "1".to_string()],
        "case {case:?}: a refused request leaves the template's versions alone, got {described}"
    );
}

/// RULE: a version word that IS a value is read on its own terms — the two aliases and any
/// number resolve, and a word that is neither is a bad parameter VALUE rather than a missing
/// one, so the empty-member rule above cannot swallow a value the service can read.
///
/// The rows span the words the member admits (both aliases, the first version, the newest) and
/// one it does not.
#[tokio::test]
async fn a_version_word_that_carries_a_value_is_not_a_missing_parameter() {
    let router = emulator();
    let case = "version words";
    let image_id = a_visible_ami(case, &router).await;
    let launch_template_id =
        template_with_two_versions(case, &router, "read.version", &image_id).await;

    for (row, version, expected) in [
        ("the first version by number", "1", "1"),
        ("the newest version by number", "2", "2"),
        ("the word that floats on the latest version", "$Latest", "2"),
        ("the word that floats on the default version", "$Default", "1"),
    ] {
        let body = ok(
            &router,
            row,
            "DescribeLaunchTemplateVersions",
            &[
                p("LaunchTemplateId", &launch_template_id),
                p("LaunchTemplateVersion.1", version),
            ],
        )
        .await;
        assert_eq!(
            elements(&body, "versionNumber"),
            vec![expected.to_string()],
            "case {row:?}: expected version {expected}, got {body}"
        );
    }

    let (status, body) = op(
        &router,
        "DescribeLaunchTemplateVersions",
        &[
            p("LaunchTemplateId", &launch_template_id),
            p("LaunchTemplateVersion.1", "latest"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a word that is neither an alias nor a number is refused, got {status} \
         with {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValue",
        "case {case:?}: a word the member does not admit is a bad parameter value, got {body}"
    );
    assert_ne!(
        error_message(&body),
        EMPTY_VERSION_MESSAGE,
        "case {case:?}: a word that carries a value is not the empty-member refusal, got {body}"
    );
}

// ---------------------------------------------------------------------------
// The instance counts of a Capacity Reservation and its allocations
// ---------------------------------------------------------------------------

/// The instance type and platform every reservation below reserves.
const RESERVED_INSTANCE_TYPE: &str = "c5.xlarge";
const RESERVED_INSTANCE_PLATFORM: &str = "Linux/UNIX";

/// The form fields that reserve `instance_count` instances.
fn reservation_params(instance_count: i64) -> Vec<(String, String)> {
    vec![
        p("InstanceType", RESERVED_INSTANCE_TYPE),
        p("InstancePlatform", RESERVED_INSTANCE_PLATFORM),
        p("AvailabilityZone", zone()),
        p("InstanceCount", instance_count.to_string()),
    ]
}

/// EC2's sentence for the count the CREATE of a Capacity Reservation was given: the value, the
/// member that carried it and the bounds that member admits.
fn create_count_message(value: i64, range: &std::ops::RangeInclusive<i32>) -> String {
    format!(
        "{value} is an invalid value for InstanceCount. InstanceCount must be between {} and {}.",
        range.start(),
        range.end()
    )
}

/// RULE: the CREATE of a Capacity Reservation refuses a count outside the range the action
/// publishes by stating the count it was given beside that range, so a caller reads back the
/// value at fault; the range itself comes from what the operation publishes.
///
/// The rows span the value: below the floor, negative, one past the ceiling and far past it.
/// The two bounds themselves are served, so the sentence is about the values OUTSIDE the range
/// and not about the member.
#[tokio::test]
async fn a_capacity_reservation_create_states_the_instance_count_it_was_given() {
    let router = emulator();
    let published = ec2::state::CAPACITY_RESERVATION_INSTANCE_COUNT_RANGE;
    let lowest = i64::from(*published.start());
    let highest = i64::from(*published.end());

    for value in [lowest - 1, -1, highest + 1, 1_000_000] {
        let case = format!("CreateCapacityReservation with InstanceCount={value}");
        refused(
            &router,
            &case,
            "CreateCapacityReservation",
            &reservation_params(value),
            "InvalidParameterValue",
            &create_count_message(value, &published),
        )
        .await;
    }
    for value in [lowest, highest] {
        let case = format!("CreateCapacityReservation with InstanceCount={value}");
        ok(
            &router,
            &case,
            "CreateCapacityReservation",
            &reservation_params(value),
        )
        .await;
    }
}

/// EC2's sentence for an allocation the source reservation has not the unused capacity for:
/// what it has available and what the request asked to allocate.
fn allocation_shortfall_message(available: i64, requested: i64) -> String {
    format!(
        "The capacity reservation doesn't have enough available instance capacity to fulfill \
         this allocation request. Available instances: {available}, Requested allocation: \
         {requested}."
    )
}

/// RULE: an allocation of capacity out of a Capacity Reservation that asks for more instances
/// than the reservation has unused is refused with the sentence that states the shortfall — the
/// available count read off the stored reservation and the capacity the request asked to
/// allocate — rather than with a sentence about the parameter's own range, which is what a
/// count outside that range earns.
///
/// The rows span how far past the available capacity the request reaches and how much of the
/// source is already spoken for, and cover both the call that CREATES an allocation and the one
/// that resizes it. Every row reads the source back afterwards: a refused allocation moves no
/// capacity.
#[tokio::test]
async fn an_allocation_beyond_the_sources_unused_capacity_states_the_shortfall() {
    // (case, the source reservation's size, the capacity to allocate first, the ask)
    let rows: &[(&str, i64, i64, i64)] = &[
        ("one instance past an untouched source", 2, 0, 3),
        ("far past an untouched source", 1, 0, 5),
        ("one past what is left after an allocation", 4, 3, 2),
        ("the whole source twice over", 3, 3, 3),
    ];
    for (case, size, allocated, asked) in rows.iter().copied() {
        let router = emulator();
        let source = ok(
            &router,
            case,
            "CreateCapacityReservation",
            &reservation_params(size),
        )
        .await;
        let source_id = element(&source, "capacityReservationId")
            .unwrap_or_else(|| panic!("case {case:?}: {source}"));
        if allocated > 0 {
            ok(
                &router,
                case,
                "CreateInterruptibleCapacityReservationAllocation",
                &[
                    p("CapacityReservationId", &source_id),
                    p("InstanceCount", allocated.to_string()),
                ],
            )
            .await;
        }
        let available = size - allocated;

        // The CREATE of an allocation, or — once one exists — the resize that asks for more
        // capacity on top of it.
        let (action, params, requested) = if allocated > 0 {
            (
                "UpdateInterruptibleCapacityReservationAllocation",
                vec![
                    p("CapacityReservationId", &source_id),
                    p("TargetInstanceCount", (allocated + asked).to_string()),
                ],
                asked,
            )
        } else {
            (
                "CreateInterruptibleCapacityReservationAllocation",
                vec![
                    p("CapacityReservationId", &source_id),
                    p("InstanceCount", asked.to_string()),
                ],
                asked,
            )
        };
        refused(
            &router,
            case,
            action,
            &params,
            "InvalidParameterValue",
            &allocation_shortfall_message(available, requested),
        )
        .await;

        let described = ok(
            &router,
            case,
            "DescribeCapacityReservations",
            &[p("CapacityReservationId.1", &source_id)],
        )
        .await;
        assert_eq!(
            element(&described, "availableInstanceCount").as_deref(),
            Some(available.to_string().as_str()),
            "case {case:?}: a refused allocation leaves the source's available capacity at \
             {available}, got {described}"
        );
    }
}

// ---------------------------------------------------------------------------
// Which side of an internet-gateway attachment is refused
// ---------------------------------------------------------------------------

/// EC2's sentence for a VPC that already has an internet gateway: the VPC the REQUEST named.
fn network_has_a_gateway_message(vpc_id: &str) -> String {
    format!("Network {vpc_id} already has an internet gateway attached")
}

/// RULE: an attachment is refused by the NETWORK before the gateway — a VPC that already has
/// an internet gateway attached is a bad `VpcId` (`InvalidParameterValue`, naming that VPC),
/// whichever gateway the request named, including the one already attached to it; only a
/// gateway spoken for by ANOTHER network is the association conflict
/// `Resource.AlreadyAssociated`.
///
/// The rows span which gateway the second request names (the one that holds, a free one) and
/// the VPC's block size, and the last row drives the gateway's own side so the two refusals
/// are told apart on the same pair. Every row reads the attachments back: a refused attach
/// changes nothing.
#[tokio::test]
async fn an_attachment_is_refused_by_the_network_before_the_gateway() {
    // (case, the VPC's block, whether the second attach names the gateway that holds)
    let rows: &[(&str, &str, bool)] = &[
        ("a repeat of the attachment that holds", "10.90.0.0/16", true),
        ("a second gateway for the same network", "10.91.0.0/20", false),
        (
            "a repeat on a block outside the private 10 space",
            "192.168.90.0/24",
            true,
        ),
    ];
    for (case, cidr_block, repeat) in rows.iter().copied() {
        let router = emulator();
        let vpc = ok(&router, case, "CreateVpc", &[p("CidrBlock", cidr_block)]).await;
        let vpc_id = element(&vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: {vpc}"));
        let free_vpc = ok(&router, case, "CreateVpc", &[p("CidrBlock", "172.20.0.0/16")]).await;
        let free_vpc_id =
            element(&free_vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: {free_vpc}"));
        let held = ok(&router, case, "CreateInternetGateway", &[]).await;
        let held = element(&held, "internetGatewayId")
            .unwrap_or_else(|| panic!("case {case:?}: {held}"));
        let spare = ok(&router, case, "CreateInternetGateway", &[]).await;
        let spare = element(&spare, "internetGatewayId")
            .unwrap_or_else(|| panic!("case {case:?}: {spare}"));
        ok(
            &router,
            case,
            "AttachInternetGateway",
            &[p("InternetGatewayId", &held), p("VpcId", &vpc_id)],
        )
        .await;

        // The network's side: what the caller got wrong is the VpcId it passed, whichever
        // gateway it named.
        let named = if repeat { &held } else { &spare };
        refused(
            &router,
            case,
            "AttachInternetGateway",
            &[p("InternetGatewayId", named), p("VpcId", &vpc_id)],
            "InvalidParameterValue",
            &network_has_a_gateway_message(&vpc_id),
        )
        .await;

        // The gateway's side, on the same gateway: it is spoken for by the network that holds
        // it, and the refusal names that pair.
        let (status, body) = op(
            &router,
            "AttachInternetGateway",
            &[p("InternetGatewayId", &held), p("VpcId", &free_vpc_id)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a gateway another network holds cannot attach, got {status} with \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "Resource.AlreadyAssociated",
            "case {case:?}: expected the association conflict for the gateway's side, got {body}"
        );
        for value in [held.as_str(), vpc_id.as_str()] {
            assert!(
                error_message(&body).contains(value),
                "case {case:?}: the gateway's side names the pair that holds, expected {value:?} \
                 in {:?}",
                error_message(&body)
            );
        }

        let reported = ok(
            &router,
            case,
            "DescribeInternetGateways",
            &[p("InternetGatewayId.1", &held)],
        )
        .await;
        assert_eq!(
            elements(&reported, "vpcId"),
            vec![vpc_id.clone()],
            "case {case:?}: only the attachment that holds is reported, got {reported}"
        );
    }
}

// ---------------------------------------------------------------------------
// The private IPv4 addresses an assignment names
// ---------------------------------------------------------------------------

/// EC2's sentence for an address of the subnet's own block that AWS reserves.
fn reserved_address_message(address: &str) -> String {
    format!("Address {address} is in subnet's reserved range.")
}

/// EC2's sentence for an address another interface holds that this request may not move.
fn move_not_allowed_message(address: &str) -> String {
    format!("[{address}] assigned, but move is not allowed.")
}

/// EC2's fixed sentence for an address that is not of the subnet's block at all.
const OUTSIDE_THE_BLOCK_MESSAGE: &str = "Address does not fall within the subnet's address range";

/// A VPC, a subnet of `cidr_block` in it and an interface holding `primary`; answers the
/// interface's id.
async fn interface_in(
    case: &str,
    router: &MultiServiceRouter,
    vpc_block: &str,
    cidr_block: &str,
    primary: &str,
) -> String {
    let vpc = ok(router, case, "CreateVpc", &[p("CidrBlock", vpc_block)]).await;
    let vpc_id = element(&vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: {vpc}"));
    let subnet = ok(
        router,
        case,
        "CreateSubnet",
        &[p("VpcId", &vpc_id), p("CidrBlock", cidr_block)],
    )
    .await;
    let subnet_id =
        element(&subnet, "subnetId").unwrap_or_else(|| panic!("case {case:?}: {subnet}"));
    let interface = ok(
        router,
        case,
        "CreateNetworkInterface",
        &[p("SubnetId", &subnet_id), p("PrivateIpAddress", primary)],
    )
    .await;
    element(&interface, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: {interface}"))
}

/// RULE: an address AWS reserves inside the subnet's own CIDR block is reported as reserved,
/// naming the address the request asked for, while an address that is not of the block at all
/// is reported as outside the subnet's range — two diagnoses a caller repairs differently, and
/// neither is used for the other.
///
/// The rows span the five addresses AWS reserves ("AWS reserves five IP addresses in each
/// subnet CIDR block" — the first four and the last) across blocks of different sizes, so the
/// reserved window is read off the block rather than from one recorded address. The addresses
/// between them are assignable, which the last step shows.
#[tokio::test]
async fn a_reserved_address_of_the_subnet_is_not_reported_as_outside_its_range() {
    // (case, the VPC's block, the subnet's block, the addresses AWS reserves in it, an
    //  assignable one)
    let rows: &[(&str, &str, &str, [&str; 5], &str)] = &[
        (
            "a /24",
            "10.240.0.0/16",
            "10.240.1.0/24",
            [
                "10.240.1.0",
                "10.240.1.1",
                "10.240.1.2",
                "10.240.1.3",
                "10.240.1.255",
            ],
            "10.240.1.50",
        ),
        (
            "a /28",
            "10.240.0.0/16",
            "10.240.2.0/28",
            [
                "10.240.2.0",
                "10.240.2.1",
                "10.240.2.2",
                "10.240.2.3",
                "10.240.2.15",
            ],
            "10.240.2.9",
        ),
        (
            "a /26 outside the private 10 space",
            "192.168.240.0/24",
            "192.168.240.0/26",
            [
                "192.168.240.0",
                "192.168.240.1",
                "192.168.240.2",
                "192.168.240.3",
                "192.168.240.63",
            ],
            "192.168.240.40",
        ),
    ];
    for (case, vpc_block, cidr_block, reserved, assignable) in rows.iter().copied() {
        let router = emulator();
        // The interface's own primary address is an assignable one of the block, so every
        // refusal below is about the address the request names.
        let interface = interface_in(case, &router, vpc_block, cidr_block, assignable).await;

        for address in reserved {
            refused(
                &router,
                case,
                "AssignPrivateIpAddresses",
                &[
                    p("NetworkInterfaceId", &interface),
                    p("PrivateIpAddress.1", address),
                ],
                "InvalidParameterValue",
                &reserved_address_message(address),
            )
            .await;
        }

        // An address of ANOTHER block is the other diagnosis.
        refused(
            &router,
            case,
            "AssignPrivateIpAddresses",
            &[
                p("NetworkInterfaceId", &interface),
                p("PrivateIpAddress.1", "172.31.99.99"),
            ],
            "InvalidParameterValue",
            OUTSIDE_THE_BLOCK_MESSAGE,
        )
        .await;
    }
}

/// RULE: an address another interface of the VPC holds is refused as ASSIGNED with the move
/// not allowed — `InvalidParameterValue`, naming the address in brackets — whether the request
/// left out the opt-in the model declares for a move (`AllowReassignment`) or asked to move an
/// address no move can take (another interface's primary one); with the opt-in, a SECONDARY
/// address of another interface moves.
///
/// The rows are the two facts the rule turns on — whether the donor holds the address as its
/// primary or as a secondary one, and whether the move was asked for — and each row reads both
/// interfaces back, so a refusal moves nothing and a move moves exactly one address.
#[tokio::test]
async fn an_address_another_interface_holds_is_assigned_and_not_movable() {
    // (case, the donor holds it as its primary, reassignment allowed, the move happens)
    let rows: &[(&str, bool, bool, bool)] = &[
        ("a secondary address, no opt-in", false, false, false),
        ("a primary address, no opt-in", true, false, false),
        ("a primary address, opt-in given", true, true, false),
        ("a secondary address, opt-in given", false, true, true),
    ];
    for (index, (case, from_primary, allow, moves)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let block = format!("10.241.{index}.0/24");
        let donor_primary = format!("10.241.{index}.100");
        let donor_secondary = format!("10.241.{index}.101");
        let recipient_primary = format!("10.241.{index}.200");
        let donor = interface_in(case, &router, "10.241.0.0/16", &block, &donor_primary).await;
        ok(
            &router,
            case,
            "AssignPrivateIpAddresses",
            &[
                p("NetworkInterfaceId", &donor),
                p("PrivateIpAddress.1", &donor_secondary),
            ],
        )
        .await;
        // A second interface of the SAME subnet: the subnet is read back off the donor.
        let described = ok(
            &router,
            case,
            "DescribeNetworkInterfaces",
            &[p("NetworkInterfaceId.1", &donor)],
        )
        .await;
        let subnet_id =
            element(&described, "subnetId").unwrap_or_else(|| panic!("case {case:?}: {described}"));
        let recipient = ok(
            &router,
            case,
            "CreateNetworkInterface",
            &[
                p("SubnetId", &subnet_id),
                p("PrivateIpAddress", &recipient_primary),
            ],
        )
        .await;
        let recipient = element(&recipient, "networkInterfaceId")
            .unwrap_or_else(|| panic!("case {case:?}: {recipient}"));

        let wanted = if from_primary {
            donor_primary.clone()
        } else {
            donor_secondary.clone()
        };
        let mut params = vec![
            p("NetworkInterfaceId", &recipient),
            p("PrivateIpAddress.1", &wanted),
        ];
        if allow {
            params.push(p("AllowReassignment", "true"));
        }

        if moves {
            let body = ok(&router, case, "AssignPrivateIpAddresses", &params).await;
            assert!(
                !body.is_empty(),
                "case {case:?}: a move the opt-in admits is served"
            );
        } else {
            refused(
                &router,
                case,
                "AssignPrivateIpAddresses",
                &params,
                "InvalidParameterValue",
                &move_not_allowed_message(&wanted),
            )
            .await;
        }

        let donor_holds = ok(
            &router,
            case,
            "DescribeNetworkInterfaces",
            &[p("NetworkInterfaceId.1", &donor)],
        )
        .await;
        let still_held = elements(&donor_holds, "privateIpAddress").contains(&wanted);
        assert_eq!(
            still_held, !moves,
            "case {case:?}: the donor holds {wanted:?}: {still_held}, expected {}, in \
             {donor_holds}",
            !moves
        );
    }
}

// ---------------------------------------------------------------------------
// The AMI id an image copy names
// ---------------------------------------------------------------------------

/// EC2's sentence for a value it cannot read as a resource id: the fixed `Invalid id: ` and the
/// value the REQUEST sent, in double quotes.
fn invalid_id_message(value: &str) -> String {
    format!("Invalid id: \"{value}\"")
}

/// The fields that copy `source_image_id` into this Region under `name`.
fn copy_params(name: &str, source_image_id: &str) -> Vec<(String, String)> {
    vec![
        p("Name", name),
        p("SourceRegion", REGION),
        p("SourceImageId", source_image_id),
    ]
}

/// RULE: a value an image copy cannot read as an AMI id this service ever issued is refused
/// `InvalidAMIID.Malformed` BEFORE any image is looked up, in the one quoted-id sentence this
/// service answers that code with and echoing the value the request sent; a readable id the
/// account can see no image for in the Region the request named is the class of a request the
/// service cannot serve instead. A client branches on the two codes to tell a typo from an AMI
/// that is not there.
///
/// The rows span the forms a value can take outside the id this service issues: the wrong
/// number of hexadecimal digits, the documentation-shaped long id no mint ever allots, another
/// resource kind's id, a bare prefix and a word that is no id at all. The readable id and the
/// copy of an AMI that EXISTS are each driven too, so the refusal is about the value and not
/// about the operation.
#[tokio::test]
async fn an_image_copy_tells_an_unreadable_ami_id_from_an_absent_one() {
    let router = emulator();
    let visible = a_visible_ami("a copy of an AMI that exists", &router).await;

    // (case, the value the request sends as its SourceImageId)
    let unreadable: &[(&str, &str)] = &[
        ("one digit short of the issued long form", "ami-0123456789abcdef"),
        ("the documentation-shaped long id", "ami-0123456789abcdef0"),
        ("a long id outside the hexadecimal alphabet", "ami-0123456789abcdefg"),
        ("another resource kind's id", "snap-0123456789abcdef0"),
        ("the prefix alone", "ami-"),
        ("a word that is no id at all", "not-an-ami"),
    ];
    for (index, (case, source_image_id)) in unreadable.iter().copied().enumerate() {
        refused(
            &router,
            case,
            "CopyImage",
            &copy_params(&format!("copy.unreadable.{index}"), source_image_id),
            "InvalidAMIID.Malformed",
            &invalid_id_message(source_image_id),
        )
        .await;
    }

    // A SHORT-form id is one this service can read, so an account that holds no image under it
    // is told the copy's SOURCE is not in the Region it named rather than that the id is
    // malformed.
    let (status, body) = op(
        &router,
        "CopyImage",
        &copy_params("copy.readable", "ami-12345678"),
    )
    .await;
    assert_eq!(
        status, 400,
        "a readable id naming no image is refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequest",
        "a readable id the account can see no image for is a request that cannot be served, got \
         {body}"
    );
    assert_eq!(
        error_message(&body),
        format!("Source AMI ami-12345678 not found in region {REGION}"),
        "the refusal names the source AMI and the Region it was looked for in, got {body}"
    );

    // And an AMI that exists is copied: the refusals above are about the value.
    let copied = ok(
        &router,
        "a copy of an AMI that exists",
        "CopyImage",
        &copy_params("copy.of.a.visible.ami", &visible),
    )
    .await;
    let image_id =
        element(&copied, "imageId").unwrap_or_else(|| panic!("the copy reports its AMI: {copied}"));
    let described = ok(
        &router,
        "reading the copy back",
        "DescribeImages",
        &[p("ImageId.1", &image_id)],
    )
    .await;
    assert_eq!(
        element(&described, "imageId").as_deref(),
        Some(image_id.as_str()),
        "the copy is readable through the describe, got {described}"
    );
}

// ---------------------------------------------------------------------------
// The name an AMI is given
// ---------------------------------------------------------------------------

/// RULE: "Constraints: 3-128 alphanumeric characters, parentheses (`()`), square brackets
/// (`[]`), spaces (` `), periods (`.`), slashes (`/`), dashes (`-`), single quotes (`'`),
/// at-signs (`@`), or underscores(`_`)" (`RegisterImageRequest$Name`) is ONE rule about an AMI
/// name, so a name outside it earns ONE code and ONE sentence — `InvalidAMIName.Malformed`
/// with the sentence that states the rule — whether what is wrong with it is its LENGTH (the
/// half the model declares as the member's `@length`) or its CHARACTERS (the half no
/// constraint can express).
///
/// The rows span both halves and both edges of the length: one character short of the
/// minimum, far past the maximum, and a character the set does not admit, across the
/// operations whose `Name` is an AMI name. A name INSIDE the rule is served, so the refusal is
/// about the name.
#[tokio::test]
async fn a_name_outside_the_ami_name_rule_earns_one_code_and_one_sentence() {
    let router = emulator();
    let visible = a_visible_ami("a name outside the rule", &router).await;
    let expected = "AMI names must be between 3 and 128 characters long, and may contain \
                    letters, digits, '(', ')', '.', '-', '/' and '_'";

    // (case, the name the request sends)
    let names: &[(&str, String)] = &[
        ("one character short of the minimum", "ab".to_string()),
        ("a single character", "a".to_string()),
        ("one character past the maximum", "n".repeat(129)),
        ("far past the maximum", "n".repeat(1_000)),
        ("a character the set does not admit", "copy!".to_string()),
    ];
    for (case, name) in names {
        refused(
            &router,
            case,
            "CopyImage",
            &[
                p("Name", name.as_str()),
                p("SourceRegion", REGION),
                p("SourceImageId", &visible),
            ],
            "InvalidAMIName.Malformed",
            expected,
        )
        .await;
        // The same rule on the operation that REGISTERS an AMI, whose `Name` is the same
        // member of the same shape.
        refused(
            &router,
            case,
            "RegisterImage",
            &[p("Name", name.as_str())],
            "InvalidAMIName.Malformed",
            expected,
        )
        .await;
    }

    // A name inside the rule is served.
    ok(
        &router,
        "a name inside the rule",
        "CopyImage",
        &copy_params("copy.with.a.good.name", &visible),
    )
    .await;
}

// ---------------------------------------------------------------------------
// A KMS key named without the encryption it belongs to
// ---------------------------------------------------------------------------

/// EC2's sentence for a parameter that only has a meaning together with another one the
/// request left out: the member the request GAVE is bracketed, the member it left out is not.
fn dependency_message(dependent: &str, required: &str) -> String {
    format!("The parameter [{dependent}] requires the parameter {required} to be set.")
}

/// A KMS key identifier of the form AWS KMS publishes.
const A_KMS_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";

/// RULE: `KmsKeyId` only names HOW something is encrypted, so a request that names one without
/// asking for encryption is a parameter DEPENDENCY — EC2's `InvalidParameterDependency`,
/// naming the member the request gave and the member it left out, as the model declares them —
/// wherever the pair appears, rather than each operation inventing a sentence of its own.
///
/// The rows are four of the operations that take the pair: an AMI copy, a volume create and
/// the two imports. The snapshot copy and the volume copy take it too and are driven over the
/// same refusal by their own suites (`super::copy_snapshot`, `super::copy_volumes`), each of
/// which needs a stored source to copy. Each row also shows the pair HELD together is served,
/// so the dependency is about the pair and not about the operation.
#[tokio::test]
async fn a_kms_key_without_the_encryption_it_belongs_to_is_a_parameter_dependency() {
    let router = emulator();
    let expected = dependency_message("KmsKeyId", "Encrypted");
    let visible = a_visible_ami("a KMS key without the encryption", &router).await;

    // (case, the operation, the fields beside the key)
    let rows: Vec<OperationRow> = vec![
        (
            "an AMI copy",
            "CopyImage",
            vec![
                p("Name", "copy.with.a.key"),
                p("SourceRegion", REGION),
                p("SourceImageId", &visible),
            ],
        ),
        (
            "a volume create",
            "CreateVolume",
            vec![p("AvailabilityZone", zone()), p("Size", "8")],
        ),
        ("an image import", "ImportImage", Vec::new()),
        ("a snapshot import", "ImportSnapshot", Vec::new()),
    ];
    for (case, action, fields) in rows {
        let mut params = fields;
        params.push(p("KmsKeyId", A_KMS_KEY_ID));
        refused(
            &router,
            case,
            action,
            &params,
            "InvalidParameterDependency",
            &expected,
        )
        .await;
    }

    // The pair given TOGETHER is not this refusal: the volume create stores an encrypted
    // volume under the key it was given.
    let volume = ok(
        &router,
        "a volume create carrying both",
        "CreateVolume",
        &[
            p("AvailabilityZone", zone()),
            p("Size", "8"),
            p("Encrypted", "true"),
            p("KmsKeyId", A_KMS_KEY_ID),
        ],
    )
    .await;
    assert_eq!(
        element(&volume, "encrypted").as_deref(),
        Some("true"),
        "a volume created with both reports itself encrypted, got {volume}"
    );
}
