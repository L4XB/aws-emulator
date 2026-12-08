// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a grok capture BINDS and how often one match pattern may use one
//! pattern.
//!
//! RULES:
//!
//! * A capture binds the text its pattern stands for and not the punctuation that text was
//!   written with, so a capture of a quoted-string pattern holds the quoted BODY rather than the
//!   delimiters around it — whatever delimiter the value was written with. A body carrying an
//!   escaped delimiter is the exception: there the whole quoted text is the value, because what
//!   the escapes mean is a property of the quoting that was written.
//! * A pattern of the library matches what the published library defines it as, so the second
//!   of a date or time runs to the largest second a minute can carry, written as one or two
//!   digits with an optional fractional part, and only a value past it matches nothing.
//! * The text AROUND the `%{...}` references of a match pattern is matched literally: the
//!   separators, labels and punctuation of the line being read stand for themselves, so a
//!   character a regular-expression engine would read as syntax — a vertical bar, a full stop, a
//!   quantifier, a bracket — is the character it is.
//! * One match pattern may use each pattern of the published high-cardinality set at most five
//!   times, counted per pattern NAME — a pattern the library defines AS one of them carries the
//!   same limit — while every other pattern is bounded only by the number of patterns one match
//!   pattern may name at all. The limit is a rule about the configuration, so BOTH operations
//!   that take a transformer judge a request by it, and a refused put leaves the transformer the
//!   group already carried exactly as it was.
//!
//! The pattern names each limit is written out for come from the published pattern library the
//! `grok` processor is configured against — `Grok$match`: "The grok pattern to match against the
//! log event. For a list of supported grok patterns, see Supported grok patterns"
//! (`smithy_query(query="doc",shape="com.amazonaws.cloudwatchlogs#Grok",member="match")`).
//!
//! The tables span what the rules generalise over: the delimiter a value is quoted with, a body
//! carrying escapes, a quoted value another pattern reads, both ends of the second's range and
//! one past it, its fractional forms, which pattern carries which limit, and both operations
//! that judge a match pattern.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass.

use serde_json::{json, Value};

use crate::harness::{group_with_stream, Logs};

/// The operations under test.
const PUT_TRANSFORMER: &str = "PutTransformer";
const GET_TRANSFORMER: &str = "GetTransformer";
const TEST_TRANSFORMER: &str = "TestTransformer";

/// The code a parameter specified incorrectly is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The stream the groups below carry, so a group a put is made against is one a client could
/// also ingest into.
const STREAM: &str = "events";

/// The sentence a match pattern that reads no field off an event is refused with: written out
/// here, not read from the crate, so a change of its wording fails this suite.
const NO_CAPTURE: &str = "Grok pattern was unable to capture any fields";

/// A `transformerConfig` of one `grok` processor matching `pattern`.
fn grok_config(pattern: &str) -> Value {
    json!([{"grok": {"match": pattern}}])
}

/// The one transformed event the pipeline `pattern` produces from `message`, or the sentence the
/// call is refused with.
async fn tested(logs: &Logs, case: &str, pattern: &str, message: &str) -> Result<Value, String> {
    let body = json!({
        "transformerConfig": grok_config(pattern),
        "logEventMessages": [message],
    });
    let (status, answered) = logs.call(TEST_TRANSFORMER, &body).await;
    if status != 200 {
        let (code, said) = logs.refusal(TEST_TRANSFORMER, &body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER}, got {code} ({said})"
        );
        return Err(said);
    }
    let text = answered["transformedLogs"][0]["transformedEventMessage"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a transformed message is text, got {answered}"))
        .to_string();
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| {
        panic!("case {case}: the transformed event is a document, got {text}")
    }))
}

/// One row of the quoted-capture table.
struct Quoted {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The match pattern the `grok` processor carries.
    pattern: &'static str,
    /// The event the pattern is matched against.
    message: &'static str,
    /// The document the match produces, or `None` for an event it reads no field off.
    produced: Option<Value>,
}

