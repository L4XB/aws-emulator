// SPDX-License-Identifier: CC0-1.0

//! What a paged EC2 read answers when the request is wrong about its PAGE SIZE, about the
//! RESOURCE it names, or about a filter entry that names no filter — driven over the wire the
//! service speaks (`ec2Query`, README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules, each about a class of refusal rather than about one request:
//!
//! 1. a `MaxResults` outside the range an operation publishes is refused with THAT operation's
//!    own EC2 error code and its own sentence, carrying the value the request sent and the bound
//!    the member's `@range` publishes — EC2 models no error shapes at all, so the `<Code>` and
//!    the sentence are the whole contract a client branches on, and neither is uniform across
//!    the paged reads, and a page size given BESIDE an explicit id selection is refused as the
//!    pair it is;
//! 2. a read whose refusals resolve the resource the call is OF before the page size it was
//!    asked for answers the resource's own refusal for a request that is wrong about both, so a
//!    caller that fixes the page size is not met by a second, different refusal;
//! 3. a `Filters` entry that gives no `Name` at all is refused naming the absent name the way
//!    EC2 names it, so an operator can see WHICH entry was rejected.
//!
//! Each table row is a distinct input along what its rule generalises over — which operation
//! answers, which bound the value missed and by how much, whether the resource resolves, and
//! which member the request left out — and each rule's counter-row holds the rest of the
//! behaviour in place: every published bound is a page size the read SERVES, a resource that
//! does resolve leaves the page-size refusal standing, and a filter entry that names a
//! documented filter is served.
//!
//! The codes and sentences are spelled out here as literals rather than read from `ec2::state`:
//! a suite that imported the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// EC2's code for a request member whose value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's own code for a page size an operation will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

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

