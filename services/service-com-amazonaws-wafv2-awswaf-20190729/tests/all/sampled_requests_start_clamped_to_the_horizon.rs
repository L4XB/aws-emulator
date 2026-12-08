// SPDX-License-Identifier: CC0-1.0

//! Which end of a `GetSampledRequests` `TimeWindow` decides whether WAF serves it, end to
//! end over the wire through the same router the emulator serves from.
//!
//! RULE: the window's END alone decides the refusal — a window whose end is not strictly
//! after the far edge of the three-hour sampling horizon has aged wholly out of it, so it
//! can hold no sample and there is nothing left to narrow, and that one is refused (HTTP
//! 400 `WAFInvalidParameterException`, recorded behaviour). A window that still ends inside
//! the horizon is served over the range WAF narrowed it to: the reported start is the
//! requested start raised to the far edge when it reaches back past it ("if you specify a
//! start time that's earlier than three hours ago, WAF sets it to three hours ago",
//! `GetSampledRequests$TimeWindow`) and carried back to the call instant when it is later
//! than that, so the reported start is never earlier than the requested one.
//!
//! The first table holds the START fixed far outside the horizon and walks only the END
//! across its far edge, so each row differs in the one value the refusal keys off. The
//! second holds the END at the call instant and walks the START from a week back to the
//! future, so each row differs in the one value the narrowing keys off. The third drives
//! real traffic through the data plane and reads it back over a narrowed window, so the
//! narrowed range is the range the sample is really drawn over.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};

use crate::web_acl_lifecycle::{
    base64_of, create_web_acl, rule, sqli_statement, visibility, Waf, TEST_REGION,
};

/// How far back a sampling window reaches, in seconds: "you can specify any time range in
/// the previous three hours", from the `TimeWindow` member's own doc. Written out here
/// rather than imported, so this suite does not restate the code under test.
const SAMPLING_HORIZON_SECS: f64 = 3.0 * 60.0 * 60.0;

/// The whole message WAF refuses a window that has aged out of that horizon with — recorded
/// behaviour, written out here so the assertion does not agree with a constant that is
/// wrong.
const OUTSIDE_HORIZON_MESSAGE: &str =
    "Start time and end time must be strictly after current time - 3 hours";

/// The error code that refusal carries: `WAFInvalidParameterException` (HTTP 400).
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// How far the clock this suite reads may differ from the clock the handler read: both are
/// the system clock, so the difference is the time the call took. Generous enough that a
/// loaded machine does not fail a row, and far smaller than any offset that decides one.
const CLOCK_SLACK_SECS: f64 = 60.0;

/// The dimension every sample below is asked for.
const RULE_METRIC: &str = "clamped-start-rule";

/// The header the counting rule in the third test matches on, and the value it matches.
const MARKER_HEADER: &str = "x-clamped-start";
const MARKER_VALUE: &str = "sample-me";

/// Seconds since the Unix epoch, truncated to a whole second so every offset is exactly
/// representable on the wire.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs() as f64
}

/// The `GetSampledRequests` request for `arn` over the window `[start, end]`.
fn request(arn: &str, start: f64, end: f64) -> Value {
    json!({
        "WebAclArn": arn,
        "RuleMetricName": RULE_METRIC,
        "Scope": "REGIONAL",
        "TimeWindow": { "StartTime": start, "EndTime": end },
        "MaxItems": 100,
    })
}

/// One end of the reported window, in seconds since the epoch.
fn reported(body: &Value, member: &str, case: &str) -> f64 {
    body["TimeWindow"][member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: TimeWindow.{member} must be an epoch-seconds number, got {body}")
    })
}

