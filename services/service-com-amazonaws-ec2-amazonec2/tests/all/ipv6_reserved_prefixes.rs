// SPDX-License-Identifier: CC0-1.0

//! Exercise IPv6 prefix reservations through the public EC2 Query operations.
use super::create_network_interface_ipv6::{call, fixtures, member, ok, Fixtures};
use super::ec2_query::{elements, error_code};
use super::wire::param;

async fn reserve(f: &Fixtures, cidr: &str, purpose: &str) -> String {
    let xml = ok(
        "reserve",
        &f.router,
        "CreateSubnetCidrReservation",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Cidr", cidr),
            param("ReservationType", purpose),
        ],
    )
    .await;
    member("reserve", &xml, "subnetCidrReservationId")
}

#[tokio::test]
async fn ipv6_reserved_count_is_atomic_scoped_and_released() {
    let f = fixtures("prefix delegation").await;
    let range = "2001:db8:a:1:1000::/80";
    let id = reserve(&f, range, "prefix").await;
    ok(
        "other subnet",
        &f.router,
        "AssociateSubnetCidrBlock",
        &[
            param("SubnetId", &f.ipv4_only_subnet),
            param("Ipv6CidrBlock", "2001:db8:a:2::/64"),
        ],
    )
    .await;
    let create = "CreateNetworkInterface";
    let unrelated = ok(
        "second subnet",
        &f.router,
        create,
        &[
            param("SubnetId", &f.ipv4_only_subnet),
            param("Ipv6PrefixCount", "1"),
        ],
    )
    .await;
    assert!(member("unrelated", &unrelated, "ipv6Prefix").starts_with("2001:db8:a:2:"));
    let subnet = &f.dual_stack_subnet;
    let (status, err) = call(
        &f.router,
        create,
        &[param("SubnetId", subnet), param("Ipv6PrefixCount", "2")],
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(error_code(&err), "InsufficientFreeAddressesInSubnet");
    let single = [param("SubnetId", subnet), param("Ipv6PrefixCount", "1")];
    let held = ok("single", &f.router, create, &single).await;
    assert_eq!(elements(&held, "ipv6Prefix"), [range]);
    let (status, err) = call(&f.router, create, &single).await;
    assert_eq!(status, 400);
    assert_eq!(error_code(&err), "InsufficientFreeAddressesInSubnet");
    ok(
        "delete",
        &f.router,
        "DeleteSubnetCidrReservation",
        &[param("SubnetCidrReservationId", &id)],
    )
    .await;
    let later = ok("fallback", &f.router, create, &single).await;
    assert_ne!(member("fallback", &later, "ipv6Prefix"), range);
    let eni = member("single", &held, "networkInterfaceId");
    let read = ok(
        "read original",
        &f.router,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", &eni)],
    )
    .await;
    assert_eq!(elements(&read, "ipv6Prefix"), [range]);
}

#[tokio::test]
async fn ipv6_assignment_spans_reservations_and_excludes_explicit_ranges() {
    let f = fixtures("assignment").await;
    let explicit = "2001:db8:a:1:1::/80";
    reserve(&f, explicit, "explicit").await;
    let created = ok(
        "exclude explicit",
        &f.router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &f.dual_stack_subnet),
            param("Ipv6PrefixCount", "1"),
        ],
    )
    .await;
    let initial = member("initial", &created, "ipv6Prefix");
    assert_ne!(initial, explicit);
    let eni = member("initial", &created, "networkInterfaceId");
    reserve(&f, "2001:db8:a:1:2000::/79", "prefix").await;
    reserve(&f, "2001:db8:a:1:1000::/80", "prefix").await;
    ok(
        "assign more",
        &f.router,
        "AssignIpv6Addresses",
        &[
            param("NetworkInterfaceId", &eni),
            param("Ipv6PrefixCount", "3"),
        ],
    )
    .await;
    let read = ok(
        "read prefixes",
        &f.router,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", &eni)],
    )
    .await;
    let mut actual = elements(&read, "ipv6Prefix");
    let mut expected = vec![
        initial,
        "2001:db8:a:1:1000::/80".to_owned(),
        "2001:db8:a:1:2000::/80".to_owned(),
        "2001:db8:a:1:2001::/80".to_owned(),
    ];
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}
