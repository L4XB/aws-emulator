// SPDX-License-Identifier: CC0-1.0

//! What a `NextToken` a listing cannot place a position for is served.
//!
//! THE RULE: a continuation token NAMES a position a listing's enumeration already REACHED — "The
//! token returned by a previous call to indicate that there is more data available."
//! (`DescribeAlarmsInput$NextToken`), "The token that marks the start of the next batch of
//! returned results." (`DescribeAlarmsOutput$NextToken`), "The token returned from a previous call
//! to indicate where to continue retrieving results." (`ListAlarmMuteRulesInput$NextToken`) — so a
//! continuation is served the REMAINDER of the listing from that position on and never an item an
//! earlier page already delivered, while the ABSENT (or empty) member asks for the beginning. A
//! cursor is one the service ISSUED, which a token carries an authentication tag for
//! (`crate::page_token_integrity`), so for **the listings of this service that SERVE such a token
//! rather than refusing it, a value no issued cursor can be read out of names no position the
//! selection still holds — which is the END of that enumeration: the item members are served
//! PRESENT and EMPTY with no token, so the walk offered it stops there.** A cursor the listing
//! really issued is answered at the position it names instead, and an absent or empty member asks
//! for the first page.
//!
//! Why the end and not the beginning: the only positions this service honours are the cursors it
//! minted, and a walk of those is never affected — every token it hands out reads back as the item
//! it names, so a continuation of a real walk always advances. A value that is none of them names
//! no item of the selection still to come, and the one answer that never hands a walk an item it
//! was already given, and never loops, is the empty remainder that terminates it ("If this field
//! is absent, there are no more results to retrieve.", `ListAlarmMuteRulesOutput$NextToken`).
//!
//! The rows span what the rule generalises over: both listings of this service that serve such a
//! token (the alarm listing and the alarm mute rule listing), the FORM an unusable value takes (a
//! word, a hexadecimal cursor whose bytes are no text, a base64 blob of the form another service's
//! cursor travels in, two values written out by hand in this service's own encoding — one naming a
//! key before every item and one past every item — a minted cursor with a character cut off, and
//! one with text appended), the page size the request asks for (none at all, one, and more than
//! the listing holds), how many items the listing holds (one, and several), and WHICH selection
//! the alarm listing is asked for (a name prefix, an exact name list, a state, the alarm types its
//! model admits and a composite alarm's children) — beside the values that DO name a position: the
//! empty string and
//! an absent member, which are no token at all and ask for the beginning, and a cursor this
//! service really issued, which resumes where it points. The reads whose own model words the
//! refusal are the boundary of the rule and still refuse such a value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alarm_mute_rules::{listed_arns, put_request, with_members};
use crate::harness::{build_router, call, error_code, metric_alarm_request, ok};

/// The prefix every alarm this suite writes shares, so a listing narrowed by it holds exactly
/// the alarms a row created.
const PREFIX: &str = "cursor-page-alarm-";

/// The prefix every mute rule this suite writes shares. A mute rule listing is not narrowed by a
/// name, so this only decides where the rules sort relative to the cursors below.
const RULE_PREFIX: &str = "cursor-page-rule-";

/// The values a row offers as a `NextToken` this service did not ISSUE.
///
/// The first three are values of no form this service mints, and the next two are written in the
/// hexadecimal encoding it does carry its cursors in, naming keys the enumeration really holds a
/// position for — which are still no cursors of its own; `cursor` is a token the listing really
/// issued, so the last two are that cursor broken rather than a value written out by hand (they are
/// offered only where the listing owed a cursor at all, since a listing that fits in one page mints
/// none to break). None of them carries a cursor this listing issued, so none names a position of
/// its enumeration still to come.
fn unreadable_tokens(item_prefix: &str, cursor: &str) -> Vec<(String, String)> {
    let mut rows = vec![
        ("a word".to_string(), "not-a-cursor".to_string()),
        (
            "a hexadecimal cursor whose bytes are no text".to_string(),
            "fffe".to_string(),
        ),
        (
            "a base64 blob of another service's form".to_string(),
            "eyJuZXh0IjoiYWxhcm0ifQ==".to_string(),
        ),
        (
            "a hand-written value sorting before every item".to_string(),
            before_every_item(item_prefix),
        ),
        (
            "a hand-written value sorting past every item".to_string(),
            past_every_item(item_prefix),
        ),
    ];
    if !cursor.is_empty() {
        rows.push((
            "a minted cursor with its last character cut off".to_string(),
            cursor
                .get(..cursor.len().saturating_sub(1))
                .unwrap_or_default()
                .to_string(),
        ));
        rows.push((
            "a minted cursor with text appended".to_string(),
            format!("{cursor}zz"),
        ));
    }
    rows
}

