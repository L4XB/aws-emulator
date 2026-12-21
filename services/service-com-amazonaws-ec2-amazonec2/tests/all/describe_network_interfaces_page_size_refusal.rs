// SPDX-License-Identifier: CC0-1.0

//! The refusal `DescribeNetworkInterfaces` answers for a `MaxResults` outside the range it
//! publishes, driven over the wire the service actually speaks (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: a page size outside the range an operation publishes is refused with
//! THAT operation's own EC2 error code and its own sentence — EC2 models no error shapes at
//! all, so the `<Code>` and the sentence are the whole contract a client can branch on — and
//! the sentence this read answers names the member as the MODEL declares it (`MaxResults`),
//! admits the bound itself, and takes the value from the request and the bound from the
//! the member's own `@range`. Both bounds carry EC2's code for a parameter whose value the
//! service cannot use (`InvalidParameterValue`, the code every EC2 parameter refusal uses)
//! rather than this service's own page-size code, as this read's recorded refusals show.
//!
//! Each row is a distinct input along what the rule generalises over: which side of the
//! published range the value fell outside, how far outside it is, and whether the value is a
//! page of none or a negative one. The bounds themselves are SERVED, so every refusal here is
//! about what lies outside the range rather than about naming a page size at all, and the
//! sibling describe with a SMALLER published ceiling is driven beside it so the bound in the
//! sentence is read off each member's own `@range` rather than copied between operations.
//!
//! The sentences are spelled out here as literals rather than imported from `ec2::state`: a
//! suite that read the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for. A page-size refusal is settled from the request
/// alone, so the Region only selects the ec2Query envelope.
const REGION: &str = "eu-central-1";

/// EC2's code for a request member carrying a value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's own code for a page size an operation will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// The range `DescribeNetworkInterfaces` publishes for its page size:
/// `DescribeNetworkInterfacesMaxResults` carries `@range {min: 5, max: 1000}`
/// (`smithy_query(query="operation",operation="DescribeNetworkInterfaces")`).
const PUBLISHED_RANGE: (i64, i64) = (5, 1000);

/// The ceiling the Reachability Analyzer path describe publishes — `NetworkInsightsMaxResults`,
/// `@range {min: 1, max: 100}`
/// (`smithy_query(query="operation",operation="DescribeNetworkInsightsPaths"`) — the sibling row
/// that proves the bound in a sentence is read off the member rather than copied.
const NETWORK_INSIGHTS_CEILING: i64 = 100;

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Assert that `action` refuses `page_size` with HTTP 400, exactly `code` and exactly
/// `message`.
async fn assert_page_size_refusal(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    page_size: &str,
    code: &str,
    message: &str,
) {
    let (status, body) = op(router, action, &[param("MaxResults", page_size)]).await;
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

/// How this read states a page size outside its published range: the value in SPACED
/// parentheses, the member as the model declares it, and the bound ADMITTED.
fn sentence(value: &str, comparison: &str, bound: i64) -> String {
    format!(
        "Value ( {value} ) for parameter MaxResults is invalid. Expecting a value {comparison} \
         than or equal to {bound}."
    )
}

/// RULE: `DescribeNetworkInterfaces` refuses a page size outside the range it publishes with
/// EC2's parameter-value code on either bound, in the sentence that names the member as the
/// model declares it and the bound off that member's own `@range`.
#[tokio::test]
async fn a_page_size_outside_the_published_range_carries_this_reads_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();
    let (floor, ceiling) = PUBLISHED_RANGE;

    // Above the ceiling: one past it, far past it, and a value an i32 still carries — each the
    // same class and the same sentence, with the value as the request sent it.
    for (case, value) in [
        ("one past the published ceiling", (ceiling + 1).to_string()),
        ("far past the published ceiling", (ceiling * 7).to_string()),
        ("the largest page an i32 can ask for", i32::MAX.to_string()),
    ] {
        assert_page_size_refusal(
            case,
            &router,
            "DescribeNetworkInterfaces",
            &value,
            INVALID_PARAMETER_VALUE,
            &sentence(&value, "smaller", ceiling),
        )
        .await;
    }

    // Below the floor: one short of it, a page of one, a page of none and a negative page —
    // the same class, in the same sentence against the other bound.
    for (case, value) in [
        ("one short of the published floor", (floor - 1).to_string()),
        ("a page of one", "1".to_string()),
        ("a page of none", "0".to_string()),
        ("a negative page", "-1".to_string()),
    ] {
        assert_page_size_refusal(
            case,
            &router,
            "DescribeNetworkInterfaces",
            &value,
            INVALID_PARAMETER_VALUE,
            &sentence(&value, "greater", floor),
        )
        .await;
    }

    // Each published bound itself is SERVED, so the refusals above are about what lies outside
    // the range rather than about naming a page size at all.
    for (case, value) in [
        ("the published floor", floor),
        ("one inside the published range", (floor + ceiling) / 2),
        ("the published ceiling", ceiling),
    ] {
        let (status, body) = op(
            &router,
            "DescribeNetworkInterfaces",
            &[param("MaxResults", &value.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published page size must be served, got {status} with body {body}"
        );
    }
}

/// RULE: the bound a page-size sentence states is the one the ASKED-FOR operation's member
/// publishes, so a read with a smaller ceiling states its own — the rule is about the published
/// range, not about the number 1000.
#[tokio::test]
async fn the_bound_a_page_size_refusal_states_is_the_asked_operations_own() {
    let (router, _engine) = super::ec2_query::emulator();
    let (_floor, ceiling) = PUBLISHED_RANGE;

    // One value, two operations: each refusal names the ceiling its own `MaxResults` publishes.
    let value = (NETWORK_INSIGHTS_CEILING + 1).to_string();
    assert_page_size_refusal(
        "past the Reachability Analyzer ceiling",
        &router,
        "DescribeNetworkInsightsPaths",
        &value,
        INVALID_MAX_RESULTS,
        &format!("MaxResults must be between 1 and {NETWORK_INSIGHTS_CEILING}"),
    )
    .await;
    let (status, body) = op(
        &router,
        "DescribeNetworkInterfaces",
        &[param("MaxResults", &value)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the same value is INSIDE the interface read's own range, so it must be served, got \
         {status} with body {body}"
    );
    assert!(
        ceiling > NETWORK_INSIGHTS_CEILING,
        "the two operations must publish different ceilings for this row to say anything"
    );
}
