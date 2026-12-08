// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the chain a client that RECONCILES IPAM monitoring walks — discover the
//! resource CIDR of a pool-allocated VPC, decide its monitoring, read the decision back — driven
//! over the wire the service actually speaks: `ec2Query`, an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=…`, answered with XML
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules, each asserted over a SET of inputs rather than one:
//!
//! 1. A VPC that took its range out of an IPAM pool is a resource CIDR of that IPAM's private
//!    default scope AS SOON AS IT EXISTS: the FIRST `GetIpamResourceCidrs` naming it reports the
//!    row, with the range the create answered and the pool that handed the range out. The report
//!    is derived from the store, so nothing has to settle first and no second call makes the row
//!    appear.
//! 2. Every `ModifyIpamResourceCidr` on ONE record ANSWERS ON ITS OWN, whatever else is writing
//!    that record at the same instant: each simultaneous call comes back with the resource CIDR
//!    or with a modelled refusal, the record stays single-valued, and the scope then reports it
//!    in exactly one `IpamManagementState` — one of the states the decisions actually asked for,
//!    never a half-applied row and never nothing at all.
//! 3. Re-asserting the state a record settled in ROUND-TRIPS: a `ModifyIpamResourceCidr` that
//!    asks for the monitoring the record already has answers that same state and leaves it, so a
//!    client that reconciles to a state it just read is not pushed off it.
//!
//! The rows of each table differ along what those rules generalise over: how the VPC's range was
//! chosen (a size the pool fills, a size at the edge of what a VPC may have, a block the request
//! names itself), how many VPCs share one pool, how many callers write one record at once, which
//! monitoring each of them asks for, and which state the record is standing in when it is
//! re-asserted.
//!
//! Nothing here waits a fixed span: the simultaneous writers are released together and then
//! joined, under a deadline far past any work one call does, so a loaded host costs more time
//! rather than a different verdict.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use ec2::state::{
    ADDRESS_FAMILY_IPV4, IPAM_MANAGEMENT_STATE_IGNORED, IPAM_MANAGEMENT_STATE_MANAGED,
    IPAM_MANAGEMENT_STATE_UNMANAGED, IPAM_RESOURCE_TYPE_VPC,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The Region every call here is signed for, which is therefore the IPAM's home Region, the one
/// operating Region its creation gives it, and the `ResourceRegion` of every resource below.
const REGION: &str = "us-east-1";

/// The space provisioned to the pool every VPC here takes its range out of.
const POOL_SPACE: &str = "10.222.0.0/16";

/// How long the join of the simultaneous writers below waits before calling one of them hung.
///
/// Far above the work any one of these calls does — each is a single in-process store write — so a
/// loaded or a slow host joins well inside it and the deadline only ever reports a call that
/// never came back at all.
const WRITER_DEADLINE: Duration = Duration::from_secs(60);

/// The `IpamManagementState` values the modelled catalog holds, as this crate names them: the
/// states a settled record may be reported in
/// (`smithy_query(query="shape",shape="IpamManagementState")`).
const MANAGEMENT_STATES: [&str; 3] = [
    IPAM_MANAGEMENT_STATE_MANAGED,
    IPAM_MANAGEMENT_STATE_UNMANAGED,
    IPAM_MANAGEMENT_STATE_IGNORED,
];

/// One `action` call signed for [`REGION`], as its HTTP status and XML body.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn minted(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The IPAM, its private default scope and one pool of that scope with [`POOL_SPACE`] provisioned
/// to it — the fixture the recorded reconciliation chain starts from.
///
/// The router is shared behind an [`Arc`] because the simultaneous writers below are spawned onto
/// the runtime's own threads, which is what makes them contend for the store rather than take
/// turns.
struct Fixture {
    router: Arc<MultiServiceRouter>,
    private_scope_id: String,
    pool_id: String,
}