/// Assert that `action` refused `params` with HTTP 400, `code` and exactly `message`.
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
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?} from {action}, got {answered_code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?} from {action}, got {answered:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 1: the page size an operation publishes, in that operation's own words
// ---------------------------------------------------------------------------

/// One paged read's published range and the refusal it answers outside it.
struct Surface {
    /// The ec2Query action.
    action: &'static str,
    /// The smallest and the largest page its `MaxResults` member publishes — the member's own
    /// `@range`, from `smithy_query(query="operation",operation=<action>)`.
    published: (i64, i64),
    /// The code it answers a page size BELOW that range with.
    below_code: &'static str,
    /// The code it answers one ABOVE it with.
    above_code: &'static str,
    /// How its sentence spells the member.
    parameter: &'static str,
}

/// The sentence a page size outside the published range earns: the value as sent, the member as
/// that surface spells it, and the bound the value had to stay inside.
fn page_size_sentence(parameter: &str, value: i64, comparison: &str, bound: i64) -> String {
    format!(
        "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value {comparison} \
         than or equal to {bound}."
    )
}

/// RULE 1: a `MaxResults` outside the range a read publishes carries THAT read's own code and
/// its own sentence, and every published bound itself is served.
///
/// The rows differ along which operation answers, which bound of its own published range the
/// value missed, by how much, and how the sentence spells the member — including the read whose
/// floor refusal carries EC2's own page-size code, which is what shows the code is a fact of the
/// operation rather than of the value.
#[tokio::test]
async fn a_page_size_outside_the_published_range_carries_that_reads_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();

    let surfaces = [
        // `DescribeVpcsMaxResults` publishes 5..1000, and this read is recorded answering the
        // code EC2 gives for a parameter value it cannot use, naming the member as the model
        // declares it.
        Surface {
            action: "DescribeVpcs",
            published: (5, 1_000),
            below_code: INVALID_PARAMETER_VALUE,
            above_code: INVALID_PARAMETER_VALUE,
            parameter: "MaxResults",
        },
        // `DescribeRouteTablesMaxResults` publishes 5..100 — a different ceiling under the same
        // code and the same spelling, so the bound in the sentence is this read's own.
        Surface {
            action: "DescribeRouteTables",
            published: (5, 100),
            below_code: INVALID_PARAMETER_VALUE,
            above_code: INVALID_PARAMETER_VALUE,
            parameter: "MaxResults",
        },
        // `DescribeSecurityGroupRulesMaxResults` publishes 5..1000 under that same code, with
        // the member spelled the way the wire spells it.
        Surface {
            action: "DescribeSecurityGroupRules",
            published: (5, 1_000),
            below_code: INVALID_PARAMETER_VALUE,
            above_code: INVALID_PARAMETER_VALUE,
            parameter: "maxResults",
        },
        // The control: a paged read whose own floor refusal is EC2's dedicated page-size code,
        // in the sentence every read whose wording is not recorded answers.
        Surface {
            action: "DescribeTransitGatewayAttachments",
            published: (5, 1_000),
            below_code: INVALID_MAX_RESULTS,
            above_code: INVALID_MAX_RESULTS,
            parameter: "maxResults",
        },
    ];

    for surface in surfaces {
        let (floor, ceiling) = surface.published;
        // Below the floor: one page below it, and the smallest page size there is — both
        // positive, so each is a page this read will not page with rather than no page size at
        // all.
        for value in [floor - 1, 1] {
            refused(
                &format!("{} asked for a page of {value}", surface.action),
                &router,
                surface.action,
                &[param("MaxResults", &value.to_string())],
                surface.below_code,
                &page_size_sentence(surface.parameter, value, "greater", floor),
            )
            .await;
        }

        // Above the ceiling: one page past it and far past it.
        for value in [ceiling + 1, ceiling * 10] {
            refused(
                &format!("{} asked for a page of {value}", surface.action),
                &router,
                surface.action,
                &[param("MaxResults", &value.to_string())],
                surface.above_code,
                &page_size_sentence(surface.parameter, value, "smaller", ceiling),
            )
            .await;
        }

        // Each published bound IS a page this read serves, so the refusals above are about the
        // bounds rather than about naming a page size at all.
        for bound in [floor, ceiling] {
            ok(
                &format!("{} asked for its published bound {bound}", surface.action),
                &router,
                surface.action,
                &[param("MaxResults", &bound.to_string())],
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 1b: a page size beside an explicit id selection
// ---------------------------------------------------------------------------

/// RULE 1b: a page size and an explicit id selection cannot be given together — a request that
/// NAMES the resources it wants is not walking the account's resources — so EC2 refuses the pair
/// rather than paging a fixed set.
///
/// The rows are the paged describes of the VPC plane that take both members, each named with its
/// own id member; the counter-rows hold the rest in place: either member ALONE is served, so the
/// refusal is about the pair rather than about either parameter.
#[tokio::test]
async fn a_page_size_beside_an_explicit_id_selection_is_refused_as_the_pair_it_is() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the read, the id member as the wire spells it, an id of that kind, the member name the
    // refusal states)
    for (action, id_field, id, selection) in [
        ("DescribeVpcs", "VpcId.1", "vpc-00000000000000000", "VpcIds"),
        (
            "DescribeRouteTables",
            "RouteTableId.1",
            "rtb-00000000000000000",
            "RouteTableIds",
        ),
        (
            "DescribeSubnets",
            "SubnetId.1",
            "subnet-00000000000000000",
            "SubnetIds",
        ),
    ] {
        refused(
            &format!("{action} asked for a page of a named selection"),
            &router,
            action,
            &[param(id_field, id), param("MaxResults", "5")],
            "InvalidParameterCombination",
            &format!("The parameter {selection} cannot be used with the parameter MaxResults"),
        )
        .await;

        // A page size ALONE is served: the refusal above is about the pair.
        ok(
            &format!("{action} asked for a page of the account's resources"),
            &router,
            action,
            &[param("MaxResults", "5")],
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the resource a read is OF is resolved before its page size
// ---------------------------------------------------------------------------

/// The read whose recorded refusals resolve the pool before the page size.
const GET_ALLOCATIONS: &str = "GetIpamPoolAllocations";

/// The `(minimum, maximum)` page size that read publishes: the `@range` of
/// `GetIpamPoolAllocationsMaxResults`
/// (`smithy_query(query="operation",operation="GetIpamPoolAllocations")`).
const ALLOCATIONS_PAGE_SIZE: (i64, i64) = (1_000, 100_000);

/// A well-formed IPAM pool id this account holds no pool under — the prefix and seventeen
/// hexadecimal digits, the form EC2 mints.
const ABSENT_POOL: &str = "ipam-pool-0123456789abcdef0";

/// One IPAM pool of the account, with `10.0.0.0/16` provisioned to it.
async fn a_pool(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(case, router, "CreateIpam", &[]).await;
    let scope_id = super::ec2_query::element(&body, "privateDefaultScopeId")
        .unwrap_or_else(|| panic!("case {case:?}: no <privateDefaultScopeId> in {body}"));
    let body = ok(
        case,
        router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", "ipv4"),
        ],
    )
    .await;
    let pool_id = super::ec2_query::element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: no <ipamPoolId> in {body}"));
    ok(
        case,
        router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", "10.0.0.0/16")],
    )
    .await;
    pool_id
}

/// RULE 2: the read of an IPAM pool's allocations resolves the pool it is OF before it answers
/// for the page size it was asked for — whatever the page size is, and whether the id is no pool
/// id at all or one the account holds no pool under.
///
/// The rows differ along which fault the request carries beside the unresolvable pool (a page
/// size below the published floor, one above the ceiling, none at all) and along how the id
/// fails to resolve. The last two rows hold the rest of the behaviour in place: a pool that DOES
/// resolve leaves the page-size refusal standing in this surface's own sentence, and a page size
/// it serves is served.
#[tokio::test]
async fn the_allocations_read_resolves_its_pool_before_the_page_size_it_was_asked_for() {
    let case = "pool before page size";
    let (router, _engine) = super::ec2_query::emulator();
    let pool_id = a_pool(case, &router).await;

    let not_found = format!("The ipam-pool ID '{ABSENT_POOL}' does not exist");
    // (case, the id the request names, the page size beside it, the code, the sentence)
    let rows: Vec<(&str, &str, Option<i64>, &str, String)> = vec![
        (
            "an absent pool with a page size below the published floor",
            ABSENT_POOL,
            Some(5),
            "InvalidIpamPoolId.NotFound",
            not_found.clone(),
        ),
        (
            "an absent pool with a page size above the published ceiling",
            ABSENT_POOL,
            Some(ALLOCATIONS_PAGE_SIZE.1 + 1),
            "InvalidIpamPoolId.NotFound",
            not_found.clone(),
        ),
        (
            "an absent pool with no page size at all",
            ABSENT_POOL,
            None,
            "InvalidIpamPoolId.NotFound",
            not_found.clone(),
        ),
        (
            "a value that is no pool id at all, with a page size below the floor",
            "not-a-pool",
            Some(5),
            "InvalidIpamPoolId.Malformed",
            "Invalid id: \"not-a-pool\"".to_string(),
        ),
        (
            "a pool the account holds, with a page size below the floor",
            &pool_id,
            Some(5),
            INVALID_MAX_RESULTS,
            format!(
                "The number of requested max results must be between {} and {}.",
                ALLOCATIONS_PAGE_SIZE.0, ALLOCATIONS_PAGE_SIZE.1
            ),
        ),
    ];

    for (row, named, max_results, code, message) in rows {
        let mut params = vec![param("IpamPoolId", named)];
        if let Some(max_results) = max_results {
            params.push(param("MaxResults", &max_results.to_string()));
        }
        refused(row, &router, GET_ALLOCATIONS, &params, code, &message).await;
    }

    // And a pool it resolves, asked for a page size it serves, is served: the refusals above
    // are about the pool and the bound rather than about asking for allocations at all.
    ok(
        "a pool the account holds, with a page size it serves",
        &router,
        GET_ALLOCATIONS,
        &[
            param("IpamPoolId", &pool_id),
            param("MaxResults", &ALLOCATIONS_PAGE_SIZE.0.to_string()),
        ],
    )
    .await;
}

// ---------------------------------------------------------------------------
// Rule 3: a filter entry that names no filter
// ---------------------------------------------------------------------------

/// RULE 3: a `Filters` entry that gives no `Name` at all — the request a caller sends by writing
/// a filter's values and forgetting its name — is refused naming the absent name as EC2 names it,
/// rather than quoting nothing at all; a `Name` the request DID carry is quoted as it stands.
///
/// The rows differ along which read answers, and the counter-rows hold the rest in place: the
/// same read quotes an empty name literally, and serves an entry that names a filter it
/// documents, so the refusal is about the name the request did not give.
#[tokio::test]
async fn a_filter_entry_that_gives_no_name_is_refused_naming_the_absent_name() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the read, a filter name it documents, a value that name takes)
    for (action, documented, value) in [
        ("DescribeVpcs", "state", "available"),
        ("DescribeRouteTables", "route-table-id", "rtb-00000000000000000"),
        ("DescribeSecurityGroupRules", "security-group-rule-id", "sgr-00000000000000000"),
        // The control: a read that already named an absent filter this way, so the rule is one
        // of the service rather than of the reads changed for it.
        ("DescribeInstances", "instance-state-name", "running"),
    ] {
        // (what the entry carries, the name the refusal quotes): the member left out of the
        // request names no filter, while a member the request wrote is quoted as it stands.
        for (row, params, quoted) in [
            (
                "a filter entry carrying no name",
                vec![param("Filter.1.Value.1", value)],
                "null",
            ),
            (
                "a filter entry whose name carries no characters",
                vec![
                    param("Filter.1.Name", ""),
                    param("Filter.1.Value.1", value),
                ],
                "",
            ),
        ] {
            refused(
                &format!("{action} with {row}"),
                &router,
                action,
                &params,
                INVALID_PARAMETER_VALUE,
                &format!("The filter '{quoted}' is invalid"),
            )
            .await;
        }

        // The same entry WITH a name the read documents is served, so the refusals above are
        // about the name the request did not give.
        ok(
            &format!("{action} with a filter entry naming {documented}"),
            &router,
            action,
            &[
                param("Filter.1.Name", documented),
                param("Filter.1.Value.1", value),
            ],
        )
        .await;
    }
}