/// The quoted-capture table: the forms the rule generalises over.
fn quoted() -> Vec<Quoted> {
    vec![
        Quoted {
            case: "a double-quoted message",
            pattern: "%{QUOTEDSTRING:msg}",
            message: r#""Hello, world!""#,
            produced: Some(json!({"msg": "Hello, world!"})),
        },
        Quoted {
            case: "a single-quoted message",
            pattern: "%{QUOTEDSTRING:msg}",
            message: "'Jane Doe signed in'",
            produced: Some(json!({"msg": "Jane Doe signed in"})),
        },
        Quoted {
            case: "a back-quoted message",
            pattern: "%{QUOTEDSTRING:msg}",
            message: "`uptime -p`",
            produced: Some(json!({"msg": "uptime -p"})),
        },
        Quoted {
            case: "nothing between the delimiters",
            pattern: "%{QUOTEDSTRING:msg}",
            message: r#""""#,
            produced: Some(json!({"msg": ""})),
        },
        Quoted {
            case: "a body carrying escaped delimiters stands whole",
            pattern: "%{QUOTEDSTRING:msg}",
            message: r#""path \"C:\" ok""#,
            produced: Some(json!({"msg": r#""path \"C:\" ok""#})),
        },
        Quoted {
            case: "the alias the library publishes for the quoted-string pattern",
            pattern: "%{QS:msg}",
            message: r#""Hello, world!""#,
            produced: Some(json!({"msg": "Hello, world!"})),
        },
        Quoted {
            case: "a quoted field beside another capture",
            pattern: "%{WORD:verb} %{QUOTEDSTRING:path}",
            message: r#"GET "/index.html""#,
            produced: Some(json!({"verb": "GET", "path": "/index.html"})),
        },
        Quoted {
            case: "quoted text another pattern reads keeps what that pattern matched",
            pattern: "%{GREEDYDATA:msg}",
            message: r#""Hello, world!""#,
            produced: Some(json!({"msg": r#""Hello, world!""#})),
        },
        Quoted {
            case: "a message carrying no quoting at all",
            pattern: "%{QUOTEDSTRING:msg}",
            message: "Hello, world!",
            produced: None,
        },
    ]
}

/// A capture of a quoted-string pattern binds the text between the delimiters, and the whole
/// quoted text where its body carries an escape.
#[tokio::test]
async fn a_quoted_capture_binds_the_text_it_quotes() {
    let logs = Logs::new();
    for row in quoted() {
        let case = row.case;
        let read = tested(&logs, case, row.pattern, row.message).await;
        match row.produced {
            Some(expected) => {
                let produced = read.unwrap_or_else(|said| {
                    panic!("case {case}: expected {expected}, got the refusal {said:?}")
                });
                assert_eq!(
                    produced, expected,
                    "case {case}: expected {expected}, got {produced}"
                );
            }
            None => {
                let said = match read {
                    Ok(produced) => panic!(
                        "case {case}: expected the refusal {NO_CAPTURE:?}, got {produced}"
                    ),
                    Err(said) => said,
                };
                assert_eq!(
                    said, NO_CAPTURE,
                    "case {case}: expected the refusal {NO_CAPTURE:?}, got {said:?}"
                );
            }
        }
    }
}

/// The second of a date or time, as the published library defines it: one or two digits from the
/// first second of a minute through the largest one a minute can carry, with an optional
/// fractional part behind a `.` or a `:` — and nothing past that.
#[tokio::test]
async fn the_second_pattern_runs_to_the_largest_second_a_minute_carries() {
    let logs = Logs::new();
    const PATTERN: &str = "sec=%{ISO8601_SECOND:sec}";

    // (case, the second as the event writes it, whether the pattern captures it). Both published
    // bounds of the range, one past the upper bound, and the fractional forms the definition
    // admits.
    let rows: [(&str, &str, bool); 14] = [
        ("the first second of a minute", "0", true),
        ("a one-digit second", "7", true),
        ("a two-digit second with a leading zero", "07", true),
        ("the last second of an ordinary minute", "59", true),
        ("the largest second a minute can carry", "60", true),
        ("one second past the largest", "61", false),
        ("a two-digit value no minute reaches", "99", false),
        ("three digits", "070", false),
        ("a decimal fraction", "59.25", true),
        ("a fraction behind a colon", "30:125", true),
        ("a one-digit fraction behind a colon", "12:5", true),
        ("a one-digit second with a fraction", "6:75", true),
        ("a three-digit fraction", "50:999", true),
        ("the largest second with a fraction", "60.000", true),
    ];
    for (case, second, captures) in rows {
        let message = format!("sec={second}");
        let read = tested(&logs, case, PATTERN, &message).await;
        if captures {
            let produced = read
                .unwrap_or_else(|said| panic!("case {case}: {message} captures, got {said:?}"));
            assert_eq!(
                produced,
                json!({"sec": second}),
                "case {case}: expected the second {second:?}, got {produced}"
            );
        } else {
            let said = match read {
                Ok(produced) => panic!(
                    "case {case}: expected the refusal {NO_CAPTURE:?} for {message}, \
                     got {produced}"
                ),
                Err(said) => said,
            };
            assert_eq!(
                said, NO_CAPTURE,
                "case {case}: expected the refusal {NO_CAPTURE:?} for {message}, got {said:?}"
            );
        }
    }
}

/// One row of the literal-text table: what it varies, the match pattern, the event, and the
/// fields the match reads off it — empty for an event it reads none off, which is refused.
type LiteralRow = (
    &'static str,
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str)>,
);

/// The text around a match pattern's references is matched LITERALLY: the separators and labels
/// of the line being read stand for themselves, so a character a regular-expression engine would
/// read as syntax is the character it is.
#[tokio::test]
async fn the_text_around_a_matchs_references_is_matched_literally() {
    let logs = Logs::new();

    let rows: [LiteralRow; 6] = [
        (
            "twenty fields of one line, separated by a vertical bar",
            &*VERTICAL_BAR_PATTERN,
            "00|7|60|59.25|30:125|09|45.000001|12:5|1|58|33.3|20:0|05|60.5|41|6:75|17.08|29|50:999|3",
            vec![("s00", "00"), ("s02", "60"), ("s06", "45.000001"), ("s19", "3")],
        ),
        (
            "that bar separates fields rather than offering a choice between them",
            "%{INT:left}|%{INT:right}",
            "1",
            Vec::new(),
        ),
        (
            "a full stop is the character it is",
            "%{WORD:left}.%{WORD:right}",
            "alpha.beta",
            vec![("left", "alpha"), ("right", "beta")],
        ),
        (
            "and stands for no other character",
            "%{WORD:left}.%{WORD:right}",
            "alpha-beta",
            Vec::new(),
        ),
        (
            "a question mark makes nothing optional",
            "%{WORD:left}?%{WORD:right}",
            "alpha?beta",
            vec![("left", "alpha"), ("right", "beta")],
        ),
        (
            "brackets name no character class",
            "[%{LOGLEVEL:severity}] %{GREEDYDATA:detail}",
            "[WARN] disk 91% full",
            vec![("severity", "WARN"), ("detail", "disk 91% full")],
        ),
    ];
    for (case, pattern, message, expected) in rows {
        let read = tested(&logs, case, pattern, message).await;
        if expected.is_empty() {
            let said = match read {
                Ok(produced) => {
                    panic!("case {case}: expected the refusal {NO_CAPTURE:?}, got {produced}")
                }
                Err(said) => said,
            };
            assert_eq!(
                said, NO_CAPTURE,
                "case {case}: expected the refusal {NO_CAPTURE:?}, got {said:?}"
            );
            continue;
        }
        let produced = read
            .unwrap_or_else(|said| panic!("case {case}: the match reads its fields, got {said:?}"));
        for (field, value) in expected {
            assert_eq!(
                produced[field],
                json!(value),
                "case {case}: {field} must read {value:?}, got {produced}"
            );
        }
    }
}

/// Twenty uses of the second pattern, each capturing a field of its own, separated by the
/// vertical bar that stands between the fields of the line.
static VERTICAL_BAR_PATTERN: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    (0..20)
        .map(|at| format!("%{{ISO8601_SECOND:s{at:02}}}"))
        .collect::<Vec<String>>()
        .join("|")
});

/// `uses` uses of the pattern `name`, each capturing a field of its own, separated by a space.
fn uses(name: &str, uses: usize) -> String {
    (0..uses)
        .map(|at| format!("%{{{name}:f{at}}}"))
        .collect::<Vec<String>>()
        .join(" ")
}

/// The `PutTransformer` body for one group and match pattern.
fn put_body(group: &str, pattern: &str) -> Value {
    json!({"logGroupIdentifier": group, "transformerConfig": grok_config(pattern)})
}

/// The sentence a match pattern using one pattern past its limit is refused with: written out
/// here, not read from the crate, so a change of its wording fails this suite.
fn over_limit(name: &str, allowed: usize) -> String {
    format!("Pattern '{name}' is used more than the allowed limit of {allowed} times")
}

/// A match pattern may use each pattern of the high-cardinality set five times and no more,
/// counted per pattern name, while a pattern outside that set is bounded only by the total one
/// match pattern may name — and BOTH operations that take a transformer judge a request by it.
#[tokio::test]
async fn one_match_pattern_is_held_to_the_uses_each_pattern_name_allows() {
    let logs = Logs::new();
    const GROUP: &str = "/grok/per-name-uses";
    group_with_stream(&logs, GROUP, STREAM, None).await;

    // (the pattern, the uses one match pattern may make of it). Members of the published
    // high-cardinality set: the query-parameter run, the syslog host — which the library defines
    // AS the host-or-address pattern, so it carries that pattern's limit — and the
    // non-whitespace run, which no recorded call of this issue names. Then two patterns outside
    // the set, which one match pattern may name as many of as it may name patterns at all.
    let rows: [(&str, usize); 5] = [
        ("URIPARAM", 5),
        ("SYSLOGHOST", 5),
        ("NOTSPACE", 5),
        ("POSINT", 20),
        ("UUID", 20),
    ];
    for (name, allowed) in rows {
        let stored = format!("%{{{name}:kept}}");
        logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &stored)).await;

        // Exactly the maximum is accepted by the put, and the use after it refused by both
        // operations that take a transformer.
        logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &uses(name, allowed)))
            .await;
        let over = uses(name, allowed + 1);
        let says = if allowed == 5 {
            over_limit(name, 5)
        } else {
            "Grok parser supports a maximum of 20 patterns".to_string()
        };
        for (operation, body) in [
            (PUT_TRANSFORMER, put_body(GROUP, &over)),
            (
                TEST_TRANSFORMER,
                json!({
                    "transformerConfig": grok_config(&over),
                    "logEventMessages": ["anything at all"],
                }),
            ),
        ] {
            let (code, said) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {name} through {operation}: expected {INVALID_PARAMETER}, got {code} ({said})"
            );
            assert_eq!(
                said, says,
                "case {name} through {operation}: expected {says:?}, got {said:?}"
            );
        }

        // The refused put changed nothing: the pipeline the group carries is the accepted one.
        let read = logs
            .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
            .await;
        assert_eq!(
            read["transformerConfig"],
            grok_config(&uses(name, allowed)),
            "case {name}: a refused put leaves the stored transformer, got {read}"
        );
    }
}