/// Build that fixture over the wire: `CreateIpam`, then `CreateIpamPool` in its private default
/// scope, then `ProvisionIpamPoolCidr` of the space the VPCs draw on.
async fn fixture(case: &str) -> Fixture {
    let (router, _engine) = super::ec2_query::emulator();
    let ipam = ok(case, &router, "CreateIpam", &[]).await;
    let private_scope_id = minted(case, &ipam, "privateDefaultScopeId");
    let created = ok(
        case,
        &router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &private_scope_id),
            param("AddressFamily", ADDRESS_FAMILY_IPV4),
            param("Locale", REGION),
        ],
    )
    .await;
    let pool_id = minted(case, &created, "ipamPoolId");
    ok(
        case,
        &router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", POOL_SPACE)],
    )
    .await;
    Fixture {
        router: Arc::new(router),
        private_scope_id,
        pool_id,
    }
}

/// One VPC created out of the fixture's pool, carrying `members` beside `Ipv4IpamPoolId`, as its
/// `VpcId` and the range the create answered with.
async fn vpc_out_of_the_pool(case: &str, fixture: &Fixture, members: &[Param]) -> (String, String) {
    let mut params = vec![param("Ipv4IpamPoolId", &fixture.pool_id)];
    params.extend(members.iter().cloned());
    let created = ok(case, &fixture.router, "CreateVpc", &params).await;
    (
        minted(case, &created, "vpcId"),
        minted(case, &created, "cidrBlock"),
    )
}

/// One resource CIDR as a response reports it, in the members these rules speak about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedResourceCidr {
    ipam_scope_id: Option<String>,
    ipam_pool_id: Option<String>,
    resource_id: Option<String>,
    resource_type: Option<String>,
    resource_cidr: Option<String>,
    resource_region: Option<String>,
    management_state: Option<String>,
}

/// One reported resource CIDR read off the element `node`.
fn read_resource_cidr(node: roxmltree::Node<'_, '_>) -> ReportedResourceCidr {
    ReportedResourceCidr {
        ipam_scope_id: child_text(node, "ipamScopeId"),
        ipam_pool_id: child_text(node, "ipamPoolId"),
        resource_id: child_text(node, "resourceId"),
        resource_type: child_text(node, "resourceType"),
        resource_cidr: child_text(node, "resourceCidr"),
        resource_region: child_text(node, "resourceRegion"),
        management_state: child_text(node, "managementState"),
    }
}

/// Every resource CIDR `GetIpamResourceCidrs` reports for `resource_id` in the fixture's private
/// scope.
async fn reported_for(
    case: &str,
    fixture: &Fixture,
    resource_id: &str,
) -> Vec<ReportedResourceCidr> {
    let body = ok(
        case,
        &fixture.router,
        "GetIpamResourceCidrs",
        &[
            param("IpamScopeId", &fixture.private_scope_id),
            param("ResourceId", resource_id),
        ],
    )
    .await;
    let parsed = document(case, &body);
    set_items(parsed.root_element(), "ipamResourceCidrSet")
        .into_iter()
        .map(read_resource_cidr)
        .collect()
}

/// The ONE resource CIDR the scope reports for `resource_id` — a record a caller writes is
/// single-valued, so a report carrying none or several of them is the failure named here rather
/// than a confusing assertion further down.
async fn the_one_row(case: &str, fixture: &Fixture, resource_id: &str) -> ReportedResourceCidr {
    let reported = reported_for(case, fixture, resource_id).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected exactly one resource CIDR for {resource_id}, got {reported:?}"
    );
    reported.into_iter().next().expect("one reported row")
}

/// The state the scope reports `resource_id` in.
async fn settled_state(case: &str, fixture: &Fixture, resource_id: &str) -> String {
    the_one_row(case, fixture, resource_id)
        .await
        .management_state
        .unwrap_or_else(|| panic!("case {case:?}: the row for {resource_id} reports no state"))
}

