// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE sentence this front door refuses an out-of-window
//! `MaxRecords` with, across the reports whose window the SERVICE enforces (their `MaxRecords`
//! member declares no modelled range, so nothing refuses the value before the handler does).
//!
//! The rule: such a report refuses a `MaxRecords` outside the window ITS OWN member publishes
//! with HTTP 400 and `InvalidParameterValue`, carrying the sentence pair
//! `Invalid value <n> for MaxRecords. Must be between <low> and <high>` — fixed text around
//! the value the REQUEST carried and that member's published bounds, and the pair ENDS at the
//! maximum: no terminating period follows the upper bound. A client that tells a
//! paging-argument refusal from the other causes of `InvalidParameterValue` by matching the
//! text finds exactly that, whichever report it asked.
//!
//! The table spans what the rule generalises over: the reports the window belongs to — cluster,
//! catalogue, parameter and engine-default reports, including the two that publish a window of
//! their OWN rather than the "Minimum 20, maximum 100" the rest share — and, per report, the
//! values on both sides of that window beside each published bound itself and one step inside,
//! which are served. The sibling suite `page_size_refusal_sentence` asserts the same sentence
//! on the one report of this front door whose recorded refusal closes the pair with a period.

use service_com_amazonaws_rds_amazonrdsv19::state::MAX_RECORDS_RANGE;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};

/// The wire error `<Code>` the Query API answers a rejected parameter VALUE with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One report under test: the action, the members it requires beside `MaxRecords`, and the
/// window its own `MaxRecords` member publishes.
struct Report {
    action: &'static str,
    required: &'static [(&'static str, &'static str)],
    low: i32,
    high: i32,
}

/// The reports this rule is asserted over.
///
/// Most publish "Constraints: Minimum 20, maximum 100" on their `MaxRecords`, which is the
/// window this service states once ([`MAX_RECORDS_RANGE`]). Two publish their own, named here
/// from the member's documentation
/// (`smithy_query(query="doc", shape="DescribeServerlessV2PlatformVersionsMessage",
/// member="MaxRecords")` — "Constraints: Minimum 1, maximum 200." — and
/// `…shape="DescribeOrderableDBInstanceOptionsMessage"` — "Constraints: Minimum 20, maximum
/// 1000.").
fn reports() -> Vec<Report> {
    let low = *MAX_RECORDS_RANGE.start();
    let high = *MAX_RECORDS_RANGE.end();
    let shared = |action: &'static str, required: &'static [(&'static str, &'static str)]| Report {
        action,
        required,
        low,
        high,
    };
    vec![
        shared("DescribeDBClusters", &[]),
        shared("DescribeSourceRegions", &[]),
        shared("DescribeDBEngineVersions", &[]),
        shared("DescribeOptionGroupOptions", &[("EngineName", "mysql")]),
        shared(
            "DescribeDBParameters",
            &[("DBParameterGroupName", "default.mysql8.0")],
        ),
        shared(
            "DescribeEngineDefaultParameters",
            &[("DBParameterGroupFamily", "mysql8.0")],
        ),
        shared(
            "DescribeEngineDefaultClusterParameters",
            &[("DBParameterGroupFamily", "aurora-mysql8.0")],
        ),
        Report {
            action: "DescribeServerlessV2PlatformVersions",
            required: &[],
            low: 1,
            high: 200,
        },
        Report {
            action: "DescribeOrderableDBInstanceOptions",
            required: &[("Engine", "mysql")],
            low: 20,
            high: 1000,
        },
    ]
}

/// How this front door words a `MaxRecords` outside the window: fixed text around the value the
/// request sent and the bounds the member publishes, ending AT the maximum.
fn out_of_window_sentence(value: i32, low: i32, high: i32) -> String {
    format!("Invalid value {value} for MaxRecords. Must be between {low} and {high}")
}

/// The query parameters of one call: the report's required members plus `MaxRecords`.
fn params(report: &Report, max_records: i32) -> Vec<(&'static str, String)> {
    let mut params: Vec<(&'static str, String)> = report
        .required
        .iter()
        .map(|(name, value)| (*name, (*value).to_string()))
        .collect();
    params.push(("MaxRecords", max_records.to_string()));
    params
}

/// RULE: a `MaxRecords` outside the window the report's own member publishes is refused with
/// `InvalidParameterValue` and the complete sentence pair, which ends at the maximum.
#[tokio::test]
async fn a_page_size_outside_the_members_window_is_refused_by_one_sentence() {
    let router = emulator();

    for report in reports() {
        // (case, the value sent) — both sides of the published window, and the two values that
        // name no page at all.
        let values: [(&str, i32); 4] = [
            ("one below the published minimum", report.low - 1),
            ("one above the published maximum", report.high + 1),
            ("zero", 0),
            ("a negative page size", -1),
        ];
        for (label, value) in values {
            let case = format!("{} with MaxRecords {label}", report.action);
            let body = expect_error(
                &case,
                call(&router, report.action, &params(&report, value)).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&body, "Message");
            let expected = out_of_window_sentence(value, report.low, report.high);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: a `MaxRecords` INSIDE that window is served, which is what makes the refusals above
/// about the window rather than about the member.
#[tokio::test]
async fn a_page_size_inside_the_members_window_is_served() {
    let router = emulator();

    for report in reports() {
        for (label, value) in [
            ("the published minimum", report.low),
            ("one inside the minimum", report.low + 1),
            ("one inside the maximum", report.high - 1),
            ("the published maximum", report.high),
        ] {
            let case = format!("{} with MaxRecords {label}", report.action);
            expect_ok(
                &case,
                call(&router, report.action, &params(&report, value)).await,
            );
        }
    }
}
