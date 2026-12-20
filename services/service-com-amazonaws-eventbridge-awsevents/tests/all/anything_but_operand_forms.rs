// SPDX-License-Identifier: CC0-1.0

//! What the event-pattern reader refuses an OPERAND it cannot read as the
//! construct it was reached as with, end to end over the wire (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: the reason names the CONSTRUCT the reader was reading
//! when it stopped, and the location clause that follows it (`\n at [Source:
//! (String)"<the pattern as submitted>"; line: <n>, column: <c>]`) points at how
//! far it had read, once for each reader that states it. Three readings of that
//! one rule:
//!
//! 1. An operand that is an OBJECT is a nested match EXPRESSION, which the reader
//!    enters looking for the NAME of the match type inside it, so an object naming
//!    none states no expression at all: `<Match type> expression name not found`,
//!    with the match type named as a sentence names it, at the position past the
//!    whole of that object — the closing token the reader found where a name
//!    belonged included.
//! 2. An operand that is no form the match type takes at all is refused for the
//!    forms it does take, not for a type the operand should have had: the value
//!    `anything-but` negates is `Value of anything-but must be an array or single
//!    string/number value.`, and a nested match type written in a form
//!    `anything-but` does not negate it in is `Unsupported anything-but pattern:
//!    <the nested match type>`.
//! 3. The LIST of values `anything-but` negates states the values ONE comparison
//!    excludes, and that comparison is of one kind: a member of any other kind is
//!    refused for the kinds of token the list may not hold, and a list mixing
//!    numbers with strings — or holding no value at all, which is of no kind — for
//!    the one kind the whole list must be of.
//!
//! The refusal itself is `InvalidEventPatternException` (HTTP 400), which
//! `TestEventPattern` and `PutRule` both model
//! (`smithy_query(query="operation", operation="TestEventPattern,PutRule")`), and
//! one reader words it for every operation handed a pattern — so each row is
//! asserted on both, and `PutRule` creates no rule when it refuses.
//!
//! The model says nothing about the match types or about which patterns match
//! (`TestEventPattern` takes `EventPattern @required @length(0,4096)` and `Event
//! @required` and answers a single `Result` boolean), so the catalog of match
//! types exercised is the one the pattern language defines.
//!
//! The rows span the class rather than one case: they differ along which
//! construct was being read (the affix pair's nested expression, the value
//! `anything-but` negates, the nested match type it negates, the list it
//! negates), along the JSON type of the operand (object, list, number, boolean,
//! null, string), along the position in a list the offending member sits at, and
//! along the field path the term hangs under.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The emulator: one router carrying only this service over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` an error body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A valid event envelope: every field `TestEventPattern$Event` makes mandatory,
/// carrying a `detail` the rows' field paths reach into. The pattern is read
/// before the event is, so every row reaches the reader whatever this envelope
/// holds.
fn envelope() -> String {
    json!({
        "version": "0",
        "id": "1f1a4de1-7b2a-4a52-8f02-6c9d1f0a5b33",
        "account": engine::emulator_account_id(),
        "source": "com.demo.orders",
        "time": "2026-03-04T10:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Order Placed",
        "detail": { "group": "retail", "inner": { "leaf": "value" } },
    })
    .to_string()
}

/// One row: the case, the pattern as submitted, the reason the message must
/// state, the PREFIX of that pattern the reader had consumed when it refused, and
/// how many readers state that position.
struct Row {
    case: &'static str,
    pattern: &'static str,
    reason: &'static str,
    read: &'static str,
    stated: usize,
}

/// What the list of values `anything-but` negates may not hold, and what that
/// list as a whole must be — the two sentences reading 3 of the rule states.
const LIST_TOKEN: &str = "Inside anything but list, start|null|boolean is not supported.";
const LIST_ONE_KIND: &str = "Inside anything but list, either all values are number or string, \
                             mixed type is not supported";

/// What the value `anything-but` negates must be, as the refusal of an operand
/// that is none of those forms states it.
const ANYTHING_BUT_VALUE: &str =
    "Value of anything-but must be an array or single string/number value.";