/// The form fields of a `ModifyIpamResourceCidr` naming one resource CIDR of the fixture's private
/// scope.
fn modify_params(
    private_scope_id: &str,
    resource_id: &str,
    resource_cidr: &str,
    monitored: bool,
) -> Vec<Param> {
    vec![
        param("CurrentIpamScopeId", private_scope_id),
        param("ResourceId", resource_id),
        param("ResourceCidr", resource_cidr),
        param("ResourceRegion", REGION),
        param("Monitored", if monitored { "true" } else { "false" }),
    ]
}

/// One `ModifyIpamResourceCidr` that has to succeed, and the resource CIDR it answered with.
async fn modify(
    case: &str,
    fixture: &Fixture,
    resource_id: &str,
    resource_cidr: &str,
    monitored: bool,
) -> ReportedResourceCidr {
    let body = ok(
        case,
        &fixture.router,
        "ModifyIpamResourceCidr",
        &modify_params(
            &fixture.private_scope_id,
            resource_id,
            resource_cidr,
            monitored,
        ),
    )
    .await;
    let parsed = document(case, &body);
    let node = child(parsed.root_element(), "ipamResourceCidr")
        .unwrap_or_else(|| panic!("case {case:?}: no <ipamResourceCidr> in {body}"));
    read_resource_cidr(node)
}

/// Whether `GetIpamPoolAllocations` reports the fixture's pool as holding `resource_cidr` for
/// `resource_id` — the independent reading of "does a pool of this scope hand out that range",
/// which is what a `managed` row claims.
async fn pool_holds(case: &str, fixture: &Fixture, resource_id: &str, resource_cidr: &str) -> bool {
    let body = ok(
        case,
        &fixture.router,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", &fixture.pool_id)],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "ipamPoolAllocationId").is_some())
        .any(|node| {
            child_text(node, "resourceId").as_deref() == Some(resource_id)
                && child_text(node, "cidr").as_deref() == Some(resource_cidr)
        })
}

/// What one of the simultaneous writers asked for and what it answered.
#[derive(Debug)]
struct WriterOutcome {
    monitored: bool,
    status: u16,
    body: String,
}

/// Release `flags.len()` `ModifyIpamResourceCidr` calls on ONE record at the same instant — each
/// asking for the monitoring its flag names — and answer what every one of them came back with.
///
/// The writers are spawned onto the runtime's threads and held at a barrier until the last of them
/// is ready, so they reach the record together rather than in the order they were started.
async fn write_together(
    case: &str,
    fixture: &Fixture,
    resource_id: &str,
    resource_cidr: &str,
    flags: &[bool],
) -> Vec<WriterOutcome> {
    let barrier = Arc::new(tokio::sync::Barrier::new(flags.len()));
    let mut tasks = Vec::new();
    for &monitored in flags {
        let router = Arc::clone(&fixture.router);
        let barrier = Arc::clone(&barrier);
        let params = modify_params(
            &fixture.private_scope_id,
            resource_id,
            resource_cidr,
            monitored,
        );
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            let (status, body) = invoke(&router, "ModifyIpamResourceCidr", &params).await;
            WriterOutcome {
                monitored,
                status,
                body,
            }
        }));
    }

    let mut outcomes = Vec::new();
    for task in tasks {
        let joined = tokio::time::timeout(WRITER_DEADLINE, task)
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: a simultaneous ModifyIpamResourceCidr on {resource_id} never \
                     answered"
                )
            })
            .unwrap_or_else(|error| {
                panic!("case {case:?}: a simultaneous writer did not run to completion: {error}")
            });
        outcomes.push(joined);
    }
    outcomes
}