/// RULE: with the START fixed a day before the call — far outside the horizon — the END
/// alone decides whether the window is refused or narrowed and served.
#[tokio::test]
async fn the_end_alone_decides_whether_a_window_reaching_back_too_far_is_refused() {
    // Each row walks only the END, from a day before the call instant up to the future.
    // `served` is the rule: the end must be strictly after the far edge of the horizon.
    let rows: &[(&str, f64, bool)] = &[
        ("an end a day before the call", -86_400.0, false),
        (
            "an end an hour before the far edge",
            -(SAMPLING_HORIZON_SECS + 3600.0),
            false,
        ),
        (
            "an end a minute before the far edge",
            -(SAMPLING_HORIZON_SECS + 60.0),
            false,
        ),
        ("an end exactly at the far edge", -SAMPLING_HORIZON_SECS, false),
        (
            "an end a minute after the far edge",
            -(SAMPLING_HORIZON_SECS - 60.0),
            true,
        ),
        (
            "an end halfway through the horizon",
            -(SAMPLING_HORIZON_SECS / 2.0),
            true,
        ),
        ("an end a minute before the call", -60.0, true),
        ("an end at the call instant", 0.0, true),
        ("an end ten minutes after the call", 600.0, true),
    ];

    let waf = Waf::new();
    let (_id, arn, _lock) = create_web_acl(
        &waf,
        "REGIONAL",
        "clamped-start-end-decides",
        json!([rule(RULE_METRIC, sqli_statement())]),
    )
    .await;

    for (case, end_offset, served) in rows {
        let base = now_secs();
        // The one value every row shares: a start a day back, which no row is refused for.
        let requested_start = base - 86_400.0;
        let (status, body) = waf
            .call(
                "GetSampledRequests",
                request(&arn, requested_start, base + end_offset),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: an end inside the horizon must be served however far back \
                 the start reaches, got {status} with {body}"
            );
            let start = reported(&body, "StartTime", case);
            let far_edge = base - SAMPLING_HORIZON_SECS;
            assert!(
                start >= requested_start && (start - far_edge).abs() <= CLOCK_SLACK_SECS,
                "case {case:?}: expected the start raised to the far edge (~{far_edge}), \
                 got {start}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: an end that is not strictly after the far edge must be refused, \
             got {status} with {body}"
        );
        let error_type = body["__type"].as_str().unwrap_or_default();
        assert!(
            error_type.ends_with(INVALID_PARAMETER),
            "case {case:?}: expected {INVALID_PARAMETER}, got {error_type:?} in {body}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(OUTSIDE_HORIZON_MESSAGE),
            "case {case:?}: expected the message {OUTSIDE_HORIZON_MESSAGE:?}, got {body}"
        );
    }
}

/// RULE: with the END at the call instant, the reported start is the requested start raised
/// to the far edge of the horizon when it reaches back past it, reported as asked when it
/// lies inside, and carried back to the call instant when it is later than that — never
/// earlier than the requested start.
#[tokio::test]
async fn the_reported_start_is_the_requested_one_raised_into_the_horizon() {
    /// Where a row's reported start must land.
    #[derive(Debug, Clone, Copy)]
    enum Start {
        /// Raised to the far edge of the horizon.
        AtTheFarEdge,
        /// Reported exactly as requested.
        AsRequested,
        /// Carried back to the call instant.
        AtTheCallInstant,
    }

    // Each row walks only the START, from a week back to the future.
    let rows: &[(&str, f64, Start)] = &[
        ("a start a week back", -(7.0 * 86_400.0), Start::AtTheFarEdge),
        ("a start ten hours back", -(10.0 * 3600.0), Start::AtTheFarEdge),
        (
            "a start an hour before the far edge",
            -(SAMPLING_HORIZON_SECS + 3600.0),
            Start::AtTheFarEdge,
        ),
        (
            "a start a minute before the far edge",
            -(SAMPLING_HORIZON_SECS + 60.0),
            Start::AtTheFarEdge,
        ),
        (
            "a start exactly at the far edge",
            -SAMPLING_HORIZON_SECS,
            Start::AtTheFarEdge,
        ),
        (
            "a start a minute inside the far edge",
            -(SAMPLING_HORIZON_SECS - 60.0),
            Start::AsRequested,
        ),
        (
            "a start halfway through the horizon",
            -(SAMPLING_HORIZON_SECS / 2.0),
            Start::AsRequested,
        ),
        ("a start ten minutes back", -600.0, Start::AsRequested),
        (
            "a start ten minutes after the call",
            600.0,
            Start::AtTheCallInstant,
        ),
    ];

    let waf = Waf::new();
    let (_id, arn, _lock) = create_web_acl(
        &waf,
        "REGIONAL",
        "clamped-start-walk",
        json!([rule(RULE_METRIC, sqli_statement())]),
    )
    .await;

    for (case, start_offset, expected) in rows {
        let base = now_secs();
        let requested_start = base + start_offset;
        let body = waf
            .ok("GetSampledRequests", request(&arn, requested_start, base))
            .await;
        let start = reported(&body, "StartTime", case);
        let end = reported(&body, "EndTime", case);
        match expected {
            Start::AtTheFarEdge => {
                let far_edge = base - SAMPLING_HORIZON_SECS;
                assert!(
                    (start - far_edge).abs() <= CLOCK_SLACK_SECS,
                    "case {case:?}: expected the start raised to the far edge of the \
                     horizon (~{far_edge}), got {start}"
                );
            }
            Start::AsRequested => assert_eq!(
                start, requested_start,
                "case {case:?}: expected the start reported as requested \
                 ({requested_start}), got {start}"
            ),
            Start::AtTheCallInstant => assert!(
                (start - base).abs() <= CLOCK_SLACK_SECS,
                "case {case:?}: expected a start later than the call instant carried back \
                 to it (~{base}), got {start}"
            ),
        }
        // The invariant every row shares: the narrowing only ever moves the start
        // FORWARD, into the range WAF holds samples for, and the pair stays a range.
        assert!(
            start >= requested_start.min(base) && start <= base + CLOCK_SLACK_SECS,
            "case {case:?}: expected the reported start in [{requested_start}, the call \
             instant ({base})], got {start}"
        );
        assert!(
            end >= start && end <= base + CLOCK_SLACK_SECS,
            "case {case:?}: expected the reported end in [{start}, the call instant \
             ({base})], got {end}"
        );
    }
}

