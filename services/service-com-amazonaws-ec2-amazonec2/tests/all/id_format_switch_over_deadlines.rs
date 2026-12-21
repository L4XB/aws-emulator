// SPDX-License-Identifier: CC0-1.0

//! The switch-over DEADLINE every longer-ID status carries, driven over the wire the service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: `IdFormat$Deadline` is "The date in UTC at which you are permanently switched over
//! to using longer IDs. If a deadline is not yet available for this resource type, this field is
//! not returned" — a date Amazon Web Services PUBLISHES per resource type, not a value this
//! account's settings decide. So every resource type that has a longer-ID setting at all is
//! reported with the date published for it, the same instant for every principal, in every
//! report that projects an `IdFormat`, and whatever the type's setting currently is.
//!
//! The rows span the class rather than one recorded request: every resource type the service
//! holds a setting for (`crate::state::LONGER_ID_RESOURCE_TYPES`), the three reports that
//! project the shape (`DescribeIdFormat`, `DescribeIdentityIdFormat` and
//! `DescribeAggregateIdFormat`), the
//! two waves the model's own split records — the types past their opt-in period, which
//! `ModifyIdentityIdFormat` no longer accepts, against the ones it still does — a narrowing to
//! ONE type, a type whose setting a write has just turned off, and the refusal a type the
//! catalog does not hold gets.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{as_timestamp, error_code};
use super::wire::{child_text, document, param, set_items, Param};

/// The Region every call here is signed for. A longer-ID setting is a fact of the account in
/// the Region the request is signed for, and the deadline a fact of the resource type.
const REGION: &str = "us-east-1";

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it. These reports
/// read the store and write nothing, so the engine handle is not needed here.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call to `action` with `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One reported status: the resource type, the deadline text the body carried, and the setting.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    resource: String,
    deadline: Option<String>,
    use_long_ids: String,
}

/// Every status a body carries under the `statusSet` of the element that holds it, in body
/// order — the response envelope itself for the reports keyed on no principal.
fn statuses(case: &str, body: &str) -> Vec<Status> {
    let parsed = document(case, body);
    set_items(parsed.root_element(), "statusSet")
        .into_iter()
        .map(|status| Status {
            resource: child_text(status, "resource")
                .unwrap_or_else(|| panic!("case {case:?}: a status with no <resource>: {body}")),
            deadline: child_text(status, "deadline"),
            use_long_ids: child_text(status, "useLongIds")
                .unwrap_or_else(|| panic!("case {case:?}: a status with no <useLongIds>: {body}")),
        })
        .collect()
}

/// The statuses `action` reports for `params`, required to succeed.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[Param],
) -> Vec<Status> {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    statuses(case, &body)
}

/// The ARN of the account's root user — the principal the per-principal report is asked about,
/// and the one every other principal defaults to.
fn root() -> String {
    ec2::state::root_principal_arn()
}

/// The three reports that project an `IdFormat` status set, each with the parameters that ask
/// it about the whole catalog.
fn whole_catalog_reports() -> Vec<(&'static str, Vec<Param>)> {
    vec![
        ("DescribeIdFormat", Vec::new()),
        (
            "DescribeIdentityIdFormat",
            vec![param("PrincipalArn", &root())],
        ),
        ("DescribeAggregateIdFormat", Vec::new()),
    ]
}

/// The deadline reported for `resource` in `reported`, required to be present and to be a
/// timestamp.
fn deadline_of(case: &str, reported: &[Status], resource: &str) -> f64 {
    let status = reported
        .iter()
        .find(|status| status.resource == resource)
        .unwrap_or_else(|| panic!("case {case:?}: no status for {resource:?}, got {reported:?}"));
    let deadline = status.deadline.as_deref().unwrap_or_else(|| {
        panic!("case {case:?}: the status of {resource:?} carries no deadline: {status:?}")
    });
    as_timestamp(deadline).unwrap_or_else(|| {
        panic!("case {case:?}: the deadline of {resource:?} must be a timestamp, got {deadline:?}")
    })
}