/// Every row the rule is asserted on.
fn rows() -> Vec<Row> {
    vec![
        // READING 1: an object operand is a nested match expression, and one
        // naming nothing names no expression. The affix pair takes that form
        // (the case-folding match type under it), and so does `anything-but`.
        Row {
            case: "prefix handed an object that names no match type",
            pattern: r#"{"detail": {"region": [{"prefix": {}}]}}"#,
            reason: "Prefix expression name not found",
            read: r#"{"detail": {"region": [{"prefix": {}"#,
            stated: 1,
        },
        Row {
            case: "suffix handed an object that names no match type",
            pattern: r#"{"detail": {"fileName": [{"suffix": {}}]}}"#,
            reason: "Suffix expression name not found",
            read: r#"{"detail": {"fileName": [{"suffix": {}"#,
            stated: 1,
        },
        Row {
            // The same reading at a top-level field of the envelope, so the
            // position is a different one and the sentence is the same.
            case: "suffix handed an empty object on a top-level field",
            pattern: r#"{"source": [{"suffix": {}}]}"#,
            reason: "Suffix expression name not found",
            read: r#"{"source": [{"suffix": {}"#,
            stated: 1,
        },
        Row {
            case: "anything-but handed an object that names no match type",
            pattern: r#"{"detail": {"state": [{"anything-but": {}}]}}"#,
            reason: "Anything-But expression name not found",
            read: r#"{"detail": {"state": [{"anything-but": {}"#,
            stated: 1,
        },
        // READING 2: an operand that is no form the match type takes.
        Row {
            case: "anything-but handed null",
            pattern: r#"{"detail": {"state": [{"anything-but": null}]}}"#,
            reason: ANYTHING_BUT_VALUE,
            read: r#"{"detail": {"state": [{"anything-but": null"#,
            stated: 1,
        },
        Row {
            case: "anything-but handed a boolean",
            pattern: r#"{"detail": {"state": [{"anything-but": true}]}}"#,
            reason: ANYTHING_BUT_VALUE,
            read: r#"{"detail": {"state": [{"anything-but": true"#,
            stated: 1,
        },
        Row {
            case: "anything-but handed a boolean two objects in",
            pattern: r#"{"detail": {"inner": {"leaf": [{"anything-but": false}]}}}"#,
            reason: ANYTHING_BUT_VALUE,
            read: r#"{"detail": {"inner": {"leaf": [{"anything-but": false"#,
            stated: 1,
        },
        Row {
            // An object naming SEVERAL match types is no nested expression
            // either, and the reader has read the whole of it.
            case: "anything-but handed an object naming two match types",
            pattern: r#"{"detail": {"state": [{"anything-but": {"prefix": "a", "suffix": "b"}}]}}"#,
            reason: ANYTHING_BUT_VALUE,
            read: r#"{"detail": {"state": [{"anything-but": {"prefix": "a", "suffix": "b"}"#,
            stated: 1,
        },
        Row {
            case: "a wildcard nested under anything-but given a number",
            pattern: r#"{"detail": {"state": [{"anything-but": {"wildcard": 5}}]}}"#,
            reason: "Unsupported anything-but pattern: wildcard",
            read: r#"{"detail": {"state": [{"anything-but": {"wildcard": 5"#,
            stated: 1,
        },
        Row {
            case: "a wildcard nested under anything-but given a boolean",
            pattern: r#"{"detail": {"state": [{"anything-but": {"wildcard": true}}]}}"#,
            reason: "Unsupported anything-but pattern: wildcard",
            read: r#"{"detail": {"state": [{"anything-but": {"wildcard": true"#,
            stated: 1,
        },
        Row {
            // A nested match type `anything-but` negates in NO form is refused
            // the same way, naming the match type that was written.
            case: "a numeric nested under anything-but",
            pattern: r#"{"detail": {"amount": [{"anything-but": {"numeric": [">", 100]}}]}}"#,
            reason: "Unsupported anything-but pattern: numeric",
            read: r#"{"detail": {"amount": [{"anything-but": {"numeric": ["#,
            stated: 1,
        },
        // READING 3: the list of values `anything-but` negates.
        Row {
            case: "the list anything-but negates holding no value at all",
            pattern: r#"{"detail": {"state": [{"anything-but": []}]}}"#,
            reason: LIST_ONE_KIND,
            read: r#"{"detail": {"state": [{"anything-but": []"#,
            stated: 1,
        },
        Row {
            case: "a null in the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": [null]}]}}"#,
            reason: LIST_TOKEN,
            read: r#"{"detail": {"state": [{"anything-but": [null"#,
            stated: 2,
        },
        Row {
            case: "a boolean at the end of the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": ["retail", false]}]}}"#,
            reason: LIST_TOKEN,
            read: r#"{"detail": {"state": [{"anything-but": ["retail", false"#,
            stated: 2,
        },
        Row {
            case: "a nested list in the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": ["a", ["b"]]}]}}"#,
            reason: LIST_TOKEN,
            read: r#"{"detail": {"state": [{"anything-but": ["a", ["#,
            stated: 2,
        },
        Row {
            case: "a nested object in the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": [{"prefix": "a"}]}]}}"#,
            reason: LIST_TOKEN,
            read: r#"{"detail": {"state": [{"anything-but": [{"#,
            stated: 2,
        },
        Row {
            case: "a number after the strings in the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": ["a", "b", 7]}]}}"#,
            reason: LIST_ONE_KIND,
            read: r#"{"detail": {"state": [{"anything-but": ["a", "b", 7"#,
            stated: 2,
        },
        Row {
            case: "a string after the numbers in the list anything-but negates",
            pattern: r#"{"detail": {"state": [{"anything-but": [1, "b"]}]}}"#,
            reason: LIST_ONE_KIND,
            read: r##"{"detail": {"state": [{"anything-but": [1, ""##,
            stated: 2,
        },
    ]
}