/// A value of the hexadecimal ENCODING this service carries its cursors in, naming a key that
/// sorts PAST every item under `item_prefix`: `~` is the last printable ASCII character, so no name
/// this suite writes sorts at or after it. Written out by hand, so it carries no authentication tag
/// of this service's own and is a cursor it never issued — which is what decides how it is answered,
/// whatever key its bytes name.
fn past_every_item(item_prefix: &str) -> String {
    ::hex::encode(format!("{item_prefix}~").as_bytes())
}

/// The same, naming a key that sorts BEFORE every item under `item_prefix` — a position the
/// enumeration does hold, offered by a value this service never issued, so it is a continuation
/// this listing can place nowhere all the same.
fn before_every_item(item_prefix: &str) -> String {
    ::hex::encode(item_prefix.as_bytes())
}

/// The alarm names a `DescribeAlarms` answer reports.
fn listed_alarms(listed: &Value) -> Vec<String> {
    listed["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// Every alarm identity a `DescribeAlarms` answer reports, whichever of the three lists carries
/// it, so a row asking for one alarm type reads the list that type lands in.
fn listed_of_every_kind(listed: &Value) -> Vec<String> {
    ["MetricAlarms", "CompositeAlarms", "LogAlarms"]
        .iter()
        .flat_map(|member| {
            listed[*member]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect::<Vec<String>>()
        })
        .collect()
}

/// The token an answer owes the page after it, if any.
fn next_token(listed: &Value) -> Option<String> {
    listed
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Write `count` alarms whose names sort in the order they were created.
async fn given_alarms(router: &MultiServiceRouter, count: usize) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for index in 0..count {
        let name = format!("{PREFIX}{index:03}");
        ok(router, "PutMetricAlarm", &metric_alarm_request(&name)).await;
        names.push(name);
    }
    names
}

/// Write `count` mute rules whose names sort in the order they were created.
async fn given_rules(router: &MultiServiceRouter, count: usize) {
    for index in 0..count {
        ok(
            router,
            "PutAlarmMuteRule",
            &with_members(
                put_request(
                    &format!("{RULE_PREFIX}{index:03}"),
                    "cron(* * * * *)",
                    "PT1H",
                ),
                json!({}),
            ),
        )
        .await;
    }
}

#[tokio::test]
async fn a_token_the_alarm_listing_cannot_place_ends_the_walk() {
    // (case, how many alarms the prefix holds, the page size the rows ask for)
    let rows: [(&str, usize, Option<i64>); 4] = [
        ("one alarm, no page size asked for", 1, None),
        ("three alarms, no page size asked for", 3, None),
        ("three alarms in pages of one", 3, Some(1)),
        ("three alarms in a page wider than the listing", 3, Some(50)),
    ];

    for (case, total, page_size) in rows {
        let router = build_router();
        let names = given_alarms(&router, total).await;

        // The page this request is served when it carries NO token: the FIRST one, which is what
        // the absent member asks for — and which proves the alarms are there to be paged, so an
        // empty page below is a POSITION rather than an empty store.
        let mut baseline_request = json!({"AlarmNamePrefix": PREFIX});
        if let Some(page_size) = page_size {
            baseline_request["MaxRecords"] = json!(page_size);
        }
        let baseline = ok(&router, "DescribeAlarms", &baseline_request).await;
        let baseline_alarms = listed_alarms(&baseline);
        let baseline_token = next_token(&baseline);
        assert!(
            !baseline_alarms.is_empty(),
            "case {case:?}: the alarms must be stored before they are paged, got {baseline}"
        );

        // A cursor the listing really minted, taken from a page of one so one is owed wherever
        // an alarm is left over beyond that page.
        let minted = ok(
            &router,
            "DescribeAlarms",
            &json!({"AlarmNamePrefix": PREFIX, "MaxRecords": 1}),
        )
        .await;
        let cursor = next_token(&minted).unwrap_or_default();

        for (token_case, token) in unreadable_tokens(PREFIX, &cursor) {
            let mut request = json!({"AlarmNamePrefix": PREFIX, "NextToken": token});
            if let Some(page_size) = page_size {
                request["MaxRecords"] = json!(page_size);
            }
            let listed = ok(&router, "DescribeAlarms", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            // The value names no position of this enumeration still to come, so it is served its
            // END: no alarm, and no token to carry a walk on with.
            assert!(
                listed_of_every_kind(&listed).is_empty() && next_token(&listed).is_none(),
                "case {case:?}: expected the empty end of the walk with no token, got {listed}"
            );
            // Every list this read reports is still present, so a client can read and iterate
            // each of them.
            for member in ["MetricAlarms", "CompositeAlarms", "LogAlarms"] {
                assert!(
                    listed.get(member).and_then(Value::as_array).is_some(),
                    "case {case:?}: expected {member} present, got {listed}"
                );
            }
            // Asking for it again answers the same page: a read of a position consumes nothing.
            let again = ok(&router, "DescribeAlarms", &request).await;
            assert!(
                listed_of_every_kind(&again).is_empty(),
                "case {case:?}: expected the same empty page twice, got {again}"
            );
        }

        // The alarms themselves are untouched: a request carrying no token still reports every
        // one of them, so the pages above answered the POSITION rather than a broken store.
        let whole = ok(
            &router,
            "DescribeAlarms",
            &json!({"AlarmNamePrefix": PREFIX}),
        )
        .await;
        assert_eq!(
            listed_alarms(&whole),
            names,
            "case {case:?}: expected the whole listing to survive, got {whole}"
        );

        // The positions the enumeration DOES hold are served the items at and after them: the
        // beginning, which is what no token at all and the empty string ask for, and the alarm a
        // cursor this listing ISSUED names.
        let mut beginning = vec![
            ("no NextToken at all", None),
            ("an empty NextToken", Some(String::new())),
        ];
        if !cursor.is_empty() {
            beginning.push(("the cursor the listing minted", Some(cursor.clone())));
        }
        for (token_case, token) in beginning {
            let mut request = json!({"AlarmNamePrefix": PREFIX});
            if let Some(page_size) = page_size {
                request["MaxRecords"] = json!(page_size);
            }
            if let Some(token) = token.as_deref() {
                request["NextToken"] = json!(token);
            }
            let listed = ok(&router, "DescribeAlarms", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            let expected: Vec<String> = if token_case == "the cursor the listing minted" {
                // That cursor names the alarm after the page of one it was minted by, so the
                // page it asks for starts there and is cut at the size this row asks for.
                let after_first: Vec<String> = names.get(1..).unwrap_or_default().to_vec();
                match page_size {
                    None => after_first,
                    Some(page_size) => after_first
                        .get(
                            ..usize::try_from(page_size)
                                .unwrap_or_default()
                                .min(after_first.len()),
                        )
                        .unwrap_or_default()
                        .to_vec(),
                }
            } else {
                baseline_alarms.clone()
            };
            assert_eq!(
                listed_alarms(&listed),
                expected,
                "case {case:?}: expected the page at that position {expected:?}, got {listed}"
            );
            if token_case != "the cursor the listing minted" {
                assert_eq!(
                    next_token(&listed),
                    baseline_token,
                    "case {case:?}: expected the first page's own token {baseline_token:?}, got \
                     {listed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_token_the_mute_rule_listing_cannot_place_ends_the_walk() {
    // The same rule through the other listing of this service that serves such a token.
    for (case, total) in [("one rule", 1_usize), ("three rules", 3)] {
        let router = build_router();
        given_rules(&router, total).await;

        let minted = ok(&router, "ListAlarmMuteRules", &json!({"MaxRecords": 1})).await;
        let cursor = next_token(&minted).unwrap_or_default();
        let first_page = ok(&router, "ListAlarmMuteRules", &json!({})).await;
        let whole = listed_arns(&first_page);
        assert_eq!(
            whole.len(),
            total,
            "case {case:?}: the rules must be stored before they are paged, got {whole:?}"
        );

        for (token_case, token) in unreadable_tokens(RULE_PREFIX, &cursor) {
            let request = json!({"NextToken": token});
            let listed = ok(&router, "ListAlarmMuteRules", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            // The value names no position of this enumeration still to come, so it is served its
            // end: an empty summary list with no token.
            assert!(
                listed_arns(&listed).is_empty() && next_token(&listed).is_none(),
                "case {case:?}: expected the empty end of the walk with no token, got {listed}"
            );
            assert!(
                listed
                    .get("AlarmMuteRuleSummaries")
                    .and_then(Value::as_array)
                    .is_some(),
                "case {case:?}: expected AlarmMuteRuleSummaries present, got {listed}"
            );
            let again = ok(&router, "ListAlarmMuteRules", &request).await;
            assert!(
                listed_arns(&again).is_empty(),
                "case {case:?}: expected the same empty page twice, got {again}"
            );
        }

        // The positions this enumeration holds: the beginning, asked for by no token and by the
        // empty string, and the rule a cursor this listing ISSUED names.
        for (token_case, request) in [
            ("no token at all", json!({})),
            ("the empty string", json!({"NextToken": ""})),
        ] {
            let listed = ok(&router, "ListAlarmMuteRules", &request).await;
            assert_eq!(
                listed_arns(&listed),
                whole,
                "case {case:?} with {token_case}: expected the first page {whole:?}, got {listed}"
            );
        }
        if !cursor.is_empty() {
            let resumed = ok(
                &router,
                "ListAlarmMuteRules",
                &json!({"NextToken": cursor}),
            )
            .await;
            assert_eq!(
                listed_arns(&resumed),
                whole.get(1..).unwrap_or_default(),
                "case {case:?}: expected a minted cursor to resume at the rule after the first, \
                 got {resumed}"
            );
        }

        // None of those readings removed a rule.
        let after = listed_arns(&ok(&router, "ListAlarmMuteRules", &json!({})).await);
        assert_eq!(
            after, whole,
            "case {case:?}: expected every stored rule to survive the readings, got {after:?}"
        );
    }
}

#[tokio::test]
async fn whatever_the_alarm_listing_selects_such_a_token_still_ends_the_walk() {
    // The rule is about the TOKEN, not about the filters, so it holds over every selection this
    // read serves: a name prefix, an exact name list, a state, each alarm TYPE this store holds,
    // and the children of a composite alarm (the relationship path, which cuts its page through
    // the same rule).
    let router = build_router();
    let metric = format!("{PREFIX}metric");
    let other = format!("{PREFIX}second");
    let composite = format!("{PREFIX}composite");
    for name in [&metric, &other] {
        ok(&router, "PutMetricAlarm", &metric_alarm_request(name)).await;
    }
    ok(
        &router,
        "PutCompositeAlarm",
        &json!({
            "AlarmName": composite,
            "AlarmRule": format!("ALARM(\"{metric}\") OR ALARM(\"{other}\")"),
        }),
    )
    .await;

    let selections: Vec<(&str, Value)> = vec![
        ("a name prefix", json!({"AlarmNamePrefix": PREFIX})),
        (
            "an exact name list",
            json!({"AlarmNames": [metric.clone(), other.clone()]}),
        ),
        (
            "a state filter",
            json!({"AlarmNamePrefix": PREFIX, "StateValue": "INSUFFICIENT_DATA"}),
        ),
        (
            "the metric alarm type",
            json!({"AlarmNamePrefix": PREFIX, "AlarmTypes": ["MetricAlarm"]}),
        ),
        (
            "the composite alarm type",
            json!({"AlarmNamePrefix": PREFIX, "AlarmTypes": ["CompositeAlarm"]}),
        ),
        (
            "every alarm type at once",
            json!({
                "AlarmNamePrefix": PREFIX,
                "AlarmTypes": ["MetricAlarm", "CompositeAlarm"],
            }),
        ),
        (
            "a composite alarm's children",
            json!({"ChildrenOfAlarmName": composite.clone()}),
        ),
    ];

    for (case, selection) in selections {
        // The selection really holds alarms when no token is offered, so the empty page below is
        // the end of a walk rather than a selection that matches nothing.
        let whole = ok(&router, "DescribeAlarms", &selection).await;
        assert!(
            !listed_of_every_kind(&whole).is_empty(),
            "case {case:?}: the selection must hold alarms before it is paged, got {whole}"
        );
        for (token_case, token) in unreadable_tokens(PREFIX, "") {
            let request = crate::harness::merged(
                selection.clone(),
                &json!({"NextToken": token, "MaxRecords": 2}),
            );
            let listed = ok(&router, "DescribeAlarms", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            assert!(
                listed_of_every_kind(&listed).is_empty() && next_token(&listed).is_none(),
                "case {case:?}: expected the empty end of the walk with no token, got {listed}"
            );
        }
        // And the selection is still served in full to a request carrying no token.
        let again = ok(&router, "DescribeAlarms", &selection).await;
        assert_eq!(
            listed_of_every_kind(&again),
            listed_of_every_kind(&whole),
            "case {case:?}: expected the selection to survive the readings, got {again}"
        );
    }
}

#[tokio::test]
async fn a_walk_offered_such_a_token_stops_there_having_delivered_each_item_once() {
    // A client's loop: it pages while it is handed a token, and is then handed one this listing
    // cannot place — a token kept from another walk or rewritten in transit. The walk stops there,
    // with each alarm delivered exactly once.
    let router = build_router();
    let names = given_alarms(&router, 3).await;
    for page_size in [1_i64, 2, 3] {
        let case = format!("a walk in pages of {page_size}");
        let mut delivered: Vec<String> = Vec::new();
        let mut carried: Option<String> = None;
        // Generous rather than tight: one page per alarm plus one, with the assertion below
        // reporting a walk that does not end.
        let budget = names.len() + 2;
        for page in 1..=budget {
            let mut request = json!({"AlarmNamePrefix": PREFIX, "MaxRecords": page_size});
            if let Some(token) = carried.as_deref() {
                request["NextToken"] = json!(token);
            }
            let listed = ok(&router, "DescribeAlarms", &request).await;
            delivered.extend(listed_alarms(&listed));
            carried = next_token(&listed);
            if carried.is_none() {
                break;
            }
            assert!(
                page < budget,
                "case {case:?}: the walk did not end within {budget} pages, saw {delivered:?}"
            );
        }
        assert_eq!(
            delivered, names,
            "case {case:?}: expected every alarm exactly once in name order, got {delivered:?}"
        );
        // Offered a value it cannot place, the same walk stops rather than starting over.
        let listed = ok(
            &router,
            "DescribeAlarms",
            &json!({
                "AlarmNamePrefix": PREFIX,
                "MaxRecords": page_size,
                "NextToken": "a-token-kept-from-another-walk",
            }),
        )
        .await;
        assert!(
            listed_of_every_kind(&listed).is_empty() && next_token(&listed).is_none(),
            "case {case:?}: expected the walk to stop on the empty page with no token, got {listed}"
        );
    }
}

#[tokio::test]
async fn a_listing_whose_model_words_the_refusal_still_refuses_such_a_value() {
    // The boundary of the rule: it decides what a listing that SERVES a page does with a value it
    // cannot place, and changes nothing for the reads whose own model declares the refusal.
    let router = build_router();
    ok(
        &router,
        "PutMetricAlarm",
        &metric_alarm_request(&format!("{PREFIX}refused")),
    )
    .await;

    for (token_case, token) in unreadable_tokens(PREFIX, "") {
        for operation in [
            "DescribeAlarmHistory",
            "ListMetricStreams",
            "DescribeAnomalyDetectors",
            "DescribeInsightRules",
        ] {
            let (status, body) = call(&router, operation, &json!({"NextToken": token})).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "InvalidNextToken"),
                "case {token_case:?} on {operation}: expected HTTP 400 InvalidNextToken, got \
                 {status} with {body}"
            );
        }
    }
}