/// The limit is counted per pattern NAME, so five uses of one high-cardinality pattern beside
/// five of another is a match pattern both operations accept — and it reads every one of its
/// captures off an event.
#[tokio::test]
async fn five_uses_of_one_pattern_beside_five_of_another_is_accepted() {
    let logs = Logs::new();
    let case = "five syslog hosts and five hosts-or-addresses in one match pattern";
    const GROUP: &str = "/grok/per-name-mix";
    group_with_stream(&logs, GROUP, STREAM, None).await;

    // Five uses of the syslog host and five of the host-or-address pattern, each capture under
    // its own field name, so what every one of them read is readable on its own.
    let pattern = (0..10)
        .map(|at| {
            let name = if at < 5 { "SYSLOGHOST" } else { "IPORHOST" };
            format!("%{{{name}:f{at}}}")
        })
        .collect::<Vec<String>>()
        .join(" ");
    let message = (0..10)
        .map(|at| format!("192.0.2.{}", at + 1))
        .collect::<Vec<String>>()
        .join(" ");

    logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &pattern)).await;
    let read = logs
        .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
        .await;
    assert_eq!(
        read["transformerConfig"],
        grok_config(&pattern),
        "case {case}: the accepted pipeline round-trips, got {read}"
    );

    let produced = tested(&logs, case, &pattern, &message)
        .await
        .unwrap_or_else(|said| panic!("case {case}: the match is accepted, got {said:?}"));
    for at in 0..10 {
        let expected = format!("192.0.2.{}", at + 1);
        assert_eq!(
            produced[format!("f{at}")],
            json!(expected),
            "case {case}: f{at} must read {expected:?}, got {produced}"
        );
    }
}
