// SPDX-License-Identifier: CC0-1.0

//! Whose continuation tokens a paginated read of this service accepts.
//!
//! THE RULE: a `NextToken` is an opaque cursor the SERVICE owns — "The token returned by a
//! previous call to indicate that there is more data available."
//! (`DescribeAlarmHistoryInput$NextToken`) — a previous call of THAT operation over THAT
//! selection, so a value no such call issued names no position of the enumeration whatever bytes
//! it happens to carry: a token rewritten in transit, truncated, extended, or kept from another
//! operation's walk is not a cursor. What a read then answers is what its own model declares: the
//! read that MODELS the token error refuses it (`DescribeAlarmHistory` declares `InvalidNextToken`
//! alone, HTTP 400, worded `Invalid NextToken : <token>` with the value the request carried), and
//! a read that SERVES such a token instead answers the END of its enumeration — the empty
//! remainder with no token, since the value names no position the selection still holds
//! (`DescribeAlarms`, `tests/all/unresumable_page_token.rs` holds that half).
//!
//! What a client gets from it: a paginator that corrupts, truncates or cross-wires a cursor is
//! told so by the read that models the refusal, and stopped by the read that does not, so it is
//! never handed a plausible-looking page from the wrong position.
//!
//! The rows span what the rule generalises over: HOW the value misses being a token this listing
//! issued (a character altered in the middle, in the first position and in the last; the token
//! truncated by one character and extended by two; a token another paginated operation of this
//! service minted — `GetMetricData`'s; and a token of the same operation over a DIFFERENT
//! selection), beside the token the listing really issued, which keeps working and walks the
//! history exactly once.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, error_code, error_message, metric_alarm_request, ok};

/// The alarm whose history every row pages.
const ALARM: &str = "token-integrity-alarm";

/// A second alarm, so one row offers a token of the same operation over another SELECTION.
const OTHER_ALARM: &str = "token-integrity-other";

/// The fixed half of the sentence this read refuses an unusable token with; the token the request
/// carried is the one variable part.
const INVALID_NEXT_TOKEN_PREFIX: &str = "Invalid NextToken : ";

/// How many transitions each alarm is forced through, so its history pages at `MaxRecords` 1.
const TRANSITIONS: [&str; 3] = ["ALARM", "OK", "ALARM"];

/// Force `name` through [`TRANSITIONS`], which is what gives it a history with several items.
async fn given_history(router: &MultiServiceRouter, name: &str) {
    ok(router, "PutMetricAlarm", &metric_alarm_request(name)).await;
    for state in TRANSITIONS {
        ok(
            router,
            "SetAlarmState",
            &json!({
                "AlarmName": name,
                "StateValue": state,
                "StateReason": "driving the history this suite pages",
            }),
        )
        .await;
    }
}

/// One page of the alarm's `StateUpdate` history, as the request asks for it.
fn history_request(alarm: &str, token: Option<&str>) -> Value {
    let mut request = json!({
        "AlarmName": alarm,
        "HistoryItemType": "StateUpdate",
        "MaxRecords": 1,
    });
    if let Some(token) = token {
        request["NextToken"] = json!(token);
    }
    request
}

