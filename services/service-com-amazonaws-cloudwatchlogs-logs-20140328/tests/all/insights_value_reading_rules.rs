// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW a CloudWatch Logs Insights run READS the values it computes with,
//! judged through `StartQuery` and the rows `GetQueryResults` reports.
//!
//! The rules under test:
//!
//! * a SPAN call (`bin(<period>)`) read over one record answers the whole multiple of the period
//!   that record's instant falls in — the same instant a `datefloor` of that period answers for
//!   it — so a projection that names one carries a value per event rather than nothing;
//! * a date CEILING adds the period and truncates, so it answers the multiple AFTER the instant
//!   (an instant standing on a multiple is answered with the next one), and a date FLOOR answers
//!   the multiple at or below it, for instants before the epoch as much as after it;
//! * the functions that read a TIMESTAMP read only a value that is one: epoch milliseconds
//!   become a timestamp through `fromMillis`, so a field holding a number or text that is no
//!   instant yields nothing and the row carries no column for it;
//! * a field carries a VALUE only when what it holds is neither null nor empty, so a presence
//!   test reads a null or an empty value as absent and a `coalesce` passes a null over;
//! * an IP address is judged by its NOTATION as the field writes it: a dotted quad whose octets
//!   carry leading zeros is one, and text with white space around an address is not;
//! * a `*` of a `parse` glob stands in for ONE RUN of the field's text, so what it extracts is
//!   the value standing at that place and not the words written after it — while an event the
//!   pattern does not match is kept, carrying none of the fields it extracts.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` — so a value a handler does not compute from the
//! shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one query each: which period a
//! truncation is written with, whether an instant stands on a period boundary or inside one and
//! whether it falls before or after the epoch, whether a value is a number, text, a truth value,
//! empty or null, which notation an address is written in and of which version, and whether a
//! glob's `*` stands at the end of the pattern or between its literal parts.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for
/// a span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// Stand up `group` with one stream holding `messages`, one event per message a second apart,
/// and answer the window a query of it is started with, in the epoch SECONDS `StartQuery`
/// documents for its range.
async fn seeded(logs: &Logs, group: &str, messages: &[String]) -> (i64, i64) {
    const STREAM: &str = "events";
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": STREAM}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let stamped: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * (index as i64 + 1), message.as_str()))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": STREAM,
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (
        base / 1_000 - WINDOW_SLACK_SECONDS,
        now_ms() / 1_000 + WINDOW_SLACK_SECONDS,
    )
}

/// Start the query `query_string` over `group` in `window`, poll it to `Complete` and answer its
/// rows, each as the field/value pairs it carries.
async fn queried(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            return rows(case, &results);
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .map(|field| {
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    (read("field"), read("value"))
                })
                .collect()
        })
        .collect()
}

/// The whole number `row` carries under `name`, which every case below reads as the epoch
/// milliseconds a timestamp function answered.
fn whole(case: &str, row: &BTreeMap<String, String>, name: &str) -> i64 {
    let carried = row
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: the row must carry {name}, got {row:?}"));
    carried.parse::<i64>().unwrap_or_else(|_| {
        panic!("case {case:?}: {name} must carry a whole number, got {carried:?}")
    })
}

/// RULE: a span call read over ONE record answers the whole multiple of its period that the
/// record's instant falls in — the same instant a `datefloor` of that period answers.
///
/// The rows span the periods a span is written in (milliseconds through days) and several events,
/// each standing at its own instant inside its bucket.
#[tokio::test]
async fn a_span_read_over_one_record_floors_that_events_instant() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/spans";

    let messages: Vec<String> = (0..4)
        .map(|seq| json!({ "seq": seq }).to_string())
        .collect();
    let window = seeded(&logs, GROUP, &messages).await;

    // (the period as the query writes it, the span it names in milliseconds)
    //
    // Source: the units a period of this query language is written in — a `bin` grouping and a
    // `datefloor` read the same spans.
    let periods: [(&str, i64); 4] = [
        ("1ms", 1),
        ("30s", 30_000),
        ("15m", 900_000),
        ("1h", 3_600_000),
    ];
    for (period, width) in periods {
        let query = format!(
            "fields seq, toMillis(@timestamp) as at, toMillis(bin({period})) as binned, \
             toMillis(datefloor(@timestamp, {period})) as floored | sort seq asc"
        );
        let reported = queried(&logs, period, GROUP, window, &query).await;
        assert_eq!(
            reported.len(),
            messages.len(),
            "case {period:?}: expected one row per event, got {reported:?}"
        );
        for row in &reported {
            let at = whole(period, row, "at");
            let binned = whole(period, row, "binned");
            let floored = whole(period, row, "floored");
            let expected = at - at.rem_euclid(width);
            assert_eq!(
                binned, expected,
                "case {period:?}: the span of {at} is {expected}, got {binned}"
            );
            assert_eq!(
                floored, expected,
                "case {period:?}: the floor of {at} is {expected}, got {floored}"
            );
        }
    }
}

