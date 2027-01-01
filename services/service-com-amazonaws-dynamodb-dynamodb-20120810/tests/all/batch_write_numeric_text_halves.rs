// SPDX-License-Identifier: CC0-1.0

//! The two HALVES of the numeric-conversion sentence as the BATCHED WRITE states it, over every
//! position a value reaches that surface in.
//!
//! THE RULE: a text an `N` carries that denotes no number is refused with that class's fixed text
//! ("The parameter cannot be converted to a numeric value"), and the clause that INTRODUCES the
//! rejected text names the text behind its separator whatever that text is — the separator belongs
//! to the fixed half of the template, so a text with no characters to introduce fills the variable
//! half with nothing rather than earning a second sentence. The clause is stated on its OWN,
//! outside the `<N> validation error(s) detected: `
//! envelope, because the value is a member of the `RequestItems` entry that carried it rather
//! than of the request the validator was handed.
//!
//! WHICH of the two forms a surface states is a property of that surface, the way the envelope
//! and the rendering of a duplicate collection already are: the item API's reads and writes, the
//! batched write among them, name the nothing behind the separator
//! (`tests/all/refusal_sentence_halves.rs` drives the single-item positions), while the statement
//! surface ends the sentence at its fixed half.
//!
//! The rows span what the rule generalises over: the FORM the unreadable text takes (no
//! characters, only the blank between characters, a word, a bare sign, two decimal points, a
//! hexadecimal spelling, an exponent with no mantissa) and the POSITION it arrives in — the DEPTH
//! this suite adds to the surface's table in `tests/all/statement_numeric_echo_follows_the_rejected_text.rs`:
//! a put item's key attribute, a plain attribute of that item, a member of a number set, an `N`
//! nested in a list, an `N` nested in a map, and the key a delete request addresses, every one of
//! them an element of the same `RequestItems` map.
//!
//! The refused batches are read back as having stored nothing, and only then is a control that IS
//! a number driven through every one of those positions, so no row passes by the surface refusing
//! everything and no served write can stand in for a refused one.
//!
//! The numeric rules themselves are DynamoDB's documented ones for the `N` datatype
//! (`smithy_query(query="shape",shape="com.amazonaws.dynamodb#AttributeValue")` types `N` as a
//! string-encoded number); the refusal prose is recorded behaviour, which is why this suite pins
//! the WORDING a client matches on rather than only the status.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, error_code, message, ok};

/// The fixed text of the numeric-conversion class, whole and verbatim.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// The table every row writes into: `pk` (S) HASH, `sk` (N) RANGE, so a number arrives as a key
/// as well as as a plain attribute.
const TABLE: &str = "BatchWriteNumericHalves";

/// The partition the rows address, so one read reaches whatever any of them stored.
const PARTITION: &str = "one";

/// One `RequestItems` map carrying a single write request for [`TABLE`].
fn request_items(write: Value) -> Value {
    json!({"RequestItems": {TABLE: [write]}})
}

/// The positions an `N` text reaches the batched write in, each as the whole `RequestItems` map
/// the request carries.
///
/// Every put addresses a sort key of its own, so a SERVED row of this table stores an item of its
/// own rather than overwriting the row before it.
fn positions(text: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "a key attribute of the item a put stores",
            request_items(json!({"PutRequest": {"Item": {
                "pk": {"S": PARTITION}, "sk": {"N": text},
            }}})),
        ),
        (
            "a plain attribute of the item a put stores",
            request_items(json!({"PutRequest": {"Item": {
                "pk": {"S": PARTITION}, "sk": {"N": "2"}, "v": {"N": text},
            }}})),
        ),
        (
            "a member of a number set that item carries",
            request_items(json!({"PutRequest": {"Item": {
                "pk": {"S": PARTITION}, "sk": {"N": "3"}, "v": {"NS": [text]},
            }}})),
        ),
        (
            "an N nested in a list that item carries",
            request_items(json!({"PutRequest": {"Item": {
                "pk": {"S": PARTITION}, "sk": {"N": "4"}, "v": {"L": [{"N": text}]},
            }}})),
        ),
        (
            "an N nested in a map that item carries",
            request_items(json!({"PutRequest": {"Item": {
                "pk": {"S": PARTITION}, "sk": {"N": "5"}, "v": {"M": {"inner": {"N": text}}},
            }}})),
        ),
        (
            "the key a delete request addresses",
            request_items(json!({"DeleteRequest": {"Key": {
                "pk": {"S": PARTITION}, "sk": {"N": text},
            }}})),
        ),
    ]
}

/// The message `request` is refused with, asserted a 400 `ValidationException` first so any other
/// answer is reported as itself.
async fn refusal(router: &MultiServiceRouter, case: &str, request: Value) -> String {
    let (status, body) = call(router, "BatchWriteItem", request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
    );
    message(&body)
}

/// How many items the table holds right now, so a refused batch can be shown to have stored none
/// and a served one to have stored its own.
///
/// `Count` is asserted to be REPORTED: a scan that stopped reporting it would otherwise read as a
/// table holding nothing.
async fn item_count(router: &MultiServiceRouter) -> u64 {
    let scanned = ok(router, "Scan", json!({"TableName": TABLE})).await;
    scanned
        .get("Count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("case the store read-back: a scan reports Count, got {scanned}"))
}

/// RULE: the batched write states the fixed text of the class and names the rejected text behind
/// the separator, in every position a value reaches it.
#[tokio::test]
async fn the_batched_write_names_a_rejected_text_behind_the_separator() {
    let router = crate::emulator::emulator();
    crate::table_items::create_active_table(
        &router,
        TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;

    // (the text an `N` carries, the whole message it earns). The separator belongs to the fixed
    // half of the template, so a text with no characters — and one that is only the blank between
    // characters — is named behind it as the nothing it is.
    let rows: Vec<(String, String)> = vec![
        (String::new(), format!("{NOT_NUMERIC}: ")),
        (" ".to_string(), format!("{NOT_NUMERIC}:  ")),
        ("abc".to_string(), format!("{NOT_NUMERIC}: abc")),
        ("-".to_string(), format!("{NOT_NUMERIC}: -")),
        ("1.2.3".to_string(), format!("{NOT_NUMERIC}: 1.2.3")),
        ("0x10".to_string(), format!("{NOT_NUMERIC}: 0x10")),
        ("e2".to_string(), format!("{NOT_NUMERIC}: e2")),
    ];

    for (text, expected) in rows {
        for (position, request) in positions(&text) {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // Nothing a refused batch carried was written, read BEFORE any control is served so no served
    // write can stand in for a refused one.
    let refused = item_count(&router).await;
    assert_eq!(
        refused, 0,
        "case the refused batches: none of them may store an item, got {refused}"
    );

    // The control: a text that IS a number is served in every one of those positions, so the rows
    // above are refused for the text they carried and not for the request around it.
    for (position, request) in positions("1") {
        let (status, body) = call(&router, "BatchWriteItem", request).await;
        assert_eq!(
            status, 200,
            "case a number as {position}: it is served, got {status} with {body}"
        );
    }
    // Those served puts are in the store: four of the five sort keys they wrote, the fifth being
    // the one the delete of the same table addressed last.
    let served = item_count(&router).await;
    assert_eq!(
        served, 4,
        "case the served controls: their puts are stored and only the deleted key is gone, got \
         {served}"
    );
}
