// SPDX-License-Identifier: CC0-1.0

//! What the application-status-check lifecycle REPORTS about a check it just created, driven
//! over the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST
//! answered with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! Two rules, both about the ONE stored record every one of these operations projects
//! (`ApplicationStatusCheckResponseObject`):
//!
//! * The id a create mints is an id EC2 ISSUES: the resource's prefix and 17 lowercase
//!   hexadecimal digits of an OPAQUE identifier, drawn from the long-id space rather than
//!   counted up, so its digits carry no hint of how many checks the account has created — while
//!   still being unique and still ordering the checks as they were created.
//! * Every member the service applies a value for — the device index, the IP scope and the IP
//!   version a request may leave out, and the protocol, which EC2 reads without regard to case
//!   and reports as the request spelled it — is carried by the create, by the describe that
//!   reads the check back and by the delete that answers the same projection. One stored
//!   record, three reports that cannot disagree.
//!
//! The rows span the class rather than one recorded request: a create that leaves every
//! optional member out, creates that name each value the two modelled enums publish, a device
//! index above the default, both protocols in the spelling the model declares and in another
//! ASCII case, and several checks in a row so the ids can be compared with each other.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{is_long_id, param, Param};

/// The Region every call here is signed for. A check's configuration is a fact of the check
/// rather than of the Region.
const REGION: &str = "us-west-2";

/// The lowest identifier an id this service ISSUES carries: `16^16`, the value above which all
/// 17 hexadecimal digits of the suffix carry entropy (its leading digit included). An id minted
/// from a counter prints far below it, as a zero-padded sequence number — which is what this
/// bound tells an opaque identifier from.
const LEAST_ISSUED_IDENTIFIER: u128 = 1 << 64;

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `CreateApplicationStatusCheck` with `params`, required to succeed. Answers the body.
async fn create(router: &MultiServiceRouter, case: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, "CreateApplicationStatusCheck", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the create must be served, got HTTP {status} with body {body}"
    );
    body
}

/// The id the create in `body` minted.
fn minted_id(case: &str, body: &str) -> String {
    element(body, "applicationStatusCheckId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint an id: {body}"))
}

/// The identifier an EC2 long-form id names, read back out of its digits.
fn identifier_of(case: &str, id: &str) -> u128 {
    let suffix = id
        .rsplit_once('-')
        .unwrap_or_else(|| panic!("case {case:?}: {id:?} carries no id suffix"))
        .1;
    u128::from_str_radix(suffix, 16)
        .unwrap_or_else(|_| panic!("case {case:?}: {id:?} is not a hexadecimal identifier"))
}