/// Every type the catalog publishes is reported with a deadline, in every report that projects
/// the shape — and one type's deadline is the same instant in all of them.
#[tokio::test]
async fn every_longer_id_status_carries_the_deadline_published_for_its_type() {
    let router = emulator();
    let catalog = ec2::state::LONGER_ID_RESOURCE_TYPES;

    let mut by_report: Vec<(&str, Vec<Status>)> = Vec::new();
    for (action, params) in whole_catalog_reports() {
        let reported = reported(&router, action, action, &params).await;
        assert_eq!(
            reported
                .iter()
                .map(|status| status.resource.clone())
                .collect::<Vec<String>>(),
            catalog
                .iter()
                .map(|resource| (*resource).to_string())
                .collect::<Vec<String>>(),
            "case {action:?}: expected one status per type of the catalog, got {reported:?}"
        );
        for resource in catalog {
            // Present, and the published instant rather than the empty element.
            deadline_of(action, &reported, resource);
        }
        by_report.push((action, reported));
    }

    // One type, one instant: the deadline is a fact of the TYPE, so no two reports of it may
    // differ.
    let (first_action, first) = &by_report[0];
    for (action, reported) in &by_report[1..] {
        for resource in catalog {
            let case = format!("{first_action} against {action}");
            assert_eq!(
                deadline_of(&case, first, resource),
                deadline_of(&case, reported, resource),
                "case {case:?}: the deadline of {resource:?} must be one instant"
            );
        }
    }
}

/// The two waves the model's own split records carry different dates, and the types past their
/// opt-in period were switched over FIRST: `ModifyIdentityIdFormat` accepts "resource types that
/// are within the opt-in period" only, so the types it leaves out are the ones already past
/// their deadline.
#[tokio::test]
async fn a_type_past_its_opt_in_period_carries_the_earlier_deadline() {
    let router = emulator();
    let case = "the two waves";
    let reported = reported(
        &router,
        case,
        "DescribeIdentityIdFormat",
        &[param("PrincipalArn", &root())],
    )
    .await;

    for past in ec2::state::PERMANENT_LONGER_ID_RESOURCE_TYPES {
        let past_deadline = deadline_of(case, &reported, past);
        for within in ec2::state::OPT_IN_LONGER_ID_RESOURCE_TYPES {
            let within_deadline = deadline_of(case, &reported, within);
            assert!(
                past_deadline < within_deadline,
                "case {case:?}: {past:?} is past its opt-in period, so its deadline \
                 ({past_deadline}) must precede {within:?}'s ({within_deadline})"
            );
        }
    }

    // Every type of one wave carries the same published date: the date is the wave's, not the
    // type's own invention.
    for wave in [
        ec2::state::PERMANENT_LONGER_ID_RESOURCE_TYPES.as_slice(),
        ec2::state::OPT_IN_LONGER_ID_RESOURCE_TYPES.as_slice(),
    ] {
        let first = deadline_of(case, &reported, wave[0]);
        for resource in wave {
            assert_eq!(
                deadline_of(case, &reported, resource),
                first,
                "case {case:?}: {resource:?} must carry its wave's published date"
            );
        }
    }
}

/// `Resource` narrows the report to the one type it names, which still carries the deadline
/// published for it — the same instant the whole-catalog report gives.
///
/// The rows span the catalog: types of both waves, and types the recorded traffic this rule was
/// read from never named.
#[tokio::test]
async fn one_named_resource_keeps_its_published_deadline() {
    let router = emulator();
    let whole = reported(
        &router,
        "the whole catalog",
        "DescribeIdFormat",
        &Vec::new(),
    )
    .await;

    // One type of each wave, plus types further down the catalog, read through both reports
    // that take a `Resource`.
    for resource in [
        "instance",
        "snapshot",
        "flow-log",
        "vpc-endpoint",
        "subnet-ipv6-cidr-block-association",
        "vpn-gateway",
    ] {
        for (action, extra) in [
            ("DescribeIdFormat", Vec::new()),
            (
                "DescribeIdentityIdFormat",
                vec![param("PrincipalArn", &root())],
            ),
        ] {
            let case = format!("{action} narrowed to {resource}");
            let mut params = extra;
            params.push(param("Resource", resource));
            let narrowed = reported(&router, &case, action, &params).await;
            assert_eq!(
                narrowed.len(),
                1,
                "case {case:?}: expected exactly the named type, got {narrowed:?}"
            );
            assert_eq!(
                narrowed[0].resource, resource,
                "case {case:?}: expected the named type, got {narrowed:?}"
            );
            assert_eq!(
                deadline_of(&case, &narrowed, resource),
                deadline_of(&case, &whole, resource),
                "case {case:?}: a narrowed report must carry the type's published deadline"
            );
        }
    }
}