/// RULE: a date CEILING adds the period and then truncates — so it answers the multiple after the
/// instant, an instant standing on one included — while a date FLOOR answers the multiple at or
/// below it; `fromMillis` reads its argument as epoch milliseconds truncated toward zero.
///
/// The rows span the epoch itself, an instant standing ON a period boundary and one inside a
/// period, both of those before the epoch as well as after it, and a value carrying a fraction of
/// a millisecond — each read with several periods.
#[tokio::test]
async fn a_date_ceiling_advances_to_the_next_period_and_a_floor_stays_in_its_own() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/truncations";

    // The epoch milliseconds each event carries, in the order the events are written.
    let stamps: [f64; 7] = [
        0.0,
        3_600_000.0,
        5_400_000.0,
        -3_600_000.0,
        -5_400_000.0,
        1_700_000_123_456.0,
        -1_500.75,
    ];
    let messages: Vec<String> = stamps
        .iter()
        .enumerate()
        .map(|(seq, ms)| json!({ "seq": seq, "ms": ms }).to_string())
        .collect();
    let window = seeded(&logs, GROUP, &messages).await;

    for (period, width) in [("1m", 60_000i64), ("1h", 3_600_000), ("1d", 86_400_000)] {
        let query = format!(
            "fields seq, toMillis(fromMillis(ms)) as at, \
             toMillis(datefloor(fromMillis(ms), {period})) as floored, \
             toMillis(dateceil(fromMillis(ms), {period})) as ceiled | sort seq asc"
        );
        let reported = queried(&logs, period, GROUP, window, &query).await;
        assert_eq!(
            reported.len(),
            stamps.len(),
            "case {period:?}: expected one row per event, got {reported:?}"
        );
        for (row, ms) in reported.iter().zip(stamps.iter()) {
            // The instant the field names: its whole part, so a fraction of a millisecond is
            // truncated toward zero rather than rounded away from it.
            let instant = ms.trunc() as i64;
            let floor = instant.div_euclid(width) * width;
            assert_eq!(
                whole(period, row, "at"),
                instant,
                "case {period:?}: {ms} names the instant {instant}, got {row:?}"
            );
            assert_eq!(
                whole(period, row, "floored"),
                floor,
                "case {period:?}: the floor of {instant} is {floor}, got {row:?}"
            );
            assert_eq!(
                whole(period, row, "ceiled"),
                floor + width,
                "case {period:?}: the ceiling of {instant} is {}, got {row:?}",
                floor + width
            );
        }
    }
}

/// RULE: the functions that read a TIMESTAMP read only a value that is one — epoch milliseconds
/// become a timestamp through `fromMillis` — so a field holding a number, or text that is no
/// instant, yields nothing and the row carries no column for it.
///
/// The rows span what a field can hold where a timestamp is read: a whole number, text that is no
/// instant, the event's own instant, and a number converted by the function the language defines
/// for it.
#[tokio::test]
async fn a_timestamp_function_reads_only_a_value_that_is_a_timestamp() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/timestamps";

    let epoch_ms = 1_700_000_123_456i64;
    let messages: Vec<String> = vec![json!({
        "seq": 0,
        "digits": 40,
        "word": "soon",
        "ms": epoch_ms,
    })
    .to_string()];
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "a timestamp read off values of every kind";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields seq, toMillis(@timestamp) as at, toMillis(fromMillis(ms)) as converted, \
         toMillis(digits) as of_digits, toMillis(word) as of_word, \
         datefloor(digits, 1h) as floored_digits, dateceil(digits, 1h) as ceiled_digits \
         | sort seq asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected one row, got {reported:?}"
    );
    let row = &reported[0];
    // What IS a timestamp is read as one: the event's own instant, and a number the language's
    // own conversion made into an instant.
    assert!(
        whole(case, row, "at") > 0,
        "case {case:?}: the event's instant reads as a timestamp, got {row:?}"
    );
    assert_eq!(
        whole(case, row, "converted"),
        epoch_ms,
        "case {case:?}: fromMillis of {epoch_ms} converts back to it, got {row:?}"
    );
    // What is no timestamp yields nothing, so the row carries no column for it at all.
    for column in ["of_digits", "of_word", "floored_digits", "ceiled_digits"] {
        assert!(
            !row.contains_key(column),
            "case {case:?}: {column} reads no timestamp, so the row must carry nothing for it, \
             got {row:?}"
        );
    }
}

