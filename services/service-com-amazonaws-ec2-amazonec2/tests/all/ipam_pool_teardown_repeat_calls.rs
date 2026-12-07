// SPDX-License-Identifier: CC0-1.0

//! The REPEAT calls of a whole IPAM pool teardown, driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rules under test, on a pool that really held space and an allocation out of it:
//!
//! * A call that acts on an IPAM pool resolves its id against the pools the account still
//!   holds, BEFORE it asks what state that pool is in: a pool the clock has carried to its
//!   terminal delete state has been deleted, so a repeat `DeleteIpamPool` naming it is refused
//!   `InvalidIpamPoolId.NotFound` with the sentence EC2 words for an id that names nothing —
//!   never as a conflict with a state there is no longer a pool to be in. The state-conflict
//!   class stays with a pool that still exists, and the live-dependency class
//!   (`DependencyViolation`) with a pool that still holds space.
//! * A release names its allocation by the PAIR `IpamPoolAllocationId` plus `Cidr` inside the
//!   pool `IpamPoolId` names: a pair that matches no live allocation of that pool — the second
//!   release of one allocation among them — is refused `InvalidParameterCombination`, naming
//!   both values as the REQUEST spelled them, rather than as an identifier that is not one.
//!
//! Each test here is one row of the same table, so the rows run beside each other rather than
//! one after another: they differ along the address family the pool hands out, the size of the
//! space provisioned to it, whether the allocation names its range or only a size, and how the
//! repeat release spells the range it names.
//!
//! Nothing here waits for a span of time: every move the clock owes falls due whether or not
//! anybody calls, so each step looks for the CONDITION in a loop until it holds.

use std::time::Duration;

