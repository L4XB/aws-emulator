// SPDX-License-Identifier: CC0-1.0

//! How `UnassignPrivateIpAddresses` REFUSES the primary private IPv4 address of an interface,
//! driven over the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! RULE under test: a refusal EC2 words in its template for a member's VALUE quotes THE VALUE
//! THE REQUEST SENT — "Value (`<value>`) for parameter `<parameter>` is invalid." followed by
//! the sentence stating what is wrong with it — so the one variable part is the offending value
//! off the request, named under the parameter as the ec2Query wire spells it, and never a
//! resource read out of the store. For this operation the offending value is the address that
//! cannot come off: "unassigns the specified secondary private IP addresses … from a network
//! interface" (`UnassignPrivateIpAddresses`), and the primary address is the one an interface
//! cannot be left without, so a request naming it is refused with that address quoted —
//! which is what a caller submitting a BATCH of addresses reads to learn which of them was
//! rejected.
//!
//! The rows span what that generalises over: which address the interface holds as its primary
//! one (several values, so nothing of one run's fixture is the sentence), and where in the
//! request's list that address sits — alone, first, last, among several secondary addresses,
//! and named twice. The refused call takes nothing off, which each row reads back through
//! `DescribeNetworkInterfaces`.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{self, error_code, error_message, indexed};
use super::wire::{child_text, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The block the fixture VPC holds, out of which each row takes a `/24`.
const VPC_BLOCK: &str = "10.91.0.0/16";

/// The code EC2 refuses a parameter value it cannot use with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One call of `action` carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    ec2_query::call(router, REGION, action, params).await
}

/// One call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    ec2_query::element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The sentence EC2 words this refusal with, for the address `address`.
///
/// Written here as the template with its ONE variable part filled in, so a row's expectation is
/// the rule rather than a recorded string: the fixed text is EC2's own, and the address is the
/// row's own request value.
fn refusal_for(address: &str) -> String {
    format!(
        "Value ({address}) for parameter privateIpAddress is invalid. The primary IP address \
         of an interface cannot be unassigned."
    )
}

/// The private IPv4 addresses `DescribeNetworkInterfaces` reports for one interface — what a
/// LATER CALLER sees.
async fn described_addresses(
    case: &str,
    router: &MultiServiceRouter,
    network_interface_id: &str,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[network_interface_id]),
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .filter_map(|node| child_text(node, "privateIpAddress"))
        .collect()
}

/// One row: the interface's own primary address, the secondary addresses it is given, and the
/// list the request sends.
struct Row {
    /// How every assertion of the row names it.
    case: &'static str,
    /// The `/24` this row's subnet takes out of [`VPC_BLOCK`], so rows cannot collide over an
    /// address.
    subnet_block: &'static str,
    /// The address the interface is created with, which is the one it holds as primary.
    primary: &'static str,
    /// The secondary addresses assigned to it before the refused call.
    secondaries: &'static [&'static str],
    /// The `PrivateIpAddress.N` list the refused request carries.
    named: &'static [&'static str],
}

