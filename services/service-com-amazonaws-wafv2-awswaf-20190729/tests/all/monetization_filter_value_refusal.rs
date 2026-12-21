// SPDX-License-Identifier: CC0-1.0

//! What a monetization query is refused for giving an ENUM-RESTRICTED filter a value
//! outside its vocabulary, end to end over the wire.
//!
//! Every monetization query — the settlement ledger and the revenue statistics over it —
//! takes the same `Filters` list, and `MonetizationFilter$Name` calls some of its names
//! "enum-restricted (invalid values rejected)": those filters select on a member whose
//! values are a closed vocabulary, so a value outside it selects nothing WAF could answer
//! for.
//!
//! The RULE asserted here: WAF refuses such a query with HTTP 400
//! `WAFInvalidParameterException` carrying the rejected value as `Parameter`, `Field`
//! `SCOPE_VALUE` — a filter is a member of the QUERY WAF namespaces by scope, not one of
//! the resource settings `ParameterExceptionField` otherwise names
//! (`smithy_query(query="shape",shape="ParameterExceptionField")`) — and a `Reason` that
//! names the value, the filter it was given to and the values that filter takes:
//! `Invalid value '<value>' for filter '<Name>'. Allowed: [<the vocabulary>]`. The message
//! is the frame WAF composes from those three members.
//!
//! The suites assert that over a TABLE spanning what the rule generalises over: every
//! enum-restricted filter name with its own vocabulary, values that miss it in each of the
//! ways a caller can (a real value in the wrong case, a value of ANOTHER filter's
//! vocabulary, a token no filter has), a value named beside a correct one in the same
//! filter, and two operations of the family — the refusal is a property of the filter, not
//! of the call. The vocabularies themselves come from the model's own enums, and the last
//! suite pins that a value INSIDE a vocabulary is served.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::{
    BLOCKCHAIN_CHAIN_VALUES, CURRENCY_MODE_VALUES, SETTLEMENT_STATUS_VALUES,
};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    monetization_filter_values, FILTER_CHAIN_NAME, FILTER_CURRENCY_MODE,
    FILTER_HTTP_SOURCE_NAME, FILTER_SETTLEMENT_STATUS, SCOPE_CLOUDFRONT,
};

use crate::parameter_validation::error_message;
use crate::settlement_records::{filter, request, window, with};
use crate::web_acl_lifecycle::Waf;

/// The `ParameterExceptionField` value WAF reports for a member of the query itself
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists `SCOPE_VALUE`).
const FIELD_SCOPE_VALUE: &str = "SCOPE_VALUE";

/// The `HttpSourceName` values this service filters by: the member is a free string in the
/// model and its own documentation lists the vocabulary
/// (`smithy_query(query="doc",shape="MonetizationFilter",member="Name")`).
const HTTP_SOURCE_NAME_VALUES: &[&str] = &[
    "CF",
    "ALB",
    "APIGW",
    "APPRUNNER",
    "COGNITO",
    "VERIFIED_ACCESS",
];

/// The time window every query below asks over: one hour of the suite's fixed base
/// instant, so no case depends on a wall clock.
fn an_hour() -> Value {
    window(0, 3_600)
}

/// A request for each operation of the family carrying `filters`, keyed by the operation
/// it is sent to: the ledger listing and the revenue time series, which take the same
/// `Filters` member through different required members.
fn queries(filters: Value) -> Vec<(&'static str, Value)> {
    vec![
        (
            "ListSettlementRecords",
            with(
                request(SCOPE_CLOUDFRONT, an_hour()),
                json!({ "Filters": [filters.clone()] }),
            ),
        ),
        (
            "GetRevenueStatisticsTimeSeries",
            with(
                request(SCOPE_CLOUDFRONT, an_hour()),
                json!({
                    "StatisticType": "DATE_HISTOGRAM",
                    "Interval": "HOURLY",
                    "Filters": [filters],
                }),
            ),
        ),
    ]
}

/// The `Reason` WAF words a rejected filter value with, spelled out here rather than
/// imported so this suite pins the sentence and not merely its reuse.
fn invalid_value_reason(name: &str, value: &str, allowed: &[&str]) -> String {
    format!(
        "Invalid value '{value}' for filter '{name}'. Allowed: [{}]",
        allowed.join(", ")
    )
}

/// One enum-restricted filter: its name and the vocabulary the model declares for it.
fn restricted_filters() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (FILTER_CURRENCY_MODE, CURRENCY_MODE_VALUES),
        (FILTER_CHAIN_NAME, BLOCKCHAIN_CHAIN_VALUES),
        (FILTER_SETTLEMENT_STATUS, SETTLEMENT_STATUS_VALUES),
        (FILTER_HTTP_SOURCE_NAME, HTTP_SOURCE_NAME_VALUES),
    ]
}