use ec2::state::{
    ADDRESS_FAMILY_IPV4, ADDRESS_FAMILY_IPV6, DEPENDENCY_VIOLATION, DRY_RUN_OPERATION,
    DRY_RUN_OPERATION_MESSAGE, DRY_RUN_OPERATION_STATUS, INVALID_IPAM_POOL_ID_NOT_FOUND,
    INVALID_PARAMETER_COMBINATION, IPAM_POOL_CIDR_STATE_PROVISIONED,
    IPAM_POOL_STATE_CREATE_COMPLETE, IPAM_POOL_STATE_DELETE_COMPLETE,
    IPAM_POOL_STATE_DELETE_IN_PROGRESS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, emulator, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for, and so the locale of every pool it creates.
const REGION: &str = "us-east-1";

/// The HTTP status EC2 answers a refused request with.
const REFUSAL_STATUS: u16 = 400;

/// How long a poll waits for a condition the clock owes: far above the span the service gives a
/// move, so a loaded host still reaches it, and nothing is asserted about how long it took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One call of `action` signed for the Region above, as its HTTP status and XML body.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One `(cidr, state)` pair per range `GetIpamPoolCidrs` reports for the pool.
async fn reported_cidrs(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
) -> Vec<(String, String)> {
    let body = ok(
        case,
        router,
        "GetIpamPoolCidrs",
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    elements(&body, "cidr")
        .into_iter()
        .zip(elements(&body, "state"))
        .collect()
}

/// The state `GetIpamPoolCidrs` reports for the range `cidr` of the pool, or `None` when the
/// pool reports no such range at all.
async fn reported_cidr_state(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    cidr: &str,
) -> Option<String> {
    reported_cidrs(case, router, pool_id)
        .await
        .into_iter()
        .find(|(reported, _)| reported == cidr)
        .map(|(_, state)| state)
}

/// Look until the pool reports `cidr` in `expected` — `None` meaning it reports the range no
/// more — or a generous deadline passes.
async fn poll_until_cidr_state(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    cidr: &str,
    expected: Option<&str>,
) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let reported = reported_cidr_state(case, router, pool_id, cidr).await;
        if reported.as_deref() == expected {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the range {cidr} of {pool_id} to reach {expected:?}, got \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state `DescribeIpamPools` reports for `pool_id` — the read that MATERIALISES a move the
/// clock already owed the pool.
async fn described_state(case: &str, router: &MultiServiceRouter, pool_id: &str) -> Option<String> {
    let body = ok(
        case,
        router,
        "DescribeIpamPools",
        &[param("IpamPoolId.1", pool_id)],
    )
    .await;
    element(&body, "state")
}

/// Look until `DescribeIpamPools` reports the pool in `expected`, or a generous deadline passes.
async fn poll_until_pool_state(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    expected: &str,
) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let reported = described_state(case, router, pool_id).await;
        if reported.as_deref() == Some(expected) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the pool {pool_id} to reach {expected:?}, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids of every allocation `GetIpamPoolAllocations` reports for the pool, sorted.
async fn held_allocation_ids(case: &str, router: &MultiServiceRouter, pool_id: &str) -> Vec<String> {
    let body = ok(
        case,
        router,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    let mut ids = elements(&body, "ipamPoolAllocationId");
    ids.sort();
    ids
}

/// Look until the pool reports no allocation under `allocation_id`, or a generous deadline
/// passes.
async fn poll_until_allocation_absent(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    allocation_id: &str,
) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let held = held_allocation_ids(case, router, pool_id).await;
        if !held.iter().any(|id| id == allocation_id) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the released allocation {allocation_id} to leave the pool, \
             got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The sentence EC2 answers an `(IpamPoolAllocationId, Cidr)` pair that names no allocation
/// with, for the values a request named: written out here rather than taken from the code under
/// test.
fn no_allocation_found(allocation_id: &str, cidr: &str) -> String {
    format!("No allocation found with ID {allocation_id} and CIDR {cidr}.")
}

/// The sentence EC2 answers an `IpamPoolId` that names no pool of the account with, for the id a
/// request named.
fn pool_does_not_exist(pool_id: &str) -> String {
    format!("The ipam-pool ID '{pool_id}' does not exist")
}

/// One row of the teardown table.
struct Teardown {
    /// What makes this row different from the ones beside it.
    case: &'static str,
    /// The `AddressFamily` the pool hands out.
    family: &'static str,
    /// The range provisioned to the pool, which is the space the allocation comes out of.
    space: &'static str,
    /// What the allocation request asks for beyond the pool: the range itself, or only a size.
    allocation: &'static [(&'static str, &'static str)],
    /// How the REPEAT release spells the range it names, when it does not restate the
    /// allocation's own spelling: a range names the block it is part of, so a value with host
    /// bits set still names the allocation's range — and the refusal names it as the request
    /// sent it.
    repeat_cidr: Option<&'static str>,
}

/// An IPv4 pool whose allocation is chosen by the SIZE the request names, the shape the
/// recorded teardown drives.
const IPV4_BY_SIZE: Teardown = Teardown {
    case: "an IPv4 /16 whose allocation is chosen by the size the request names",
    family: ADDRESS_FAMILY_IPV4,
    space: "10.99.0.0/16",
    allocation: &[("NetmaskLength", "28")],
    repeat_cidr: None,
};

/// The same teardown where the request names the RANGE, and the repeat release restates that
/// range through an address inside it.
const IPV4_BY_RANGE: Teardown = Teardown {
    case: "an IPv4 /16 whose allocation names its own range, repeated with host bits set",
    family: ADDRESS_FAMILY_IPV4,
    space: "10.102.0.0/16",
    allocation: &[("Cidr", "10.102.1.0/24")],
    repeat_cidr: Some("10.102.1.37/24"),
};

/// A pool whose WHOLE space goes into one allocation, so the teardown releases a range the size
/// of everything provisioned.
const IPV4_WHOLE_SPACE: Teardown = Teardown {
    case: "an IPv4 /24 allocated whole, so the pool's entire space is assigned",
    family: ADDRESS_FAMILY_IPV4,
    // A documentation range (RFC 5737), as the other suites of this crate spell one.
    space: "192.0.2.0/24",
    allocation: &[("Cidr", "192.0.2.0/24")],
    repeat_cidr: None,
};

/// The same teardown in the other address family a pool may hold — "you must choose either IPv4
/// or IPv6 protocol for a pool" (`CreateIpamPoolRequest$AddressFamily`).
const IPV6_BY_SIZE: Teardown = Teardown {
    case: "an IPv6 /56 whose allocation is chosen by the size the request names",
    family: ADDRESS_FAMILY_IPV6,
    // The IPv6 documentation range (RFC 3849).
    space: "2001:db8::/56",
    allocation: &[("NetmaskLength", "64")],
    repeat_cidr: None,
};

/// Drive one row of the table: build the pool, fill it, tear it down, and hold the two repeat
/// calls to the refusals the rules above give them.
async fn drive_teardown(row: &Teardown) {
    let case = row.case;
    let (router, _engine) = emulator();

    // One IPAM, and a pool in the private default scope it reports — "an IPAM contains two
    // default scopes" (`IpamScope`).
    let ipam = ok(case, &router, "CreateIpam", &[]).await;
    let scope_id = element(&ipam, "privateDefaultScopeId")
        .unwrap_or_else(|| panic!("case {case:?}: the created IPAM reports a private scope: {ipam}"));
    let created = ok(
        case,
        &router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", row.family),
            param("Locale", REGION),
        ],
    )
    .await;
    let pool_id = element(&created, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: the created pool reports an id: {created}"));

    // The space the pool hands out, and the allocation taken out of it.
    ok(
        case,
        &router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", row.space)],
    )
    .await;
    poll_until_cidr_state(
        case,
        &router,
        &pool_id,
        row.space,
        Some(IPAM_POOL_CIDR_STATE_PROVISIONED),
    )
    .await;
    poll_until_pool_state(case, &router, &pool_id, IPAM_POOL_STATE_CREATE_COMPLETE).await;

    let mut allocate_params = vec![param("IpamPoolId", &pool_id)];
    for (name, value) in row.allocation {
        allocate_params.push(param(name, value));
    }
    let allocated = ok(case, &router, "AllocateIpamPoolCidr", &allocate_params).await;
    let allocation_id = element(&allocated, "ipamPoolAllocationId")
        .unwrap_or_else(|| panic!("case {case:?}: the allocation reports an id: {allocated}"));
    let allocation_cidr = element(&allocated, "cidr")
        .unwrap_or_else(|| panic!("case {case:?}: the allocation reports a range: {allocated}"));
    assert_eq!(
        held_allocation_ids(case, &router, &pool_id).await,
        vec![allocation_id.clone()],
        "case {case:?}: expected the pool to report the allocation it just made"
    );

    // A pool that still holds space is a pool that still EXISTS, so the delete is refused for
    // what is inside it — the live-dependency class, not an absent id. The sentence itself is
    // the dependency's own, which this suite does not pin.
    let (status, body) = invoke(
        &router,
        "DeleteIpamPool",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} deleting a pool that still holds space, \
         got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        DEPENDENCY_VIOLATION,
        "case {case:?}: expected {DEPENDENCY_VIOLATION} for a pool that still holds space, got \
         body {body}"
    );
    let reported = described_state(case, &router, &pool_id).await;
    assert_eq!(
        reported.as_deref(),
        Some(IPAM_POOL_STATE_CREATE_COMPLETE),
        "case {case:?}: the refused delete must leave the pool exactly as it was, got {reported:?}"
    );

    // "A check for whether you have the required permissions for the action without actually
    // making the request" (`ReleaseIpamPoolAllocationRequest$DryRun`): the permission outcome,
    // and the allocation still held afterwards.
    let release_params = vec![
        param("IpamPoolId", &pool_id),
        param("IpamPoolAllocationId", &allocation_id),
        param("Cidr", &allocation_cidr),
    ];
    let mut probe = release_params.clone();
    probe.push(param("DryRun", "true"));
    let (status, body) = invoke(&router, "ReleaseIpamPoolAllocation", &probe).await;
    assert_eq!(
        status, DRY_RUN_OPERATION_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_OPERATION_STATUS} from a dry run, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        DRY_RUN_OPERATION,
        "case {case:?}: expected {DRY_RUN_OPERATION} from a dry run, got body {body}"
    );
    assert_eq!(
        error_message(&body),
        DRY_RUN_OPERATION_MESSAGE,
        "case {case:?}: expected the dry-run sentence, got body {body}"
    );
    assert_eq!(
        held_allocation_ids(case, &router, &pool_id).await,
        vec![allocation_id.clone()],
        "case {case:?}: a dry run writes nothing, so the allocation is still held"
    );

    // The release itself: the range goes back and the pool stops reporting the allocation.
    let released = ok(
        case,
        &router,
        "ReleaseIpamPoolAllocation",
        &release_params,
    )
    .await;
    assert_eq!(
        element(&released, "success").as_deref(),
        Some("true"),
        "case {case:?}: expected the release reported successful, got {released}"
    );
    poll_until_allocation_absent(case, &router, &pool_id, &allocation_id).await;

    // THE RULE on a repeated release: the pair the request names matches no live allocation of
    // the pool, which is a parameter COMBINATION that resolves to nothing — named with the two
    // values the request sent, in whichever spelling it sent them.
    let repeat_cidr = row.repeat_cidr.unwrap_or(&allocation_cidr).to_string();
    let (status, body) = invoke(
        &router,
        "ReleaseIpamPoolAllocation",
        &[
            param("IpamPoolId", &pool_id),
            param("IpamPoolAllocationId", &allocation_id),
            param("Cidr", &repeat_cidr),
        ],
    )
    .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} from the second release, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_COMBINATION,
        "case {case:?}: expected {INVALID_PARAMETER_COMBINATION} from the second release, got \
         body {body}"
    );
    let expected = no_allocation_found(&allocation_id, &repeat_cidr);
    let answered = error_message(&body);
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?} from the second release, got {answered:?}"
    );

    // The space goes back to the account, which is the last thing inside the pool.
    ok(
        case,
        &router,
        "DeprovisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", row.space)],
    )
    .await;
    poll_until_cidr_state(case, &router, &pool_id, row.space, None).await;
    poll_until_pool_state(case, &router, &pool_id, IPAM_POOL_STATE_CREATE_COMPLETE).await;

    // An empty pool IS deletable, and the delete reports the transient state the clock owes the
    // terminal one.
    let deleted = ok(
        case,
        &router,
        "DeleteIpamPool",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert_eq!(
        element(&deleted, "state").as_deref(),
        Some(IPAM_POOL_STATE_DELETE_IN_PROGRESS),
        "case {case:?}: expected the delete to answer the pool on its way out, got {deleted}"
    );
    poll_until_pool_state(case, &router, &pool_id, IPAM_POOL_STATE_DELETE_COMPLETE).await;

    // THE RULE on a repeated delete: the deletion has FINISHED, so the id names no pool of the
    // account — refused as absent, in the sentence EC2 words for an id that names nothing,
    // rather than as a conflict with a state there is no pool left to be in.
    let (status, body) = invoke(
        &router,
        "DeleteIpamPool",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} from the second delete, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_IPAM_POOL_ID_NOT_FOUND,
        "case {case:?}: expected {INVALID_IPAM_POOL_ID_NOT_FOUND} from the second delete, got \
         body {body}"
    );
    let expected = pool_does_not_exist(&pool_id);
    let answered = error_message(&body);
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?} from the second delete, got {answered:?}"
    );

    // The same question asked of the release: the POOL is resolved before the pair inside it, so
    // a release naming the deleted pool is refused for the pool rather than for the allocation.
    let (status, body) = invoke(&router, "ReleaseIpamPoolAllocation", &release_params).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} releasing in a deleted pool, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_IPAM_POOL_ID_NOT_FOUND,
        "case {case:?}: expected {INVALID_IPAM_POOL_ID_NOT_FOUND} releasing in a deleted pool, \
         got body {body}"
    );
    assert_eq!(
        error_message(&body),
        expected,
        "case {case:?}: expected the sentence naming the pool id, got body {body}"
    );

    // The record is still READ in its terminal state: the refused repeats changed nothing, and
    // neither restarted the deletion.
    let reported = described_state(case, &router, &pool_id).await;
    assert_eq!(
        reported.as_deref(),
        Some(IPAM_POOL_STATE_DELETE_COMPLETE),
        "case {case:?}: the deleted pool stays in its terminal state, got {reported:?}"
    );
}

#[tokio::test]
async fn a_teardown_of_an_ipv4_pool_allocated_by_size_refuses_both_repeats() {
    drive_teardown(&IPV4_BY_SIZE).await;
}

#[tokio::test]
async fn a_teardown_of_an_ipv4_pool_allocated_by_range_refuses_both_repeats() {
    drive_teardown(&IPV4_BY_RANGE).await;
}

#[tokio::test]
async fn a_teardown_of_a_pool_whose_whole_space_was_allocated_refuses_both_repeats() {
    drive_teardown(&IPV4_WHOLE_SPACE).await;
}

#[tokio::test]
async fn a_teardown_of_an_ipv6_pool_allocated_by_size_refuses_both_repeats() {
    drive_teardown(&IPV6_BY_SIZE).await;
}