/// A stub protected resource: an API Gateway REST API stage, one of the resource forms
/// `AssociateWebACLRequest$ResourceArn` documents.
fn stage_arn() -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/c1a7fed5/stages/prod")
}

/// One request as the edge inspects it, carrying the marker the counting rule matches.
fn marked_request() -> InspectedRequest {
    InspectedRequest {
        method: "GET".to_string(),
        uri_path: "/prod/orders".to_string(),
        query_string: String::new(),
        headers: vec![
            ("user-agent".to_string(), "clamped-start".to_string()),
            (MARKER_HEADER.to_string(), MARKER_VALUE.to_string()),
        ],
        body: Vec::new(),
        client_ip: "198.51.100.11".to_string(),
    }
}

/// RULE, over real samples: a window whose start reaches back past the far edge is sampled
/// over the narrowed range, so the requests the data plane recorded inside the horizon are
/// the ones reported.
#[tokio::test]
async fn a_narrowed_window_samples_the_traffic_the_horizon_still_holds() {
    let (waf, shared) = Waf::sharing_engine();
    let resource = stage_arn();
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": "clamped-start-samples",
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("clamped-start-samples"),
                "Rules": [{
                    "Name": RULE_METRIC,
                    "Priority": 0,
                    "Statement": {
                        "ByteMatchStatement": {
                            "SearchString": base64_of(MARKER_VALUE),
                            "FieldToMatch": { "SingleHeader": { "Name": MARKER_HEADER } },
                            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                            "PositionalConstraint": "EXACTLY",
                        }
                    },
                    "Action": { "Count": {} },
                    "VisibilityConfig": visibility(RULE_METRIC),
                }],
            }),
        )
        .await;
    let arn = created["Summary"]["ARN"]
        .as_str()
        .expect("Summary.ARN")
        .to_string();
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": arn, "ResourceArn": &resource }),
    )
    .await;

    let driven = 3;
    for request_number in 1..=driven {
        let decision = edge::decide(&*shared, &resource, &marked_request()).unwrap_or_else(|| {
            panic!("request {request_number}: the associated web ACL must decide it")
        });
        assert!(
            decision.action.is_allow(),
            "request {request_number}: a counted match must not stop the request, got the \
             action {:?}",
            decision.action
        );
    }

    // The window a dashboard pins once and re-polls: a start far outside the horizon and
    // an end at the call instant (a little ahead of it, as a poll loop's clock read is,
    // which the service carries back to the call instant).
    let base = now_secs();
    let case = "a start a day back, narrowed to the far edge";
    let body = waf
        .ok(
            "GetSampledRequests",
            request(&arn, base - 86_400.0, base + 300.0),
        )
        .await;
    let far_edge = base - SAMPLING_HORIZON_SECS;
    let start = reported(&body, "StartTime", case);
    assert!(
        (start - far_edge).abs() <= CLOCK_SLACK_SECS,
        "case {case:?}: expected the start raised to the far edge (~{far_edge}), got {start}"
    );
    let samples = body["SampledRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SampledRequests list, got {body}"));
    assert_eq!(
        samples.len(),
        driven,
        "case {case:?}: expected the {driven} counted request(s) the narrowed window holds, \
         got {samples:?}"
    );
    for sample in samples {
        assert_eq!(
            sample["Action"].as_str(),
            Some("COUNT"),
            "case {case:?}: expected the counted sample's Action \"COUNT\", got {sample}"
        );
    }
    assert_eq!(
        body["PopulationSize"].as_i64(),
        Some(driven as i64),
        "case {case:?}: expected the sample drawn from a population of {driven}, got {body}"
    );
}
