// SPDX-License-Identifier: CC0-1.0

//! How an alarm writer refuses a tag propagation that names BOTH tag-key lists.
//!
//! The rule under test: **the two tag-key lists of one `AlarmTagsPropagation` are mutually
//! exclusive — "To limit which tags are included, specify either `IncludedTagKeys` or
//! `ExcludedTagKeys`. You can't specify both."
//! (`smithy_query(query="doc",shape="AlarmTagsPropagation")`, repeated on each of the two
//! members) — so a write carrying both is refused in the request-validation class, with the
//! sentence naming the two members and the structure, and nothing is stored.**
//!
//! It holds for every writer that takes an `ActionConfiguration` — `PutMetricAlarm`,
//! `PutCompositeAlarm`, `PutLogAlarm`, whose member is the same shape on each
//! (`smithy_query(query="operation",operation="PutMetricAlarm,PutCompositeAlarm,PutLogAlarm")`)
//! — so the rows span the three writers as well as what the rule itself generalises over: how
//! many keys each list carries, whether the two lists overlap, the order the keys arrive in, and
//! whether propagation is switched on or off. None of that changes the answer, because the
//! refusal is about the two lists being present TOGETHER.
//!
//! Beside them, the propagations a writer ACCEPTS: either list on its own, at one key and at the
//! fifty a list may carry (`AlarmTagsPropagationTagKeys` `@length {min: 1, max: 50}`), and
//! neither list at all — which is what makes the refusals above about the combination rather than
//! about either member being submitted. Each accepted write is read back through
//! `DescribeAlarms`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, call_in_query_mode, call_with_headers, described_alarm, error_message,
    log_alarm_request, merged, metric_alarm_request, ok, AlarmKind,
};

/// The header a query-compatible client reads the legacy error code and the fault side in.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The shape id the body names the request-validation class under.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";

/// The legacy query report of that class: its `awsQueryError` code and the fault side.
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The sentence CloudWatch refuses a propagation naming both lists with: wholly fixed text
/// naming the two members and the structure they are members of, and nothing of the request.
const BOTH_LISTS_REFUSAL: &str =
    "IncludedTagKeys and ExcludedTagKeys cannot be specified in the same AlarmTagsPropagation";

/// The maximum a tag-key list may carry
/// (`smithy_query(query="shape",shape="AlarmTagsPropagationTagKeys")`: `@length {min: 1, max:
/// 50}`).
const TAG_KEYS_MAX: usize = 50;

/// `count` tag keys, numbered by position so each entry is distinct, with `prefix` naming which
/// list they were sent on.
fn tag_keys(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{prefix}-{index:02}")).collect()
}

/// The alarm name every row of a table writes under, per writer: one name per writer, so a
/// refused write is checked against a store that holds no alarm of that name.
fn alarm_name(kind: AlarmKind, suffix: &str) -> String {
    match kind {
        AlarmKind::Metric => format!("metric-propagation-{suffix}"),
        AlarmKind::Composite => format!("composite-propagation-{suffix}"),
        AlarmKind::Log => format!("log-propagation-{suffix}"),
    }
}

/// The alarm the composite rows' rule references, so a composite write that passes this rule is
/// not then refused for naming an alarm that does not exist.
const COMPOSITE_CHILD: &str = "propagation-child";

/// One writer's request for an alarm named `name`, carrying nothing but what that writer needs.
fn request_for(kind: AlarmKind, name: &str) -> (&'static str, Value) {
    match kind {
        AlarmKind::Metric => ("PutMetricAlarm", metric_alarm_request(name)),
        AlarmKind::Composite => (
            "PutCompositeAlarm",
            json!({
                "AlarmName": name,
                "AlarmRule": format!("ALARM(\"{COMPOSITE_CHILD}\")"),
                "ActionsEnabled": false,
            }),
        ),
        AlarmKind::Log => ("PutLogAlarm", log_alarm_request(name)),
    }
}

/// The three writers that take an `ActionConfiguration`.
const WRITERS: [AlarmKind; 3] = [AlarmKind::Metric, AlarmKind::Composite, AlarmKind::Log];

/// The propagation member of a request: the structure the writers share.
fn propagation(enabled: bool, included: Option<&[String]>, excluded: Option<&[String]>) -> Value {
    let mut settings = json!({"Enabled": enabled});
    if let Some(keys) = included {
        settings["IncludedTagKeys"] = json!(keys);
    }
    if let Some(keys) = excluded {
        settings["ExcludedTagKeys"] = json!(keys);
    }
    json!({"AlarmTagsPropagation": settings})
}

/// The rows a REFUSAL is asserted over: what each one varies, and the two lists it carries.
fn conflicting_rows() -> Vec<(String, bool, Vec<String>, Vec<String>)> {
    vec![
        (
            "one key on each list".to_string(),
            true,
            tag_keys("keep", 1),
            tag_keys("omit", 1),
        ),
        (
            "several keys on each list".to_string(),
            true,
            tag_keys("keep", 4),
            tag_keys("omit", 7),
        ),
        (
            "the same key on both lists".to_string(),
            true,
            vec!["team".to_string()],
            vec!["team".to_string()],
        ),
        (
            "lists that overlap in part".to_string(),
            true,
            vec!["team".to_string(), "environment".to_string()],
            vec!["environment".to_string(), "owner".to_string()],
        ),
        (
            "the keys in descending order".to_string(),
            true,
            vec!["zeta".to_string(), "alpha".to_string()],
            vec!["yankee".to_string(), "bravo".to_string()],
        ),
        (
            "propagation switched off".to_string(),
            false,
            tag_keys("keep", 2),
            tag_keys("omit", 2),
        ),
        (
            format!("both lists filled to the {TAG_KEYS_MAX} keys a list may carry"),
            true,
            tag_keys("keep", TAG_KEYS_MAX),
            tag_keys("omit", TAG_KEYS_MAX),
        ),
    ]
}

