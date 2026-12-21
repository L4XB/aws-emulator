// SPDX-License-Identifier: CC0-1.0

//! What the per-pool read of an IPAM pool's allocations admits — driven over `ec2Query`
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules, each about what this read answers rather than about one request:
//!
//! 1. its filters are read against the allocations the pool HOLDS: a name it does not resolve is
//!    reported as the fault of the name it is, with EC2's dedicated code for an unusable filter,
//!    once there is an allocation to compare it against, while a pool holding none answers the
//!    empty set and a name it does resolve selects by the value the report shows for that
//!    member;
//! 2. a `MaxResults` outside the range its own member publishes is refused in the sentence this
//!    surface states that range with, and each published bound itself is served;
//! 3. every allocation it reports carries the opaque id AWS mints for one — the prefix and a
//!    fixed width of lowercase hexadecimal digits, carrying no ordinal — under both the names a
//!    reported allocation names it with, and the same id on every later read.
//!
//! The rows of each table differ along what the rule generalises over: which filter name is
//! given and how it is spelled, which bound of the published page-size range a value misses and
//! by how much, and how many allocations one pool holds.
//!
//! The suite keeps its own `call`/`ok`/`refused` wrappers over the shared [`super::ec2_query`]
//! harness, which is how every other suite in this crate is arranged.

use std::collections::BTreeSet;

use ec2::state::{
    ADDRESS_FAMILY_IPV4, INVALID_FILTER, INVALID_MAX_RESULTS, IPAM_POOL_ALLOCATION_ID_DIGITS,
    IPAM_POOL_ALLOCATION_ID_PREFIX,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, emulator, error_code, error_message};
use super::wire::{Param, child_text, document, is_hex_id, param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The HTTP status EC2 answers a refused request with.
const REFUSAL_STATUS: u16 = 400;

/// The read this suite drives.
const GET_ALLOCATIONS: &str = "GetIpamPoolAllocations";

/// The write whose records that read reports.
const ALLOCATE: &str = "AllocateIpamPoolCidr";

/// The `(minimum, maximum)` page size this read publishes: the `@range` of
/// `GetIpamPoolAllocationsMaxResults`
/// (`smithy_query(query="operation",operation="GetIpamPoolAllocations")`). Written out here
/// rather than read off the service's own constant, so a change to either bound fails this
/// suite instead of being re-asserted by it.
const PUBLISHED_PAGE_SIZE: (i64, i64) = (1000, 100_000);

/// The sentence this surface refuses a page size outside that range with: fixed text around the
/// two bounds it states. Written out here for the same reason.
fn page_size_sentence() -> String {
    format!(
        "The number of requested max results must be between {minimum} and {maximum}.",
        minimum = PUBLISHED_PAGE_SIZE.0,
        maximum = PUBLISHED_PAGE_SIZE.1,
    )
}

/// The filter names this read does not resolve: the one name EC2's filtering convention would
/// give for a member of the reported shape that this read does not resolve, a name that
/// resembles no member at all, a name a client fed back from text output, a tag filter naming no
/// key, and a name carrying no characters.
const UNRESOLVED_FILTER_NAMES: [&str; 5] = ["resource-type", "not-a-filter", "null", "tag:", ""];

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert that `action` was refused HTTP 400 with `code` and exactly `message`.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} from {action}, got {status} with body \
         {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?}, got {answered_code:?} in {body}"
    );
    let answered_message = error_message(&body);
    assert_eq!(
        answered_message, message,
        "case {case:?}: expected the message {message:?}, got {answered_message:?}"
    );
}

/// One element of a response body, or a panic naming the case and showing the body.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One IPAM pool with `10.0.0.0/16` provisioned to it, which is what gives it space to hand
/// out: the router and the pool id.
async fn pool_with_space(case: &str) -> (MultiServiceRouter, String) {
    let (router, _engine) = emulator();
    let body = ok(case, &router, "CreateIpam", &[]).await;
    let scope_id = member(case, &body, "privateDefaultScopeId");
    let body = ok(
        case,
        &router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", ADDRESS_FAMILY_IPV4),
        ],
    )
    .await;
    let pool_id = member(case, &body, "ipamPoolId");
    ok(
        case,
        &router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", "10.0.0.0/16")],
    )
    .await;
    (router, pool_id)
}

/// Take one `/24` out of the pool and answer the `ipamPoolAllocationId` the service minted.
async fn allocate(case: &str, router: &MultiServiceRouter, pool_id: &str) -> String {
    let body = ok(
        case,
        router,
        ALLOCATE,
        &[param("IpamPoolId", pool_id), param("NetmaskLength", "24")],
    )
    .await;
    member(case, &body, "ipamPoolAllocationId")
}

