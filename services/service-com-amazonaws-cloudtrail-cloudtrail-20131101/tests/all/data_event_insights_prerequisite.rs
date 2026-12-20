// SPDX-License-Identifier: CC0-1.0

//! Insights on DATA events and the trail's data event selectors hold together, over both
//! operations that can break the pair.
//!
//! THE RULE UNDER TEST: "For Data events Insights: To log CloudTrail Insights on the API
//! call rate or API error rate, the trail must log read or write data events" (the model
//! doc for `PutInsightSelectors`). So:
//!
//! * `PutInsightSelectors` refuses a statement that enables Insights on the `Data`
//!   category for a trail whose event selectors log no data event
//!   (`InvalidParameterException`, HTTP 400 — one of this operation's modelled errors),
//!   and the trail keeps whatever statement it had;
//! * `PutEventSelectors` refuses a selector set that would take the last data event
//!   selector away from a trail whose Insights ARE on data events
//!   (`InvalidEventSelectorsException`, HTTP 400), and the trail keeps the selectors it
//!   had;
//! * a statement about MANAGEMENT events is held to neither, and neither is the empty
//!   statement that turns Insights off — nor, therefore, is the selector set that drops
//!   the data selectors once Insights are off again.
//!
//! The rows span what the rule generalises over: WHICH Insights types the statement names
//! (each value of the model's `InsightType` enum, and both at once), which categories it
//! names (`Data` alone and `Data` beside `Management`), and HOW the trail logs data events
//! — basic selectors with a `DataResources` entry, and advanced selectors whose
//! `eventCategory` is `Data` — since both kinds state it.
//!
//! Every case goes over the wire through the shared harness (`tests/all/emulator.rs`).

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::INSIGHT_TYPE_VALUES;
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::{
    BASIC_DATA_RESOURCE_TYPES, DATA_INSIGHTS_EVENT_CATEGORY, DEFAULT_INSIGHTS_EVENT_CATEGORY,
    EVENT_CATEGORY_FIELD,
};

use super::emulator::Emulator;

/// The sentence CloudTrail words the refusal of data Insights on a trail that logs no
/// data event with: entirely fixed text, naming neither the trail nor the statement.
const WITHOUT_DATA_EVENTS: &str =
    "Insights for data events can only be enabled for trails that log data events.";

/// The sentence it words the refusal of a selector set that would remove the data event
/// selectors under running data Insights with: fixed text in the same way.
const SELECTORS_REMOVED: &str = "Data event selectors cannot be removed because Insights \
     for data events is enabled for this trail.";