/// The token an answer owes the page after it, if any.
fn next_token(answered: &Value) -> Option<String> {
    answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The history items an answer delivered, as their summaries.
fn summaries(answered: &Value) -> Vec<String> {
    answered["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item.get("HistorySummary").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// `token` with the character at `position` replaced by another of the same alphabet, so the
/// value is still hexadecimal and still the same length: only its CONTENT differs.
fn altered(token: &str, position: usize) -> String {
    token
        .chars()
        .enumerate()
        .map(|(at, character)| {
            if at != position {
                return character;
            }
            if character == '0' {
                '1'
            } else {
                '0'
            }
        })
        .collect()
}

#[tokio::test]
async fn the_history_read_refuses_every_token_it_did_not_issue_for_this_listing() {
    let router = build_router();
    given_history(&router, ALARM).await;
    given_history(&router, OTHER_ALARM).await;

    // The token this listing really issued, taken from a page of one.
    let first = ok(&router, "DescribeAlarmHistory", &history_request(ALARM, None)).await;
    let minted = next_token(&first)
        .expect("a history of three state updates read one at a time owes a token");

    // A token of the same operation over ANOTHER selection: the same listing, another alarm.
    let other_listing = next_token(
        &ok(
            &router,
            "DescribeAlarmHistory",
            &history_request(OTHER_ALARM, None),
        )
        .await,
    )
    .expect("the other alarm's history pages too");

    // A token another paginated operation of this service minted.
    let from_metric_data = next_token(
        &ok(
            &router,
            "GetMetricData",
            &json!({
                "StartTime": 1_700_000_000.0,
                "EndTime": 1_700_003_600.0,
                "MaxDatapoints": 1,
                "MetricDataQueries": [{
                    "Id": "m1",
                    "MetricStat": {
                        "Metric": {"Namespace": "Custom/Tokens", "MetricName": "Depth"},
                        "Period": 60,
                        "Stat": "Average",
                    },
                }],
            }),
        )
        .await,
    )
    .expect("a one-datapoint budget over an hour of minutes owes a token");

    ok(
        &router,
        "PutMetricData",
        &json!({
            "Namespace": "Custom/Tokens",
            "MetricData": [{"MetricName": "Depth", "Value": 1.0}],
        }),
    )
    .await;

    let rows: Vec<(String, String)> = vec![
        (
            "the issued token with its middle character altered".to_string(),
            altered(&minted, minted.chars().count() / 2),
        ),
        (
            "the issued token with its first character altered".to_string(),
            altered(&minted, 0),
        ),
        (
            "the issued token with its last character altered".to_string(),
            altered(&minted, minted.chars().count().saturating_sub(1)),
        ),
        (
            "the issued token with its last character cut off".to_string(),
            minted
                .get(..minted.len().saturating_sub(1))
                .unwrap_or_default()
                .to_string(),
        ),
        (
            "the issued token with text appended".to_string(),
            format!("{minted}ab"),
        ),
        (
            "a token this listing issued for another alarm".to_string(),
            other_listing,
        ),
        (
            "a token GetMetricData issued".to_string(),
            from_metric_data,
        ),
    ];

    for (case, token) in &rows {
        let (status, body) = call(
            &router,
            "DescribeAlarmHistory",
            &history_request(ALARM, Some(token)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {token:?}, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidNextToken",
            "case {case:?}: expected the modelled token error, got {body}"
        );
        let expected = format!("{INVALID_NEXT_TOKEN_PREFIX}{token}");
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to quote the token it was sent, got {message:?}"
        );
    }

    // The other half of the rule: the token this listing DID issue still resumes the walk, and
    // the walk delivers each history item exactly once.
    let mut delivered = summaries(&first);
    let mut carried = Some(minted);
    let mut pages = 1_usize;
    while let Some(token) = carried {
        let answered = ok(
            &router,
            "DescribeAlarmHistory",
            &history_request(ALARM, Some(&token)),
        )
        .await;
        pages += 1;
        assert!(
            pages <= TRANSITIONS.len() + 1,
            "the walk must terminate, it was served {pages} pages holding {delivered:?}"
        );
        delivered.extend(summaries(&answered));
        carried = next_token(&answered);
    }
    assert_eq!(
        delivered.len(),
        TRANSITIONS.len(),
        "the walk must deliver each forced transition exactly once, got {delivered:?}"
    );
}

#[tokio::test]
async fn the_alarm_listing_reads_a_token_it_did_not_issue_as_the_end_of_its_enumeration() {
    // The same rule through a read that SERVES an unplaceable continuation instead of refusing
    // one: a token it never issued carries no cursor of its enumeration, so it names no position
    // the selection still holds — the END of the walk, an empty page with no token.
    let router = build_router();
    let names: Vec<String> = (0..3)
        .map(|index| format!("token-integrity-listed-{index:02}"))
        .collect();
    for name in &names {
        ok(&router, "PutMetricAlarm", &metric_alarm_request(name)).await;
    }

    let listed = |token: Option<String>| {
        let mut request = json!({"AlarmNamePrefix": "token-integrity-listed-", "MaxRecords": 1});
        if let Some(token) = token {
            request["NextToken"] = json!(token);
        }
        request
    };
    let first = ok(&router, "DescribeAlarms", &listed(None)).await;
    let minted = next_token(&first).expect("three alarms read one at a time owe a token");
    let first_page: Vec<String> = first["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        first_page,
        names.get(..1).unwrap_or_default().to_vec(),
        "the alarms must be stored before they are paged, got {first}"
    );

    // A token of ANOTHER operation of this service, and this listing's own token altered.
    let foreign = next_token(
        &ok(
            &router,
            "DescribeAlarmHistory",
            &json!({"MaxRecords": 1, "AlarmTypes": ["MetricAlarm"]}),
        )
        .await,
    )
    .expect("the history of three written alarms read one item at a time owes a token");
    let rows: Vec<(String, String)> = vec![
        (
            "its own token with the middle character altered".to_string(),
            altered(&minted, minted.chars().count() / 2),
        ),
        (
            "its own token with text appended".to_string(),
            format!("{minted}ab"),
        ),
        ("a token the history read issued".to_string(), foreign),
    ];

    for (case, token) in rows {
        let answered = ok(&router, "DescribeAlarms", &listed(Some(token.clone()))).await;
        let reported: Vec<String> = answered["MetricAlarms"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            (reported, next_token(&answered)),
            (Vec::new(), None),
            "case {case:?} ({token:?}): expected the empty end of the walk with no token, got \
             {answered}"
        );
    }

    // And the token it did issue resumes where it points.
    let resumed = ok(&router, "DescribeAlarms", &listed(Some(minted))).await;
    let reported: Vec<String> = resumed["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        reported,
        names.get(1..2).unwrap_or_default().to_vec(),
        "a token this listing issued must resume at the alarm after the page that minted it, \
         got {resumed}"
    );
}