/// The whole message a refused pattern must answer with: the opening, the reason,
/// and the source location of the position just past `read` — the text the reader
/// had to consume to find the fault — stated once for each reader that reports it.
/// The line and column are COMPUTED from that text rather than written down, and
/// the column counts characters from the start of the line the position falls on.
fn expected_message(row: &Row) -> String {
    let line = 1 + row.read.matches('\n').count();
    let last = row
        .read
        .rsplit_once('\n')
        .map_or(row.read, |(_, after)| after);
    let column = 1 + last.chars().count();
    let location =
        format!("\n at [Source: (String)\"{}\"; line: {line}, column: {column}]", row.pattern);
    format!(
        "Event pattern is not valid. Reason: {}{}",
        row.reason,
        location.repeat(row.stated)
    )
}

#[tokio::test]
async fn an_operand_the_reader_cannot_read_is_refused_for_the_construct_it_was_reading() {
    let router = emulator();
    let event = envelope();

    for row in rows() {
        // The row describes its own pattern, so a row that does not fails rather
        // than passing vacuously.
        assert!(
            row.pattern.starts_with(row.read),
            "case {:?}: the row's prefix {:?} must be a prefix of {:?}",
            row.case,
            row.read,
            row.pattern
        );
        let expected = expected_message(&row);
        // One reader words the refusal for every operation handed a pattern, so
        // the pre-flight check and the write answer the same message.
        for operation in ["TestEventPattern", "PutRule"] {
            let request = if operation == "TestEventPattern" {
                json!({ "EventPattern": row.pattern, "Event": event })
            } else {
                json!({ "Name": "refused-operand", "EventPattern": row.pattern })
            };
            let (status, body) = events(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {:?} on {operation}: expected HTTP 400, got {status} {body}",
                row.case
            );
            assert_eq!(
                error_code(&body),
                "InvalidEventPatternException",
                "case {:?} on {operation}: expected InvalidEventPatternException, got {body}",
                row.case
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {:?} on {operation}: expected {expected:?}, got {message:?}",
                row.case
            );
        }
        // A refused `PutRule` creates no rule.
        let (status, described) =
            events(&router, "DescribeRule", &json!({ "Name": "refused-operand" })).await;
        assert_eq!(
            status, 400,
            "case {:?}: a refused PutRule stores no rule, got {status} {described}",
            row.case
        );
    }
}

/// The forms each construct above DOES take are still admitted, so no refusal
/// above reaches a well-formed operand: the affix pair's nested case-folding
/// expression, the value and the list `anything-but` negates, and the nested
/// match types it negates.
#[tokio::test]
async fn the_forms_each_construct_takes_are_admitted() {
    let router = emulator();
    let event = envelope();

    // (case, the pattern, whether it matches the envelope above)
    let accepted: [(&str, Value, bool); 10] = [
        (
            "prefix given its nested case-folding expression",
            json!({ "detail": { "group": [{ "prefix": { "equals-ignore-case": "RE" } }] } }),
            true,
        ),
        (
            "suffix given its nested case-folding expression",
            json!({ "detail": { "group": [{ "suffix": { "equals-ignore-case": "AIL" } }] } }),
            true,
        ),
        (
            "anything-but given a single string",
            json!({ "detail": { "group": [{ "anything-but": "wholesale" }] } }),
            true,
        ),
        (
            "anything-but given a single number",
            json!({ "detail": { "group": [{ "anything-but": 5 }] } }),
            true,
        ),
        (
            "anything-but given a list of strings",
            json!({ "detail": { "group": [{ "anything-but": ["wholesale", ""] }] } }),
            true,
        ),
        (
            "anything-but given a list of numbers",
            json!({ "detail": { "group": [{ "anything-but": [5, 6] }] } }),
            true,
        ),
        (
            "anything-but negating a prefix",
            json!({ "detail": { "group": [{ "anything-but": { "prefix": "whole" } }] } }),
            true,
        ),
        (
            "anything-but negating a suffix",
            json!({ "detail": { "group": [{ "anything-but": { "suffix": "sale" } }] } }),
            true,
        ),
        (
            "anything-but negating a case-folded comparison",
            json!({
                "detail": { "group": [{ "anything-but": { "equals-ignore-case": "RETAIL" } }] }
            }),
            false,
        ),
        (
            // A wildcard IS negated where the operand is the text it compares
            // with: the refusals above are about the forms it is not negated in.
            "anything-but negating a wildcard given a string",
            json!({ "detail": { "group": [{ "anything-but": { "wildcard": "whole*" } }] } }),
            true,
        ),
    ];

    for (case, pattern, matches) in accepted {
        let pattern = pattern.to_string();
        let (status, body) = events(
            &router,
            "TestEventPattern",
            &json!({ "EventPattern": pattern, "Event": event }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the pattern to be admitted (HTTP 200), got {status} {body}"
        );
        let result = body.get("Result").and_then(Value::as_bool);
        assert_eq!(
            result,
            Some(matches),
            "case {case:?}: expected Result {matches}, got {body}"
        );
    }
}