/// RULE 1: the resource CIDR of a VPC that took its range out of an IPAM pool is reported by the
/// FIRST `GetIpamResourceCidrs` that names it — with the range the create answered, the pool that
/// handed it out, and the scope it sits in.
///
/// The rows differ along how the range was chosen and how many VPCs share the pool, which is what
/// the rule generalises over; the pool's own allocation report is read beside the row, so a
/// `managed` claim is checked against the operation that OWNS allocations rather than against
/// another reading of the same derivation.
#[tokio::test]
async fn a_pool_allocated_vpc_is_a_resource_cidr_of_the_scope_at_once() {
    // (case, the members each `CreateVpc` of the row carries beside `Ipv4IpamPoolId`)
    let rows: Vec<(&str, Vec<Vec<Param>>)> = vec![
        (
            "a size the pool fills",
            vec![vec![param("Ipv4NetmaskLength", "24")]],
        ),
        (
            "a larger size the pool fills",
            vec![vec![param("Ipv4NetmaskLength", "20")]],
        ),
        (
            "the smallest block a VPC may have",
            vec![vec![param(
                "Ipv4NetmaskLength",
                &ec2::state::MAX_VPC_IPV4_PREFIX.to_string(),
            )]],
        ),
        (
            "a block the request names itself",
            vec![vec![param("CidrBlock", "10.222.7.0/24")]],
        ),
        (
            "three VPCs out of one pool",
            vec![
                vec![param("Ipv4NetmaskLength", "24")],
                vec![param("Ipv4NetmaskLength", "26")],
                vec![param("CidrBlock", "10.222.9.0/24")],
            ],
        ),
    ];

    for (case, requests) in rows {
        let fixture = fixture(case).await;
        let mut created: Vec<(String, String)> = Vec::new();
        for members in &requests {
            created.push(vpc_out_of_the_pool(case, &fixture, members).await);
        }

        for (vpc_id, cidr) in &created {
            let row = the_one_row(case, &fixture, vpc_id).await;
            assert_eq!(
                row,
                ReportedResourceCidr {
                    ipam_scope_id: Some(fixture.private_scope_id.clone()),
                    ipam_pool_id: Some(fixture.pool_id.clone()),
                    resource_id: Some(vpc_id.clone()),
                    resource_type: Some(IPAM_RESOURCE_TYPE_VPC.to_string()),
                    resource_cidr: Some(cidr.clone()),
                    resource_region: Some(REGION.to_string()),
                    management_state: Some(IPAM_MANAGEMENT_STATE_MANAGED.to_string()),
                },
                "case {case:?}: the first read naming {vpc_id} must report it holding {cidr} out \
                 of the pool, got {row:?}"
            );
            assert!(
                pool_holds(case, &fixture, vpc_id, cidr).await,
                "case {case:?}: the pool must report the allocation the managed row claims for \
                 {vpc_id} holding {cidr}"
            );
        }

        // One row per VPC and no range reported twice: the ranges are the ones the creates
        // answered with, each held by its own VPC.
        let ranges: BTreeSet<&str> = created.iter().map(|(_, cidr)| cidr.as_str()).collect();
        assert_eq!(
            ranges.len(),
            created.len(),
            "case {case:?}: each VPC of the row must hold its own range, got {created:?}"
        );
    }
}