/// RULE: the refusal quotes the address the request named, whatever that address is and
/// wherever in the request's list it sits, and takes nothing off the interface.
#[tokio::test]
async fn the_primary_address_refusal_quotes_the_address_the_request_named() {
    let case = "the primary address refusal";
    let (router, _engine) = ec2_query::emulator();
    let router = &router;
    let created = ok(case, router, "CreateVpc", &[param("CidrBlock", VPC_BLOCK)]).await;
    let vpc_id = member(case, &created, "vpcId");

    let rows: [Row; 5] = [
        Row {
            case: "the primary address alone",
            subnet_block: "10.91.1.0/24",
            primary: "10.91.1.100",
            secondaries: &[],
            named: &["10.91.1.100"],
        },
        Row {
            case: "another interface's own primary address, alone",
            subnet_block: "10.91.2.0/24",
            primary: "10.91.2.7",
            secondaries: &[],
            named: &["10.91.2.7"],
        },
        Row {
            case: "the primary address FIRST in a batch of secondary ones",
            subnet_block: "10.91.3.0/24",
            primary: "10.91.3.200",
            secondaries: &["10.91.3.10", "10.91.3.11"],
            named: &["10.91.3.200", "10.91.3.10", "10.91.3.11"],
        },
        Row {
            case: "the primary address LAST in a batch of secondary ones",
            subnet_block: "10.91.4.0/24",
            primary: "10.91.4.5",
            secondaries: &["10.91.4.20", "10.91.4.21"],
            named: &["10.91.4.20", "10.91.4.21", "10.91.4.5"],
        },
        Row {
            case: "the primary address named twice",
            subnet_block: "10.91.5.0/24",
            primary: "10.91.5.250",
            secondaries: &["10.91.5.30"],
            named: &["10.91.5.250", "10.91.5.250"],
        },
    ];

    for row in rows {
        let Row {
            case,
            subnet_block,
            primary,
            secondaries,
            named,
        } = row;
        let created = ok(
            case,
            router,
            "CreateSubnet",
            &[param("VpcId", &vpc_id), param("CidrBlock", subnet_block)],
        )
        .await;
        let subnet = member(case, &created, "subnetId");
        let created = ok(
            case,
            router,
            "CreateNetworkInterface",
            &[
                param("SubnetId", &subnet),
                param("PrivateIpAddress", primary),
            ],
        )
        .await;
        let interface = member(case, &created, "networkInterfaceId");
        if !secondaries.is_empty() {
            let mut params = vec![param("NetworkInterfaceId", &interface)];
            params.extend(indexed("PrivateIpAddress", secondaries));
            ok(case, router, "AssignPrivateIpAddresses", &params).await;
        }
        let held_before = described_addresses(case, router, &interface).await;

        let mut params = vec![param("NetworkInterfaceId", &interface)];
        params.extend(indexed("PrivateIpAddress", named));
        let (status, body) = call(router, "UnassignPrivateIpAddresses", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        let expected = refusal_for(primary);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&interface),
            "case {case:?}: the refusal states the rejected ADDRESS, not the interface read out \
             of the store, got {message:?}"
        );

        // The whole call is refused, so every address the request named stays where it was —
        // the secondary ones included.
        let held_after = described_addresses(case, router, &interface).await;
        assert_eq!(
            held_before, held_after,
            "case {case:?}: a refused unassignment must take nothing off, got {held_after:?}"
        );
    }
}

/// RULE, the other side of it: an address the interface holds as a SECONDARY one comes off, so
/// the refusal above is about the primary address rather than about every address a request
/// names.
#[tokio::test]
async fn a_secondary_address_still_comes_off() {
    let case = "a secondary address";
    let (router, _engine) = ec2_query::emulator();
    let router = &router;
    let created = ok(case, router, "CreateVpc", &[param("CidrBlock", VPC_BLOCK)]).await;
    let vpc_id = member(case, &created, "vpcId");
    let created = ok(
        case,
        router,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.91.9.0/24")],
    )
    .await;
    let subnet = member(case, &created, "subnetId");
    let created = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &subnet),
            param("PrivateIpAddress", "10.91.9.100"),
        ],
    )
    .await;
    let interface = member(case, &created, "networkInterfaceId");
    let mut params = vec![param("NetworkInterfaceId", &interface)];
    params.extend(indexed("PrivateIpAddress", &["10.91.9.10"]));
    ok(case, router, "AssignPrivateIpAddresses", &params).await;

    let mut params = vec![param("NetworkInterfaceId", &interface)];
    params.extend(indexed("PrivateIpAddress", &["10.91.9.10"]));
    ok(case, router, "UnassignPrivateIpAddresses", &params).await;

    let held = described_addresses(case, router, &interface).await;
    assert!(
        held.contains(&"10.91.9.100".to_string()),
        "case {case:?}: the primary address stays on the interface, got {held:?}"
    );
    assert!(
        !held.contains(&"10.91.9.10".to_string()),
        "case {case:?}: the secondary address must be gone, got {held:?}"
    );
}