/// Every allocation the pool holds, as `(ipamPoolAllocationId, allocationId)` pairs — the two
/// names one reported allocation carries its id under.
async fn reported_ids(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
) -> Vec<(String, Option<String>)> {
    let body = ok(
        case,
        router,
        GET_ALLOCATIONS,
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "ipamPoolAllocationId").is_some())
        .map(|node| {
            (
                child_text(node, "ipamPoolAllocationId").unwrap_or_default(),
                child_text(node, "allocationId"),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Rule 1: a filter name is answered against the allocations the pool holds
// ---------------------------------------------------------------------------

/// A `Filters` entry naming a filter this read does not resolve is reported as the fault of the
/// NAME it is — EC2's dedicated code for an unusable filter, with the name the request sent —
/// once the pool holds an allocation to compare it against, while a pool holding none answers
/// the empty set and a name the read does resolve selects by the value the report shows for
/// that member.
///
/// The rows differ along the kind of name: the one name EC2's filtering convention would give
/// for a member of the reported `IpamPoolAllocation` shape that this read does not resolve
/// (`smithy_query(query="shape",shape="IpamPoolAllocation")`), a name that resembles no member
/// at all, a name a client fed back from text output, a tag filter naming no key, an entry
/// carrying no name, and each name the read does resolve.
#[tokio::test]
async fn a_filter_name_is_answered_against_the_allocations_the_pool_holds() {
    let case = "filter names";
    let (router, pool_id) = pool_with_space(case).await;

    // Nothing is allocated out of the pool yet, so there is no allocation to compare a filter
    // against: the read answers the empty set rather than reporting anything about the name.
    for name in UNRESOLVED_FILTER_NAMES {
        let body = ok(
            name,
            &router,
            GET_ALLOCATIONS,
            &[
                param("IpamPoolId", &pool_id),
                param("Filter.1.Name", name),
                param("Filter.1.Value.1", "10.0.0.0/24"),
            ],
        )
        .await;
        assert_eq!(
            element(&body, "ipamPoolAllocationId"),
            None,
            "case {name:?}: a pool holding no allocation answers the empty set, got {body}"
        );
    }

    // Once the pool holds one, the same entry is refused as the unusable filter it is.
    let allocation_id = allocate(case, &router, &pool_id).await;
    for name in UNRESOLVED_FILTER_NAMES {
        refused(
            name,
            &router,
            GET_ALLOCATIONS,
            &[
                param("IpamPoolId", &pool_id),
                param("Filter.1.Name", name),
                param("Filter.1.Value.1", "10.0.0.0/24"),
            ],
            INVALID_FILTER,
            &format!("The filter '{name}' is invalid"),
        )
        .await;
    }

    // One parameter at a time: a request carrying several filters is refused about the first
    // unresolvable name it gave, whatever the filters beside it name.
    refused(
        "an unresolvable name beside a resolved one",
        &router,
        GET_ALLOCATIONS,
        &[
            param("IpamPoolId", &pool_id),
            param("Filter.1.Name", "resource-type"),
            param("Filter.1.Value.1", "custom"),
            param("Filter.2.Name", "cidr"),
            param("Filter.2.Value.1", "10.0.0.0/24"),
        ],
        INVALID_FILTER,
        "The filter 'resource-type' is invalid",
    )
    .await;

    // The refusal is about the name and nothing else: every name this read resolves selects by
    // the value the report shows for that member, so the pool's own allocation comes back.
    for (row, name, value) in [
        ("the range", "cidr", "10.0.0.0/24".to_string()),
        (
            "the allocation's own id",
            "ipam-pool-allocation-id",
            allocation_id.clone(),
        ),
        ("the Region", "resource-region", REGION.to_string()),
        (
            "the account that owns it",
            "resource-owner",
            engine::emulator_account_id().to_string(),
        ),
    ] {
        let body = ok(
            row,
            &router,
            GET_ALLOCATIONS,
            &[
                param("IpamPoolId", &pool_id),
                param("Filter.1.Name", name),
                param("Filter.1.Value.1", &value),
            ],
        )
        .await;
        assert_eq!(
            element(&body, "ipamPoolAllocationId").as_deref(),
            Some(allocation_id.as_str()),
            "case {row:?}: expected the filter {name}={value:?} to select the pool's \
             allocation, got {body}"
        );
    }

    // A value no allocation holds is an empty answer rather than a refusal: the name resolves,
    // the value simply selects nothing.
    let body = ok(
        "a value nothing holds",
        &router,
        GET_ALLOCATIONS,
        &[
            param("IpamPoolId", &pool_id),
            param("Filter.1.Name", "cidr"),
            param("Filter.1.Value.1", "192.0.2.0/24"),
        ],
    )
    .await;
    assert_eq!(
        element(&body, "ipamPoolAllocationId"),
        None,
        "case {case:?}: a filter value nothing matches selects nothing, got {body}"
    );

    // And a read with no filter at all reports the pool's allocation.
    let reported = reported_ids(case, &router, &pool_id).await;
    assert_eq!(
        reported
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec![allocation_id],
        "case {case:?}: expected the read with no filter to report the pool's allocation, got \
         {reported:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: the page size this surface publishes, in its own sentence
// ---------------------------------------------------------------------------

/// A `MaxResults` outside the range this read publishes is refused with EC2's page-size code and
/// the sentence this surface states that range with; each published bound itself is served.
///
/// The rows differ along which bound the value missed and by how much: one below the floor, a
/// value that is no page size at all, one just past the ceiling and one far past it.
#[tokio::test]
async fn a_page_size_outside_the_published_range_is_refused_in_this_surfaces_sentence() {
    let case = "page sizes";
    let (router, pool_id) = pool_with_space(case).await;

    for (row, max_results) in [
        ("one below the floor", PUBLISHED_PAGE_SIZE.0 - 1),
        ("far below the floor", 5),
        ("no page size at all", 0),
        ("one past the ceiling", PUBLISHED_PAGE_SIZE.1 + 1),
        ("far past the ceiling", PUBLISHED_PAGE_SIZE.1 * 10),
    ] {
        refused(
            row,
            &router,
            GET_ALLOCATIONS,
            &[
                param("IpamPoolId", &pool_id),
                param("MaxResults", &max_results.to_string()),
            ],
            INVALID_MAX_RESULTS,
            &page_size_sentence(),
        )
        .await;
    }

    // Each published bound is a page size this read serves, so the refusals above are about the
    // bound rather than about naming a page size at all.
    for bound in [PUBLISHED_PAGE_SIZE.0, PUBLISHED_PAGE_SIZE.1] {
        ok(
            &format!("the published bound {bound}"),
            &router,
            GET_ALLOCATIONS,
            &[
                param("IpamPoolId", &pool_id),
                param("MaxResults", &bound.to_string()),
            ],
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// Rule 3: the opaque id AWS mints for an allocation
// ---------------------------------------------------------------------------

/// Every allocation this read reports carries the opaque id form AWS mints for one, under both
/// names it reports that id with: the prefix, a hyphen and
/// [`IPAM_POOL_ALLOCATION_ID_DIGITS`] lowercase hexadecimal digits that are no ordinal — no two
/// allocations of one pool share an id, and a later read reports the same one.
///
/// The rows are the allocations one pool holds, so the assertion covers an id minted first,
/// one minted after several others, and the ids of a pool holding more than one.
#[tokio::test]
async fn every_reported_allocation_carries_the_opaque_id_aws_mints() {
    let case = "minted allocation ids";
    let (router, pool_id) = pool_with_space(case).await;

    let mut minted: Vec<String> = Vec::new();
    for _ in 0..4 {
        minted.push(allocate(case, &router, &pool_id).await);
    }

    let reported = reported_ids(case, &router, &pool_id).await;
    assert_eq!(
        reported.len(),
        minted.len(),
        "case {case:?}: expected the pool to report every allocation it was given, got \
         {reported:?}"
    );
    for (id, allocation_id) in &reported {
        assert!(
            is_hex_id(
                IPAM_POOL_ALLOCATION_ID_PREFIX,
                id,
                IPAM_POOL_ALLOCATION_ID_DIGITS,
            ),
            "case {case:?}: expected {IPAM_POOL_ALLOCATION_ID_PREFIX}- and \
             {IPAM_POOL_ALLOCATION_ID_DIGITS} lowercase hex digits, got {id:?}"
        );
        assert_eq!(
            allocation_id.as_deref(),
            Some(id.as_str()),
            "case {case:?}: both names of one allocation's id report the same value, got \
             {allocation_id:?} beside {id:?}"
        );
        // An opaque identifier carries no ordinal: an id whose digits are a counter written out
        // as a number is mostly leading zeros, which is what a client validating or storing
        // these ids cannot tell apart from the next id this pool will hand out.
        let suffix = id
            .strip_prefix(IPAM_POOL_ALLOCATION_ID_PREFIX)
            .and_then(|rest| rest.strip_prefix('-'))
            .unwrap_or_default();
        assert!(
            !suffix.starts_with("00000000"),
            "case {case:?}: expected an opaque id rather than a rendered counter, got {id:?}"
        );
    }

    // Unique: the pool hands each allocation its own id.
    let distinct: BTreeSet<&str> = reported.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "case {case:?}: expected one id per allocation, got {reported:?}"
    );
    assert_eq!(
        distinct,
        minted.iter().map(String::as_str).collect::<BTreeSet<&str>>(),
        "case {case:?}: expected the ids the allocations answered, got {reported:?}"
    );

    // Stable: a second read reports the same ids, so a client may store one.
    let again = reported_ids(case, &router, &pool_id).await;
    assert_eq!(
        again, reported,
        "case {case:?}: expected a later read to report the same ids, got {again:?}"
    );
}