/// RULE 2: simultaneous `ModifyIpamResourceCidr` calls on one record each answer, and the record
/// settles in exactly one state.
///
/// Every writer comes back — with the resource CIDR, or refused with a modelled code and no server
/// fault — the scope then reports ONE row for the record, and its state is one of the two the
/// decisions asked for: `ignored` where the last decision was to stop monitoring, and `managed`
/// where it was to monitor, because the resource holds the range its pool handed it whatever IPAM
/// monitors, so the assignment an earlier decision suspended goes back into that pool. Whichever of
/// those the race lands on, the row and the pool's own allocation report agree about it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_monitoring_decisions_each_answer_and_settle_on_one_state() {
    // (case, what each simultaneous writer asks `Monitored` to be)
    let rows: Vec<(&str, Vec<bool>)> = vec![
        ("two writers asking for opposite states", vec![true, false]),
        (
            "two writers asking for opposite states, the other way round",
            vec![false, true],
        ),
        (
            "two writers both switching monitoring off",
            vec![false, false],
        ),
        ("two writers both asking for monitoring", vec![true, true]),
        (
            "three writers, two of them ignoring",
            vec![false, true, false],
        ),
        (
            "six writers alternating",
            vec![true, false, true, false, true, false],
        ),
    ];

    for (case, flags) in rows {
        let fixture = fixture(case).await;
        let (vpc_id, cidr) =
            vpc_out_of_the_pool(case, &fixture, &[param("Ipv4NetmaskLength", "24")]).await;

        let outcomes = write_together(case, &fixture, &vpc_id, &cidr, &flags).await;
        let mut answered = 0_usize;
        for outcome in &outcomes {
            match outcome.status {
                200 => {
                    answered += 1;
                    let state = element(&outcome.body, "managementState");
                    assert!(
                        state
                            .as_deref()
                            .is_some_and(|state| MANAGEMENT_STATES.contains(&state)),
                        "case {case:?}: the writer asking Monitored={} answered a resource CIDR \
                         in no modelled state, got {}",
                        outcome.monitored,
                        outcome.body
                    );
                }
                400 => {
                    let code = error_code(&outcome.body);
                    assert!(
                        !code.is_empty(),
                        "case {case:?}: a refused writer must name its error code, got {}",
                        outcome.body
                    );
                }
                other => panic!(
                    "case {case:?}: the writer asking Monitored={} must answer 200 or 400, got \
                     {other} with {}",
                    outcome.monitored, outcome.body
                ),
            }
        }
        assert!(
            answered > 0,
            "case {case:?}: at least one writer of a record that exists must be served, got \
             {outcomes:?}"
        );

        // The states this set of decisions can leave behind, whatever order they landed in: the
        // record follows the LAST decision applied to it, and every decision here is one of two.
        let settled = settled_state(case, &fixture, &vpc_id).await;
        let expected: BTreeSet<&str> = if flags.iter().all(|monitored| *monitored) {
            BTreeSet::from([IPAM_MANAGEMENT_STATE_MANAGED])
        } else if flags.iter().all(|monitored| !*monitored) {
            BTreeSet::from([IPAM_MANAGEMENT_STATE_IGNORED])
        } else {
            BTreeSet::from([
                IPAM_MANAGEMENT_STATE_IGNORED,
                IPAM_MANAGEMENT_STATE_MANAGED,
            ])
        };
        assert!(
            expected.contains(&settled.as_str()),
            "case {case:?}: the record must settle in one of {expected:?}, got {settled:?}"
        );

        // The row and the operation that owns allocations agree: a pool is reported for the row
        // exactly when the pool reports the allocation, which is what `managed` means.
        let row = the_one_row(case, &fixture, &vpc_id).await;
        let holds = pool_holds(case, &fixture, &vpc_id, &cidr).await;
        assert_eq!(
            row.ipam_pool_id.is_some(),
            holds,
            "case {case:?}: the row and the pool's allocations disagree about {vpc_id} holding \
             {cidr}: row {row:?}, pool holds it: {holds}"
        );
        assert_eq!(
            row.ipam_pool_id.is_some(),
            settled == IPAM_MANAGEMENT_STATE_MANAGED,
            "case {case:?}: a managed row names the pool that hands out its range and no other \
             row does, got {row:?}"
        );
    }
}