/// Every check the account holds, as `DescribeApplicationStatusChecks` reports it for one id.
async fn describe(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeApplicationStatusChecks",
        &[param("ApplicationStatusCheckId.1", id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the check must read back, got HTTP {status} with body {body}"
    );
    body
}

/// `DeleteApplicationStatusCheck` for `id`, required to succeed. Answers the body.
async fn delete(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DeleteApplicationStatusCheck",
        &[param("ApplicationStatusCheckId", id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete must be served, got HTTP {status} with body {body}"
    );
    body
}

/// The id a create mints is `asc-` and 17 lowercase hexadecimal digits of an OPAQUE identifier:
/// drawn high in the long-id space rather than counted from one, distinct from every other
/// check's, still ordered as the checks were created, and an id the describe resolves.
#[tokio::test]
async fn a_created_check_carries_an_issued_opaque_id() {
    let router = emulator();
    let prefix = ec2::state::APPLICATION_STATUS_CHECK_ID_PREFIX;

    // The rows differ in the configuration the check is created with, so the id is not a
    // function of the request: the port, the path and the protocol all vary.
    let rows: [(&str, &str, &str); 4] = [
        ("80", "/health", "http"),
        ("443", "/status", "https"),
        ("8080", "/", "http"),
        ("65535", "/ready", "HTTPS"),
    ];

    let mut minted: Vec<(String, u128)> = Vec::new();
    for (port, path, protocol) in rows {
        let case = format!("a check on {protocol} {port}{path}");
        let body = create(
            &router,
            &case,
            &[
                param("Protocol", protocol),
                param("Port", port),
                param("Path", path),
            ],
        )
        .await;
        let id = minted_id(&case, &body);
        assert!(
            is_long_id(prefix, &id),
            "case {case:?}: expected {prefix}- and 17 lowercase hex digits, got {id:?}"
        );
        let identifier = identifier_of(&case, &id);
        assert!(
            identifier >= LEAST_ISSUED_IDENTIFIER,
            "case {case:?}: an issued id names an opaque identifier rather than a position in \
             a sequence, got {id:?} ({identifier})"
        );
        // The describe resolves exactly the check the create answered with.
        let described = describe(&router, &case, &id).await;
        assert_eq!(
            elements(&described, "applicationStatusCheckId"),
            vec![id.clone()],
            "case {case:?}: the minted id must name the stored check, got {described}"
        );
        minted.push((id, identifier));
    }

    // No two checks share an id, and the ids order the checks as they were created — the order
    // a describe reports and pages over.
    for window in minted.windows(2) {
        let (before, after) = (&window[0], &window[1]);
        assert!(
            before.1 < after.1,
            "every id must be drawn above the ids already issued, got {before:?} then {after:?}"
        );
    }
}

/// One create row: the case, the parameters beside the required ones, and the members the
/// stored check must report back.
struct Row {
    case: &'static str,
    params: Vec<Param>,
    protocol: &'static str,
    device_index: &'static str,
    ip_version: &'static str,
    ip_scope: &'static str,
}

/// The create table: a request that leaves every optional member out takes the service's
/// documented values, and a request that names one takes what it named.
///
/// `IpVersionEnum` publishes `ipv4` and `ipv6` and `IpScopeEnum` publishes `private`
/// (`crate::ops::types::IP_VERSION_ENUM_VALUES` / `IP_SCOPE_ENUM_VALUES`), so both members are
/// driven over every value the model declares, beside the defaults an absent member takes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "every optional member left out",
            params: Vec::new(),
            protocol: "http",
            device_index: "0",
            ip_version: "ipv4",
            ip_scope: "private",
        },
        Row {
            case: "the protocol spelled in upper case",
            params: vec![param("Protocol", "HTTP")],
            protocol: "HTTP",
            device_index: "0",
            ip_version: "ipv4",
            ip_scope: "private",
        },
        Row {
            case: "a device index above the default",
            params: vec![param("DeviceIndex", "3")],
            protocol: "http",
            device_index: "3",
            ip_version: "ipv4",
            ip_scope: "private",
        },
        Row {
            case: "the other IP version, named",
            params: vec![param("IpVersion", "ipv6"), param("IpScope", "private")],
            protocol: "http",
            device_index: "0",
            ip_version: "ipv6",
            ip_scope: "private",
        },
        Row {
            case: "every member named, on the other protocol",
            params: vec![
                param("Protocol", "HTTPS"),
                param("DeviceIndex", "7"),
                param("IpVersion", "ipv4"),
                param("IpScope", "private"),
            ],
            protocol: "HTTPS",
            device_index: "7",
            ip_version: "ipv4",
            ip_scope: "private",
        },
    ]
}

/// The create, the describe and the delete all report the same stored record: the device index,
/// the IP scope and the IP version the service applied, and the protocol as the request spelled
/// it.
#[tokio::test]
async fn the_created_check_reports_the_same_members_through_every_read() {
    let router = emulator();

    for row in rows() {
        // `Port` is the one member with no default, so every row carries it; `Protocol` is
        // required too and is named by the row when the row is about it.
        let mut params = vec![param("Port", "80")];
        if !row
            .params
            .iter()
            .any(|(name, _)| name == "Protocol")
        {
            params.push(param("Protocol", row.protocol));
        }
        params.extend(row.params.clone());

        let created = create(&router, row.case, &params).await;
        let id = minted_id(row.case, &created);
        let described = describe(&router, row.case, &id).await;
        let deleted = delete(&router, row.case, &id).await;

        for (report, body) in [
            ("the create", &created),
            ("the describe", &described),
            ("the delete", &deleted),
        ] {
            for (member, expected) in [
                ("protocol", row.protocol),
                ("deviceIndex", row.device_index),
                ("ipVersion", row.ip_version),
                ("ipScope", row.ip_scope),
            ] {
                assert_eq!(
                    element(body, member).as_deref(),
                    Some(expected),
                    "case {:?}: {report} must report {member} as {expected:?}, got {body}",
                    row.case
                );
            }
        }
    }
}