/// RULE: a field carries a VALUE only when what it holds is neither null nor empty, so a presence
/// test reads a null or an empty value as absent, and a `coalesce` passes a null over.
///
/// The rows span what a structured message can write under a key — a null, an empty string, white
/// space, the number zero, a false truth value and plain text — plus a field no event carries at
/// all, over an event that names every key and one that names none of them.
#[tokio::test]
async fn a_null_or_empty_value_is_no_value_a_field_carries() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/presence";

    let messages: Vec<String> = vec![
        json!({
            "seq": 0,
            "nul": null,
            "blank": "",
            "spaces": "   ",
            "zero": 0,
            "off": false,
            "text": "v",
        })
        .to_string(),
        json!({ "seq": 1 }).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "presence per field and per event";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields seq, ispresent(nul) as p_nul, ispresent(blank) as p_blank, \
         ispresent(spaces) as p_spaces, ispresent(zero) as p_zero, ispresent(off) as p_off, \
         ispresent(text) as p_text, ispresent(absent) as p_absent, \
         coalesce(nul, text) as over_null | sort seq asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        messages.len(),
        "case {case:?}: expected one row per event, got {reported:?}"
    );

    // (the column, what the event naming every key answers for it)
    let expected: [(&str, &str); 7] = [
        // A null and an empty value are no value the field carries.
        ("p_nul", "0"),
        ("p_blank", "0"),
        // White space, a zero and a false truth value ARE values, however they read elsewhere:
        // whether a value is blank is what `isblank` asks, not what presence asks.
        ("p_spaces", "1"),
        ("p_zero", "1"),
        ("p_off", "1"),
        ("p_text", "1"),
        // A field no event names carries nothing either.
        ("p_absent", "0"),
    ];
    for (column, value) in expected {
        assert_eq!(
            reported[0].get(column).map(String::as_str),
            Some(value),
            "case {case:?}: the event naming every key answers {column}={value}, got {:?}",
            reported[0]
        );
        // The event that names none of the keys carries no value for any of them.
        assert_eq!(
            reported[1].get(column).map(String::as_str),
            Some("0"),
            "case {case:?}: the event naming no key answers {column}=0, got {:?}",
            reported[1]
        );
    }
    assert_eq!(
        reported[0].get("over_null").map(String::as_str),
        Some("v"),
        "case {case:?}: a coalesce passes the null over, got {:?}",
        reported[0]
    );
}

/// RULE: an IP address is judged by the NOTATION the field writes, read as it stands — a dotted
/// quad whose octets carry leading zeros is an address, and text carrying white space around one
/// is not.
///
/// The rows span the notations an address is written in: a plain dotted quad, one with
/// zero-padded octets, each end of the octet range and a number past it, a quad of the wrong
/// number of parts, an address with white space at either end, and IPv6 in its lowercase,
/// uppercase, unspecified and v4-mapped spellings.
#[tokio::test]
async fn an_address_is_judged_by_the_notation_the_field_writes() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/addresses";

    // (label, the text the event carries, is it an address, is it IPv4, is it IPv6)
    let notations: [(&str, &str, &str, &str, &str); 14] = [
        ("a01-dotted-quad", "198.51.100.7", "1", "1", "0"),
        ("a02-leading-zero-octet", "010.1.1.1", "1", "1", "0"),
        ("a03-every-octet-padded", "010.001.001.001", "1", "1", "0"),
        ("a04-lowest-octets", "0.0.0.0", "1", "1", "0"),
        ("a05-highest-octets", "255.255.255.255", "1", "1", "0"),
        ("a06-octet-past-the-range", "256.1.1.1", "0", "0", "0"),
        ("a07-three-parts", "1.2.3", "0", "0", "0"),
        ("a08-five-parts", "1.2.3.4.5", "0", "0", "0"),
        ("a09-leading-space", " 1.2.3.4", "0", "0", "0"),
        ("a10-trailing-space", "1.2.3.4 ", "0", "0", "0"),
        ("a11-v6", "2001:db8::1", "1", "0", "1"),
        ("a12-v6-uppercase", "2001:DB8::1", "1", "0", "1"),
        ("a13-v6-unspecified", "::", "1", "0", "1"),
        ("a14-v6-mapped-v4", "::FFFF:1.2.3.4", "1", "0", "1"),
    ];
    let messages: Vec<String> = notations
        .iter()
        .map(|(label, source, _, _, _)| json!({ "label": label, "src": source }).to_string())
        .collect();
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "every notation, judged per event";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields label, isValidIp(src) as ok, isValidIpV4(src) as v4, isValidIpV6(src) as v6 \
         | sort label asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        notations.len(),
        "case {case:?}: expected one row per event, got {reported:?}"
    );
    for (row, (label, source, ok, v4, v6)) in reported.iter().zip(notations.iter()) {
        assert_eq!(
            row.get("label").map(String::as_str),
            Some(*label),
            "case {case:?}: the rows follow the labels, got {row:?}"
        );
        for (column, verdict) in [("ok", ok), ("v4", v4), ("v6", v6)] {
            assert_eq!(
                row.get(column).map(String::as_str),
                Some(*verdict),
                "case {label:?}: {source:?} answers {column}={verdict}, got {row:?}"
            );
        }
    }
}