/// The deadline is a fact of the TYPE: turning a type's setting off changes `useLongIds` and
/// leaves the deadline exactly where it was, and reading the report twice answers the same
/// thing — a report writes nothing.
#[tokio::test]
async fn the_deadline_does_not_follow_the_setting() {
    let router = emulator();
    let case = "a setting turned off";
    let resource = "flow-log";

    let before = reported(&router, case, "DescribeIdFormat", &Vec::new()).await;
    // A report changes nothing a later caller sees.
    let again = reported(&router, case, "DescribeIdFormat", &Vec::new()).await;
    assert_eq!(
        before, again,
        "case {case:?}: two reports of one store must answer the same statuses"
    );

    let (status, body) = call(
        &router,
        "ModifyIdentityIdFormat",
        &[
            param("PrincipalArn", &root()),
            param("Resource", resource),
            param("UseLongIds", "false"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the write must be served, got {status} with body {body}"
    );

    let after = reported(&router, case, "DescribeIdFormat", &Vec::new()).await;
    let setting = after
        .iter()
        .find(|status| status.resource == resource)
        .unwrap_or_else(|| panic!("case {case:?}: no status for {resource:?}: {after:?}"));
    assert_eq!(
        setting.use_long_ids, "false",
        "case {case:?}: the write must be what the report reads back, got {setting:?}"
    );
    assert_eq!(
        deadline_of(case, &after, resource),
        deadline_of(case, &before, resource),
        "case {case:?}: the deadline is published for the type, so a setting cannot move it"
    );
    // And no other type's deadline moved either.
    for other in ec2::state::LONGER_ID_RESOURCE_TYPES {
        assert_eq!(
            deadline_of(case, &after, other),
            deadline_of(case, &before, other),
            "case {case:?}: the deadline of {other:?} must not follow another type's setting"
        );
    }
}

/// The resource types a recorded `DescribePrincipalIdFormat` reports that the model's own
/// enumeration of them (`DescribeIdentityIdFormatRequest$Resource`) does not list: the IPv6
/// CIDR block association types, which entered the longer-ID migration after that text was
/// written. They are pinned by name because the catalog is otherwise read straight off the
/// model's list.
const LATE_LONGER_ID_RESOURCE_TYPES: [&str; 2] = [
    "subnet-ipv6-cidr-block-association",
    "vpc-ipv6-cidr-block-association",
];

/// The types that enumeration lists which a recorded report does NOT carry a status for:
/// `subnet-cidr-block-association`, which names no resource of this API — a subnet carries one
/// IPv4 `CidrBlock` and only an `Ipv6CidrBlockAssociationSet` (`Subnet`), where a VPC carries an
/// association set for each family and so has a type for each — and `prefix-list`.
const UNREPORTED_LONGER_ID_RESOURCE_TYPES: [&str; 2] =
    ["prefix-list", "subnet-cidr-block-association"];

/// RULE: `IdFormat$Deadline` is "the DATE in UTC at which you are permanently switched over to
/// using longer IDs", so the instant every status carries is that date's midnight UTC — a time
/// of day would name an hour nothing publishes.
///
/// Asserted over the WHOLE catalog in every report that projects the shape, so no type and no
/// wave can carry an instant of its own inside its date.
#[tokio::test]
async fn every_published_deadline_is_a_date_at_midnight_utc() {
    let router = emulator();
    let seconds_per_day = 86_400.0;

    for (action, params) in whole_catalog_reports() {
        let reported = reported(&router, action, action, &params).await;
        for resource in ec2::state::LONGER_ID_RESOURCE_TYPES {
            let deadline = deadline_of(action, &reported, resource);
            assert_eq!(
                deadline % seconds_per_day,
                0.0,
                "case {action:?}: the deadline of {resource:?} names a date, so it falls at \
                 midnight UTC, got {deadline}"
            );
        }
    }
}

/// RULE: every resource type the service holds a longer-ID setting for is reported with one,
/// and only those — the catalog is the set of types that HAVE such a setting rather than the
/// enumeration the model's own member text carries, which predates both the types that joined
/// the migration last and the ones it lists that name no resource of the API.
#[tokio::test]
async fn the_catalog_is_the_types_that_have_a_setting_not_the_models_list() {
    let router = emulator();

    for resource in LATE_LONGER_ID_RESOURCE_TYPES {
        assert!(
            ec2::state::LONGER_ID_RESOURCE_TYPES.contains(&resource),
            "case {resource:?}: expected the catalog to hold the type"
        );
        // Reported in the whole-catalog projections, and selectable on its own.
        for (action, params) in whole_catalog_reports() {
            let reported = reported(&router, action, action, &params).await;
            let case = format!("{action} about {resource}");
            assert!(
                reported.iter().any(|status| status.resource == resource),
                "case {case:?}: expected a status for {resource:?}, got {reported:?}"
            );
            deadline_of(&case, &reported, resource);
        }
        let case = format!("DescribeIdFormat narrowed to {resource}");
        let narrowed = reported(
            &router,
            &case,
            "DescribeIdFormat",
            &[param("Resource", resource)],
        )
        .await;
        assert_eq!(
            narrowed.len(),
            1,
            "case {case:?}: expected exactly the named type, got {narrowed:?}"
        );
        assert_eq!(
            narrowed[0].resource, resource,
            "case {case:?}: expected the named type, got {narrowed:?}"
        );
    }

    // And no status at all for a type the service holds no setting for.
    for resource in UNREPORTED_LONGER_ID_RESOURCE_TYPES {
        assert!(
            !ec2::state::LONGER_ID_RESOURCE_TYPES.contains(&resource),
            "case {resource:?}: expected the catalog not to hold the type"
        );
        for (action, params) in whole_catalog_reports() {
            let reported = reported(&router, action, action, &params).await;
            let case = format!("{action} about {resource}");
            assert!(
                !reported.iter().any(|status| status.resource == resource),
                "case {case:?}: expected no status for {resource:?}, got {reported:?}"
            );
        }
    }
}

/// A `Resource` the catalog does not hold is REFUSED rather than answered with an empty or a
/// whole-catalog report, and so is a principal ARN that names no principal of this account.
#[tokio::test]
async fn a_resource_outside_the_catalog_is_refused() {
    let router = emulator();

    // Values outside `LONGER_ID_RESOURCE_TYPES`: a word that is no type, a type of the catalog
    // with something added, a prefix of one, the empty value, and the modify's `all-current`
    // wildcard, which is a word of the WRITE's member rather than of a report's.
    for outside in ["not-a-resource", "instances", "instanc", "", "all-current"] {
        for (action, extra) in [
            ("DescribeIdFormat", Vec::new()),
            (
                "DescribeIdentityIdFormat",
                vec![param("PrincipalArn", &root())],
            ),
        ] {
            let case = format!("{action} asked about {outside:?}");
            let mut params = extra;
            params.push(param("Resource", outside));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a type outside the catalog must be refused, got {status} with \
                 body {body}"
            );
            assert!(
                !error_code(&body).is_empty(),
                "case {case:?}: the refusal must carry an error code, got {body}"
            );
        }
    }

    for arn in ["not-an-arn", "arn:aws:iam::123456789012:root"] {
        let case = format!("a principal named {arn:?}");
        let (status, body) = call(
            &router,
            "DescribeIdentityIdFormat",
            &[param("PrincipalArn", arn)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a principal of no account of this emulator must be refused, got \
             {status} with body {body}"
        );
        assert!(
            !error_code(&body).is_empty(),
            "case {case:?}: the refusal must carry an error code, got {body}"
        );
    }
}