/// One propagation a writer ACCEPTS: what the row varies, and the one list it carries, if any.
struct ServedRow {
    /// What this row varies, named in every assertion.
    case: String,
    /// The `IncludedTagKeys` the row sends, when it sends that list.
    included: Option<Vec<String>>,
    /// The `ExcludedTagKeys` the row sends, when it sends that list.
    excluded: Option<Vec<String>>,
}

/// The rows a SERVED write is asserted over: either list on its own, at one key and at the
/// maximum a list may carry, and neither list at all.
fn served_rows() -> Vec<ServedRow> {
    vec![
        ServedRow {
            case: "one included key".to_string(),
            included: Some(tag_keys("keep", 1)),
            excluded: None,
        },
        ServedRow {
            case: "one excluded key".to_string(),
            included: None,
            excluded: Some(tag_keys("omit", 1)),
        },
        ServedRow {
            case: format!("an included list at the {TAG_KEYS_MAX} keys it may carry"),
            included: Some(tag_keys("keep", TAG_KEYS_MAX)),
            excluded: None,
        },
        ServedRow {
            case: format!("an excluded list at the {TAG_KEYS_MAX} keys it may carry"),
            included: None,
            excluded: Some(tag_keys("omit", TAG_KEYS_MAX)),
        },
        ServedRow {
            case: "neither list".to_string(),
            included: None,
            excluded: None,
        },
    ]
}

/// A metric alarm the composite rows' rule references.
async fn given_the_composite_child(router: &MultiServiceRouter) {
    ok(
        router,
        "PutMetricAlarm",
        &metric_alarm_request(COMPOSITE_CHILD),
    )
    .await;
}

#[tokio::test]
async fn a_propagation_naming_both_tag_key_lists_is_refused_and_stores_nothing() {
    let router = build_router();
    given_the_composite_child(&router).await;

    for (variation, enabled, included, excluded) in conflicting_rows() {
        for kind in WRITERS {
            let name = alarm_name(kind, "conflict");
            let case = format!("{} with {variation}", kind.alarm_type());
            let (operation, base) = request_for(kind, &name);
            let request = merged(
                base,
                &json!({
                    "ActionConfiguration":
                        propagation(enabled, Some(&included), Some(&excluded)),
                }),
            );

            // 1. A query-compatible client reads the class in both halves of the envelope.
            let (status, headers, body) = call_in_query_mode(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body}"
            );
            let reported_type = body
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                reported_type, VALIDATION_SHAPE_ID,
                "case {case:?}: expected the body to name {VALIDATION_SHAPE_ID}, got \
                 {reported_type:?} in {body}"
            );
            let reported = headers
                .get(QUERY_ERROR_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                reported, VALIDATION_REPORT,
                "case {case:?}: expected {QUERY_ERROR_HEADER} to read {VALIDATION_REPORT:?}, got \
                 {reported:?}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, BOTH_LISTS_REFUSAL,
                "case {case:?}: expected {BOTH_LISTS_REFUSAL:?}, got {message:?}"
            );

            // 2. A native JSON client gets the same answer and no legacy report.
            let (plain_status, plain_headers, plain_body) =
                call_with_headers(&router, operation, &request).await;
            let plain_message = error_message(&plain_body);
            assert_eq!(
                (
                    plain_status,
                    plain_body
                        .get("__type")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    plain_message.as_str()
                ),
                (400, VALIDATION_SHAPE_ID, BOTH_LISTS_REFUSAL),
                "case {case:?}: a native JSON client must get the same answer, got {plain_status} \
                 with {plain_body}"
            );
            assert!(
                plain_headers.get(QUERY_ERROR_HEADER).is_none(),
                "case {case:?}: a client that did not opt in must get no report, got {:?}",
                plain_headers.get(QUERY_ERROR_HEADER)
            );

            // 3. Nothing was written: the refusal is answered before the store is touched, so a
            //    read reports no alarm of that name at all.
            let stored = described_alarm(&router, kind, &name).await;
            assert!(
                stored.is_none(),
                "case {case:?}: a refused write must store nothing, got {stored:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_propagation_naming_at_most_one_tag_key_list_is_served_and_reads_back() {
    let router = build_router();
    given_the_composite_child(&router).await;

    for (index, row) in served_rows().into_iter().enumerate() {
        let ServedRow {
            case: variation,
            included,
            excluded,
        } = row;
        for kind in WRITERS {
            let name = alarm_name(kind, &format!("served-{index}"));
            let case = format!("{} with {variation}", kind.alarm_type());
            let (operation, base) = request_for(kind, &name);
            let configuration = propagation(true, included.as_deref(), excluded.as_deref());
            let request = merged(base, &json!({"ActionConfiguration": configuration.clone()}));
            ok(&router, operation, &request).await;

            let stored = described_alarm(&router, kind, &name)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: the alarm the write created is reported"));
            let reported = stored.get("ActionConfiguration");
            assert_eq!(
                reported,
                Some(&configuration),
                "case {case:?}: expected the stored alarm to report the propagation the request \
                 carried, got {reported:?}"
            );
        }
    }
}
