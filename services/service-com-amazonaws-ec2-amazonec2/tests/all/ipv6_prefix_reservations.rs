// SPDX-License-Identifier: CC0-1.0

//! EC2 Query regressions for automatic delegation. No request for an allocation
//! tells the service which prefix to choose.
use super::create_network_interface_ipv6::{call, fixtures, member, ok, Fixtures};
use super::ec2_query::elements;
use super::wire::param;

const CASE: &str = "automatic IPv6 delegation";

async fn reserve(f: &Fixtures, block: &str, kind: &str) -> String {
    let xml = ok(
        CASE,
        &f.router,
        "CreateSubnetCidrReservation",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Cidr", block),
            param("ReservationType", kind),
        ],
    )
    .await;
    member(CASE, &xml, "subnetCidrReservationId")
}

async fn create(f: &Fixtures, count: &str) -> String {
    ok(
        CASE,
        &f.router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Ipv6PrefixCount", count),
        ],
    )
    .await
}

async fn described(f: &Fixtures, id: &str) -> Vec<String> {
    let xml = ok(
        CASE,
        &f.router,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", id)],
    )
    .await;
    elements(&xml, "ipv6Prefix")
}

#[tokio::test]
async fn one_exact_reservation_is_used_and_exhaustion_does_not_spill_outside_it() {
    let f = fixtures(CASE).await;
    let block = "2001:db8:a:1:109::/80";
    let reservation = reserve(&f, block, "prefix").await;
    let first = create(&f, "1").await;
    let id = member(CASE, &first, "networkInterfaceId");
    assert_eq!(elements(&first, "ipv6Prefix"), [block]);
    assert_eq!(described(&f, &id).await, [block]);
    let (status, _) = call(
        &f.router,
        "AssignIpv6Addresses",
        &[
            param("NetworkInterfaceId", &id),
            param("Ipv6PrefixCount", "1"),
        ],
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(described(&f, &id).await, [block]);
    ok(
        CASE,
        &f.router,
        "DeleteSubnetCidrReservation",
        &[param("SubnetCidrReservationId", &reservation)],
    )
    .await;
    let later = create(&f, "1").await;
    assert_ne!(member(CASE, &later, "ipv6Prefix"), block);
    assert_eq!(described(&f, &id).await, [block]);
}

#[tokio::test]
async fn two_disjoint_reservations_feed_both_writers_and_skip_a_held_address() {
    let f = fixtures(CASE).await;
    ok(
        CASE,
        &f.router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Ipv6Addresses.1.Ipv6Address", "2001:db8:a:1:80::42"),
        ],
    )
    .await;
    reserve(&f, "2001:db8:a:1:80::/79", "prefix").await;
    reserve(&f, "2001:db8:a:1:af::/80", "prefix").await;
    let first = create(&f, "1").await;
    let id = member(CASE, &first, "networkInterfaceId");
    ok(
        CASE,
        &f.router,
        "AssignIpv6Addresses",
        &[
            param("NetworkInterfaceId", &id),
            param("Ipv6PrefixCount", "1"),
        ],
    )
    .await;
    let mut prefixes = described(&f, &id).await;
    prefixes.sort();
    assert_eq!(prefixes, ["2001:db8:a:1:81::/80", "2001:db8:a:1:af::/80"]);
}

#[tokio::test]
async fn explicit_space_is_not_delegated_and_a_narrow_pool_cannot_supply_a_prefix() {
    let f = fixtures(CASE).await;
    reserve(&f, "2001:db8:a:1:1::/80", "explicit").await;
    let xml = create(&f, "1").await;
    assert_ne!(member(CASE, &xml, "ipv6Prefix"), "2001:db8:a:1:1::/80");
    reserve(&f, "2001:db8:a:1:9::/81", "prefix").await;
    let (status, _) = call(
        &f.router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Ipv6PrefixCount", "1"),
        ],
    )
    .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn individual_addresses_skip_both_types_of_reservation() {
    let f = fixtures(CASE).await;
    reserve(&f, "2001:db8:a:1::/80", "prefix").await;
    reserve(&f, "2001:db8:a:1:1::/80", "explicit").await;
    let created = ok(
        CASE,
        &f.router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Ipv6AddressCount", "1"),
        ],
    )
    .await;
    let address = member(CASE, &created, "ipv6Address");
    let parsed = address.parse::<std::net::Ipv6Addr>().unwrap();
    assert!(
        parsed.segments()[4] >= 2,
        "{address} is inside a reservation"
    );
}