/// RULE 3: a `ModifyIpamResourceCidr` that re-asserts the state a record is already in answers
/// that state and leaves it — so a client reconciling to the state it just read stays there.
///
/// The rows drive the record into each state the catalog holds for a monitored resource of a pool's
/// scope, through the decisions that reach it, and then assert the re-assertion twice over: the
/// answer the modification gives, and the report afterwards.
#[tokio::test]
async fn re_asserting_the_state_a_record_stands_in_round_trips() {
    // (case, the monitoring decisions that drive the record there, the state it then stands in)
    let rows: [(&str, &[bool], &str); 5] = [
        (
            "a record nothing has modified",
            &[],
            IPAM_MANAGEMENT_STATE_MANAGED,
        ),
        (
            "a record asked to be monitored",
            &[true],
            IPAM_MANAGEMENT_STATE_MANAGED,
        ),
        (
            "a record asked to be ignored",
            &[false],
            IPAM_MANAGEMENT_STATE_IGNORED,
        ),
        (
            "a record monitored again after being ignored",
            &[false, true],
            IPAM_MANAGEMENT_STATE_MANAGED,
        ),
        (
            "a record ignored again after being monitored",
            &[false, true, false],
            IPAM_MANAGEMENT_STATE_IGNORED,
        ),
    ];

    for (case, decisions, expected) in rows {
        let fixture = fixture(case).await;
        let (vpc_id, cidr) =
            vpc_out_of_the_pool(case, &fixture, &[param("Ipv4NetmaskLength", "24")]).await;
        for &monitored in decisions {
            modify(case, &fixture, &vpc_id, &cidr, monitored).await;
        }

        let before = the_one_row(case, &fixture, &vpc_id).await;
        assert_eq!(
            before.management_state.as_deref(),
            Some(expected),
            "case {case:?}: expected the record to stand in {expected:?} after {decisions:?}, \
             got {before:?}"
        );

        // The monitoring that state already carries: `ignored` is the one state a caller asked
        // IPAM not to monitor, and every other state is a monitored record.
        let re_asserted = expected != IPAM_MANAGEMENT_STATE_IGNORED;
        let answered = modify(case, &fixture, &vpc_id, &cidr, re_asserted).await;
        assert_eq!(
            answered, before,
            "case {case:?}: re-asserting Monitored={re_asserted} must answer the record \
             unchanged, got {answered:?}"
        );
        let after = the_one_row(case, &fixture, &vpc_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: re-asserting Monitored={re_asserted} must leave the record where it \
             was, got {after:?}"
        );
    }
}

/// The other side of RULE 3: an assignment can only come back while the space is still the pool's
/// to give.
///
/// The range of an ignored resource CIDR is free space of the pool — "it will be removed from any
/// pool it has an allocation in" (`ModifyIpamResourceCidr`) — so the pool may hand those addresses
/// to something else. Once it has, monitoring the resource CIDR again cannot assign them twice: the
/// record comes back monitored but in no pool, and the pool keeps reporting the one allocation that
/// does hold the range.
#[tokio::test]
async fn a_range_the_pool_handed_on_does_not_come_back_with_the_monitoring() {
    let case = "the ignored range allocated to something else";
    let fixture = fixture(case).await;
    let (vpc_id, cidr) =
        vpc_out_of_the_pool(case, &fixture, &[param("CidrBlock", "10.222.4.0/24")]).await;

    // Ignored: the pool gives the space back, so the next caller may take it.
    modify(case, &fixture, &vpc_id, &cidr, false).await;
    assert!(
        !pool_holds(case, &fixture, &vpc_id, &cidr).await,
        "case {case:?}: the pool must give {cidr} back when IPAM stops monitoring {vpc_id}"
    );
    let taken = ok(
        case,
        &fixture.router,
        "AllocateIpamPoolCidr",
        &[param("IpamPoolId", &fixture.pool_id), param("Cidr", &cidr)],
    )
    .await;
    assert_eq!(
        element(&taken, "cidr").as_deref(),
        Some(cidr.as_str()),
        "case {case:?}: expected the freed range to be allocatable, got {taken}"
    );

    // Monitored again: the addresses are somebody else's, so the row is monitored in no pool
    // rather than claiming a second assignment of the same range.
    let answered = modify(case, &fixture, &vpc_id, &cidr, true).await;
    assert_eq!(
        (
            answered.management_state.as_deref(),
            answered.ipam_pool_id.as_deref(),
        ),
        (Some(IPAM_MANAGEMENT_STATE_UNMANAGED), None),
        "case {case:?}: a range the pool handed on must not come back with the monitoring, got \
         {answered:?}"
    );
    assert_eq!(
        the_one_row(case, &fixture, &vpc_id).await,
        answered,
        "case {case:?}: the report and the modification must agree about the record"
    );
    assert!(
        !pool_holds(case, &fixture, &vpc_id, &cidr).await,
        "case {case:?}: the pool must report {cidr} as held by the allocation that took it, not \
         by {vpc_id}"
    );
}