/// Create a trail and hand back the ARN the service minted for it.
async fn create_trail(emulator: &Emulator, name: &str) -> String {
    let request = json!({"Name": name, "S3BucketName": format!("bucket-for-{name}")});
    let created = emulator.call("CreateTrail", &request).await;
    created
        .expect_ok(&format!("CreateTrail {name}"))
        .get("TrailARN")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// An `InsightSelectors` statement naming `types`, each on `categories`.
fn statement(types: &[&str], categories: &[&str]) -> Value {
    Value::Array(
        types
            .iter()
            .map(|insight_type| {
                json!({"InsightType": insight_type, "EventCategories": categories})
            })
            .collect(),
    )
}

/// A selector set that logs MANAGEMENT events and no data event, in the `kind` of
/// selector the row names.
fn management_only(kind: SelectorKind) -> Value {
    match kind {
        SelectorKind::Basic => json!({
            "EventSelectors": [{"ReadWriteType": "All", "IncludeManagementEvents": true}],
        }),
        SelectorKind::Advanced => json!({
            "AdvancedEventSelectors": [{
                "Name": "management events",
                "FieldSelectors": [
                    {"Field": EVENT_CATEGORY_FIELD, "Equals": [DEFAULT_INSIGHTS_EVENT_CATEGORY]},
                ],
            }],
        }),
    }
}

/// A selector set that logs data events as well, in the `kind` of selector the row names:
/// a `DataResource` for a basic set, an `eventCategory` of `Data` for an advanced one.
fn logging_data_events(kind: SelectorKind) -> Value {
    match kind {
        SelectorKind::Basic => json!({
            "EventSelectors": [{
                "ReadWriteType": "All",
                "IncludeManagementEvents": true,
                "DataResources": [{
                    "Type": BASIC_DATA_RESOURCE_TYPES[2],
                    "Values": ["arn:aws:s3:::audited-bucket/"],
                }],
            }],
        }),
        SelectorKind::Advanced => json!({
            "AdvancedEventSelectors": [
                {
                    "Name": "management events",
                    "FieldSelectors": [
                        {"Field": EVENT_CATEGORY_FIELD, "Equals": [DEFAULT_INSIGHTS_EVENT_CATEGORY]},
                    ],
                },
                {
                    "Name": "data events",
                    "FieldSelectors": [
                        {"Field": EVENT_CATEGORY_FIELD, "Equals": [DATA_INSIGHTS_EVENT_CATEGORY]},
                    ],
                },
            ],
        }),
    }
}

/// Which kind of event selector a row configures the trail with — both state which events
/// a trail logs, so both decide the rule.
#[derive(Debug, Clone, Copy)]
enum SelectorKind {
    Basic,
    Advanced,
}

/// Apply `selectors` to `name` over the wire.
async fn put_selectors(emulator: &Emulator, name: &str, selectors: &Value) -> super::emulator::Reply {
    let mut request = json!({"TrailName": name});
    for (member, value) in selectors.as_object().expect("a selector set is an object") {
        request[member] = value.clone();
    }
    emulator.call("PutEventSelectors", &request).await
}

/// The `InsightSelectors` a trail reports, or `Value::Null` when Insights are off.
async fn reported_statement(emulator: &Emulator, name: &str) -> Value {
    let reply = emulator
        .call("GetInsightSelectors", &json!({"TrailName": name}))
        .await;
    if reply.status == 200 {
        reply.body.get("InsightSelectors").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}

/// A statement on the DATA category is refused for a trail that logs no data event, and
/// served once the trail logs them — whichever kind of selector says so.
#[tokio::test]
async fn data_insights_need_a_trail_that_logs_data_events() {
    // (case, the Insights types, the categories the statement names)
    let mut rows: Vec<(String, Vec<&str>, Vec<&str>)> = Vec::new();
    for &insight_type in INSIGHT_TYPE_VALUES {
        rows.push((
            format!("{insight_type} on data events"),
            vec![insight_type],
            vec![DATA_INSIGHTS_EVENT_CATEGORY],
        ));
        rows.push((
            format!("{insight_type} on both categories"),
            vec![insight_type],
            vec![DEFAULT_INSIGHTS_EVENT_CATEGORY, DATA_INSIGHTS_EVENT_CATEGORY],
        ));
    }
    rows.push((
        "every Insights type on data events".to_string(),
        INSIGHT_TYPE_VALUES.to_vec(),
        vec![DATA_INSIGHTS_EVENT_CATEGORY],
    ));

    for kind in [SelectorKind::Basic, SelectorKind::Advanced] {
        for (row, types, categories) in &rows {
            let case = format!("{row}, {kind:?} selectors");
            let emulator = Emulator::new();
            let arn = create_trail(&emulator, "data-insights-trail").await;
            // The trail logs management events only, which is what a trail nothing
            // configured logs too.
            put_selectors(&emulator, "data-insights-trail", &management_only(kind))
                .await
                .expect_ok(&format!("{case}: the management-only selectors"));

            let asked = statement(types, categories);
            let refused = emulator
                .call(
                    "PutInsightSelectors",
                    &json!({"TrailName": "data-insights-trail", "InsightSelectors": asked}),
                )
                .await;
            refused.expect_error(&case, 400, "InvalidParameterException");
            assert_eq!(
                refused.message(),
                WITHOUT_DATA_EVENTS,
                "case {case}: expected {WITHOUT_DATA_EVENTS:?}, got {:?}",
                refused.body
            );
            // The refusal is the whole answer: Insights are still off, so the read
            // answers the not-enabled refusal rather than a statement.
            let reported = reported_statement(&emulator, "data-insights-trail").await;
            assert_eq!(
                reported,
                Value::Null,
                "case {case}: a refused statement must leave Insights off, got {reported:?}"
            );

            // The same statement, once the trail logs data events, is served and reads
            // back.
            put_selectors(&emulator, "data-insights-trail", &logging_data_events(kind))
                .await
                .expect_ok(&format!("{case}: the selectors that log data events"));
            let served = emulator
                .call(
                    "PutInsightSelectors",
                    &json!({
                        "TrailName": "data-insights-trail",
                        "InsightSelectors": statement(types, categories),
                    }),
                )
                .await;
            let body = served.expect_ok(&case).clone();
            assert_eq!(
                (body.get("TrailARN"), body.get("InsightSelectors")),
                (Some(&json!(arn)), Some(&statement(types, categories))),
                "case {case}: expected the statement to be stored on {arn}, got {body:?}"
            );
            let reported = reported_statement(&emulator, "data-insights-trail").await;
            assert_eq!(
                reported,
                statement(types, categories),
                "case {case}: the read must report the stored statement, got {reported:?}"
            );
        }
    }
}

/// A statement on MANAGEMENT events — and the empty statement that turns Insights off —
/// need nothing of the trail's data event selectors.
#[tokio::test]
async fn management_insights_need_no_data_event_selector() {
    // (case, the statement the request carries)
    let mut rows: Vec<(String, Value)> = Vec::new();
    for &insight_type in INSIGHT_TYPE_VALUES {
        rows.push((
            format!("{insight_type} on management events"),
            statement(&[insight_type], &[DEFAULT_INSIGHTS_EVENT_CATEGORY]),
        ));
        rows.push((
            format!("{insight_type} with no EventCategories"),
            json!([{"InsightType": insight_type}]),
        ));
    }
    rows.push((
        "every Insights type on management events".to_string(),
        statement(INSIGHT_TYPE_VALUES, &[DEFAULT_INSIGHTS_EVENT_CATEGORY]),
    ));
    rows.push(("the empty statement".to_string(), json!([])));

    let emulator = Emulator::new();
    create_trail(&emulator, "management-insights-trail").await;
    put_selectors(
        &emulator,
        "management-insights-trail",
        &management_only(SelectorKind::Basic),
    )
    .await
    .expect_ok("the management-only selectors");

    for (case, asked) in rows {
        emulator
            .call(
                "PutInsightSelectors",
                &json!({
                    "TrailName": "management-insights-trail",
                    "InsightSelectors": asked.clone(),
                }),
            )
            .await
            .expect_ok(&case);
    }
}

/// A selector set that logs no data event is refused while Insights ARE on data events,
/// and the trail keeps the selectors it had; once Insights are off — or on management
/// events alone — the same set is served.
#[tokio::test]
async fn data_event_selectors_cannot_be_removed_under_data_insights() {
    for kind in [SelectorKind::Basic, SelectorKind::Advanced] {
        for categories in [
            vec![DATA_INSIGHTS_EVENT_CATEGORY],
            vec![DEFAULT_INSIGHTS_EVENT_CATEGORY, DATA_INSIGHTS_EVENT_CATEGORY],
        ] {
            let case = format!("{kind:?} selectors, Insights on {categories:?}");
            let emulator = Emulator::new();
            create_trail(&emulator, "insights-data-trail").await;
            put_selectors(&emulator, "insights-data-trail", &logging_data_events(kind))
                .await
                .expect_ok(&format!("{case}: the selectors that log data events"));
            let configured = put_selectors(
                &emulator,
                "insights-data-trail",
                &logging_data_events(kind),
            )
            .await;
            let configured = configured.expect_ok(&case).clone();
            emulator
                .call(
                    "PutInsightSelectors",
                    &json!({
                        "TrailName": "insights-data-trail",
                        "InsightSelectors": statement(&[INSIGHT_TYPE_VALUES[0]], &categories),
                    }),
                )
                .await
                .expect_ok(&format!("{case}: enabling Insights on data events"));

            // Dropping the data selectors — in EITHER kind, since a set of one kind
            // replaces the other — is refused while those Insights are configured.
            for dropping in [SelectorKind::Basic, SelectorKind::Advanced] {
                let case = format!("{case}, dropped with {dropping:?} selectors");
                let refused =
                    put_selectors(&emulator, "insights-data-trail", &management_only(dropping))
                        .await;
                refused.expect_error(&case, 400, "InvalidEventSelectorsException");
                assert_eq!(
                    refused.message(),
                    SELECTORS_REMOVED,
                    "case {case}: expected {SELECTORS_REMOVED:?}, got {:?}",
                    refused.body
                );
                let read = emulator
                    .call(
                        "GetEventSelectors",
                        &json!({"TrailName": "insights-data-trail"}),
                    )
                    .await;
                let read = read.expect_ok(&case).clone();
                assert_eq!(
                    (
                        read.get("EventSelectors"),
                        read.get("AdvancedEventSelectors")
                    ),
                    (
                        configured.get("EventSelectors"),
                        configured.get("AdvancedEventSelectors")
                    ),
                    "case {case}: a refused write must leave the selectors as they were, \
                     got {read:?}"
                );
            }

            // Insights off again, and the same set is served — the rule is about the
            // Insights the trail is running, not about the set itself.
            emulator
                .call(
                    "PutInsightSelectors",
                    &json!({"TrailName": "insights-data-trail", "InsightSelectors": []}),
                )
                .await
                .expect_ok(&format!("{case}: turning Insights off"));
            put_selectors(&emulator, "insights-data-trail", &management_only(kind))
                .await
                .expect_ok(&format!("{case}: dropping the data selectors with Insights off"));
        }
    }
}