/// RULE: a `*` of a `parse` glob stands in for ONE RUN of the field's text, so the field it
/// extracts carries the value standing at that place and not the words written after it; an event
/// the pattern does not match is kept, carrying none of the fields the pattern extracts.
///
/// The rows span where the `*` stands in the pattern (at its end and between literal parts), a
/// parse of a field a previous command extracted as well as of a field of the message, and events
/// the first and the second pattern do not match.
#[tokio::test]
async fn a_glob_wildcard_stands_in_for_one_run_of_the_text() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-value-rules/globs";

    // (seq, the line the event carries) — one line each pattern reads, one the chained pattern
    // does not match, and one the first pattern does not match either.
    let lines: [(usize, &str); 4] = [
        (0, "GET /api/v1/users/ana served in 12ms"),
        (1, "GET /static/logo.png served in 3ms"),
        (2, "GET /api/v2/users/bo served in 7ms"),
        (3, "POST /api/v2/users/cy queued"),
    ];
    let messages: Vec<String> = lines
        .iter()
        .map(|(seq, line)| json!({ "seq": seq, "line": line }).to_string())
        .collect();
    let window = seeded(&logs, GROUP, &messages).await;

    // The `*` sits at the END of the first pattern and BETWEEN literal parts of the second, which
    // reads a field the first one extracted.
    let case = "a chained parse of an extracted field";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields seq | parse line \"GET *\" as path \
         | parse path \"/api/*/users/*\" as version, user | sort seq asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        lines.len(),
        "case {case:?}: every event is kept, matched or not, got {reported:?}"
    );

    // (seq, the path extracted, the version and the user extracted) — `None` for a field the
    // pattern extracted nothing for on that event.
    type Extracted = (
        &'static str,
        Option<&'static str>,
        Option<(&'static str, &'static str)>,
    );
    let expected: [Extracted; 4] = [
        ("0", Some("/api/v1/users/ana"), Some(("v1", "ana"))),
        ("1", Some("/static/logo.png"), None),
        ("2", Some("/api/v2/users/bo"), Some(("v2", "bo"))),
        ("3", None, None),
    ];
    for (row, (seq, path, chained)) in reported.iter().zip(expected.iter()) {
        assert_eq!(
            row.get("seq").map(String::as_str),
            Some(*seq),
            "case {case:?}: the rows follow the sequence, got {row:?}"
        );
        assert_eq!(
            row.get("path").map(String::as_str),
            *path,
            "case {case:?}: event {seq} extracts the path {path:?}, got {row:?}"
        );
        assert_eq!(
            row.get("version").map(String::as_str),
            chained.map(|(version, _)| version),
            "case {case:?}: event {seq} extracts the version {:?}, got {row:?}",
            chained.map(|(version, _)| version)
        );
        assert_eq!(
            row.get("user").map(String::as_str),
            chained.map(|(_, user)| user),
            "case {case:?}: event {seq} extracts the user {:?}, got {row:?}",
            chained.map(|(_, user)| user)
        );
    }

    // The same rule where the pattern CONTINUES after its `*`: the run the `*` stands in for
    // ends where the value does, and the literal part after it matches the text that follows.
    let repeated = "a pattern whose literal part follows the wildcard";
    let reported = queried(
        &logs,
        repeated,
        GROUP,
        window,
        "fields seq | parse line \"users/* served\" as who | sort seq asc",
    )
    .await;
    let extracted: Vec<Option<&str>> = reported
        .iter()
        .map(|row| row.get("who").map(String::as_str))
        .collect();
    assert_eq!(
        extracted,
        vec![Some("ana"), None, Some("bo"), None],
        "case {repeated:?}: expected the names alone, got {reported:?}"
    );
}