/// The values one filter is given that miss its vocabulary, each in a different way: a real
/// value of that filter written in lower case, a value belonging to ANOTHER filter, and a
/// token no filter has. (The empty value is not among them: `MonetizationFilterValue` is
/// `@length(min 1)`, so the request validator refuses it before any filter is read.)
fn values_outside(allowed: &[&str], other: &str) -> Vec<String> {
    let first = allowed.first().copied().unwrap_or_default();
    vec![
        first.to_ascii_lowercase(),
        other.to_string(),
        "NOT_A_VALUE".to_string(),
    ]
}

/// RULE: a value outside an enum-restricted filter's vocabulary is refused naming the
/// value, the scope field and the sentence listing what that filter takes — for every such
/// filter, every way a value can miss the vocabulary, and every operation of the family.
#[tokio::test]
async fn a_filter_value_outside_its_vocabulary_is_refused_naming_the_filter() {
    let waf = Waf::new();
    for (name, allowed) in restricted_filters() {
        // A value of another enum-restricted filter's vocabulary: well formed, and not
        // this filter's.
        let other = restricted_filters()
            .into_iter()
            .find(|(other, _)| *other != name)
            .and_then(|(_, values)| values.first().copied())
            .unwrap_or_default();
        assert_eq!(
            monetization_filter_values(name),
            Some(allowed),
            "case {name:?}: the filter's vocabulary must be the model's own"
        );
        for value in values_outside(allowed, other) {
            for (operation, body) in queries(filter(name, &[value.as_str()])) {
                let case = format!("{operation}, {name}={value:?}");
                let refused = waf
                    .refused(operation, body, "WAFInvalidParameterException", &case)
                    .await;
                let reason = invalid_value_reason(name, &value, allowed);
                assert_eq!(
                    (
                        refused["Field"].as_str(),
                        refused["Parameter"].as_str(),
                        refused["Reason"].as_str()
                    ),
                    (
                        Some(FIELD_SCOPE_VALUE),
                        Some(value.as_str()),
                        Some(reason.as_str())
                    ),
                    "case {case:?}: the refusal must name the scope field, the rejected \
                     value and the values the filter takes, got {refused}"
                );
                assert_eq!(
                    error_message(&refused),
                    format!(
                        "Error reason: {reason}, field: {FIELD_SCOPE_VALUE}, parameter: {value}"
                    ),
                    "case {case:?}: the refusal must read the way WAF words it, got \
                     {refused}"
                );
            }
        }
    }
}

/// RULE, on the member rather than on the value: a filter carrying a correct value BESIDE a
/// rejected one is still refused, and names the rejected one — a filter selects on every
/// value it lists, so one value outside the vocabulary is a value WAF cannot select on.
#[tokio::test]
async fn one_rejected_value_beside_correct_ones_refuses_the_query() {
    let waf = Waf::new();
    for (name, allowed) in restricted_filters() {
        let good = allowed.first().copied().unwrap_or_default();
        let bad = format!("{}-x", good.to_ascii_lowercase());
        for (operation, body) in queries(filter(name, &[good, bad.as_str()])) {
            let case = format!("{operation}, {name}=[{good}, {bad}]");
            let refused = waf
                .refused(operation, body, "WAFInvalidParameterException", &case)
                .await;
            assert_eq!(
                (refused["Field"].as_str(), refused["Parameter"].as_str()),
                (Some(FIELD_SCOPE_VALUE), Some(bad.as_str())),
                "case {case:?}: the refusal must name the value that is outside the \
                 vocabulary, got {refused}"
            );
            assert_eq!(
                refused["Reason"].as_str(),
                Some(invalid_value_reason(name, &bad, allowed).as_str()),
                "case {case:?}: the refusal must list the values the filter takes, got \
                 {refused}"
            );
        }
    }
}

/// The other side of the rule: every value a vocabulary DOES carry is served, so what is
/// refused above is the value and not the filter.
#[tokio::test]
async fn every_value_a_vocabulary_carries_is_served() {
    let waf = Waf::new();
    for (name, allowed) in restricted_filters() {
        for value in allowed {
            for (operation, body) in queries(filter(name, &[value])) {
                let case = format!("{operation}, {name}={value:?}");
                let (status, answered) = waf.call(operation, body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: a value the vocabulary carries must be served, got \
                     status {status} and body {answered}"
                );
            }
        }
    }
}
