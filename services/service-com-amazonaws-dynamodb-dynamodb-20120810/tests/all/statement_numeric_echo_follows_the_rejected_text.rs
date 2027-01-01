// SPDX-License-Identifier: CC0-1.0

//! WHICH half of the numeric-conversion refusal a surface states when there is no text to name,
//! driven end to end over the surfaces a malformed `N` arrives on.
//!
//! THE RULE, one level above the recorded case (one `SELECT` whose `?` marker stands for an `N`
//! of no characters):
//!
//! > A text an `N` carries that denotes no number is refused 400 `ValidationException` with the
//! > fixed sentence "The parameter cannot be converted to a numeric value". The surface that names
//! > a text only where the request carried one — every surface that runs a PartiQL statement, for
//! > every value one carries —
//! > names the text behind a `: ` separator where
//! > the request carried one and ENDS the sentence where it carried none, so the decision is made
//! > from the rejected text itself rather than appended to every refusal; the item API's
//! > reads and writes, the BATCHED write among them, name a text
//! > with nothing to name behind the separator as the nothing it is, which is the form their own
//! > refusals keep.
//!
//! A text has nothing to name when it carries no characters, or only the blank between them.
//!
//! The rows span what the rule generalises over: the FORM the unreadable text takes (no
//! characters at all, a space, a word, an exponent marker with nothing behind it, two signs, a
//! hexadecimal spelling, two decimal points) and the SURFACE it arrives on — a `SELECT`'s
//! comparison, an `INSERT`'s value and an `UPDATE`'s assignment, each run on its own and inside a
//! transaction and a batch, beside the item-API positions that keep the separator: its two
//! single-item ones and the batched write's own put and delete positions.
//!
//! Every statement form carries a CONTROL that is SERVED with a well-formed parameter, and the
//! store is read back to show that nothing a refused statement named was written.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok, validation_envelope};
use crate::probe::refusal;
use crate::table_items::create_active_table;

/// The table every row addresses: `pk` (S) HASH and `sk` (N) RANGE, so a malformed `N` arrives
/// as a statement's operand and as an item-API key alike.
const TABLE: &str = "StatementNumericEcho";

/// The fixed half of the sentence, which is the WHOLE message where there is no text to name.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// The texts that denote no number this store can hold, spanning the forms such a text takes —
/// the text of NO characters among them, which is the one the rule turns on.
const UNREADABLE: [&str; 7] = ["", " ", "abc", "1e", "--1", "0x10", "1.2.3"];

/// The emulator holding [`TABLE`] with one item to address: `amt` is the number a refused
/// `UPDATE` must leave where it stands.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "p1"}, "sk": {"N": "1"}, "amt": {"N": "5"}}}),
    )
    .await;
    router
}

/// The seeded item as it stands right now.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "p1"}, "sk": {"N": "1"}}}),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// How many items the table holds, so a refused `INSERT` can be shown to have stored none.
async fn item_count(router: &MultiServiceRouter) -> u64 {
    ok(router, "Scan", json!({"TableName": TABLE}))
        .await
        .get("Count")
        .and_then(Value::as_u64)
        .unwrap_or_default()
}

/// The three statement forms a value rides into, each with the `?` marker one `Parameters` entry
/// fills: a comparison of a read, the value of an insert, and the assignment of an update.
fn statements() -> Vec<(&'static str, String)> {
    vec![
        (
            "a comparison of a SELECT",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = ?"),
        ),
        (
            "the value of an INSERT",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'fresh', 'sk': ?}}"),
        ),
        (
            "the assignment of an UPDATE",
            format!("UPDATE \"{TABLE}\" SET amt = ? WHERE pk = 'p1' AND sk = 1"),
        ),
    ]
}

/// RULE: on every statement surface the sentence names the text the request carried and ends
/// where it carried none, whatever form that text takes and whichever statement it rode in.
#[tokio::test]
async fn a_statement_names_the_text_it_could_not_convert_only_where_there_is_one() {
    let router = seeded().await;

    for text in UNREADABLE {
        // The whole message this surface states: the sentence alone where the request carried no
        // text to name — none at all, or only the blank between characters — and the sentence, its
        // separator and that text where it carried one.
        let expected = if text.trim().is_empty() {
            NOT_NUMERIC.to_string()
        } else {
            format!("{NOT_NUMERIC}: {text}")
        };

        for (position, statement) in statements() {
            let case = format!("the text {text:?} as {position}, run on its own");
            let stated = refusal(
                &router,
                &case,
                "ExecuteStatement",
                json!({"Statement": statement, "Parameters": [{"N": text}]}),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );

            // The same parameter inside a TRANSACTION, which refuses the whole request: the
            // clause is about the value the slot carried, so the sentence is the same one.
            let case = format!("the text {text:?} as {position}, inside a transaction");
            let stated = refusal(
                &router,
                &case,
                "ExecuteTransaction",
                json!({"TransactStatements": [
                    {"Statement": statement, "Parameters": [{"N": text}]},
                ]}),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );

            // And inside a BATCH, which reports the refusal in the slot that carried it.
            let case = format!("the text {text:?} as {position}, inside a batch");
            let batched = ok(
                &router,
                "BatchExecuteStatement",
                json!({"Statements": [
                    {"Statement": statement, "Parameters": [{"N": text}]},
                ]}),
            )
            .await;
            assert_eq!(
                batched["Responses"][0]["Error"]["Message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the slot to state {expected:?}, got {batched}"
            );
        }
    }

    // Nothing a refused statement named was written: the seeded number stands and no insert
    // stored a second item.
    let item = stored(&router).await;
    assert_eq!(
        item["amt"],
        json!({"N": "5"}),
        "case the seeded item: a refused UPDATE must leave the number where it stands, got \
         {item:?}"
    );
    let count = item_count(&router).await;
    assert_eq!(
        count, 1,
        "case the refused INSERTs: none of them may store an item, expected the one seeded item, \
         got {count}"
    );
}

/// RULE, the other side: the item API's single-item positions name a text of NO characters behind
/// the separator as the nothing it is — the surfaces differ in what they do when there is nothing
/// to introduce, and these keep the separator, inside the envelope each position words the clause
/// in.
#[tokio::test]
async fn the_item_api_names_a_text_of_no_characters_behind_the_separator() {
    let router = seeded().await;

    for text in UNREADABLE {
        let clause = format!("{NOT_NUMERIC}: {text}");
        // (the position, the operation, the request, the whole message that position states)
        let positions: Vec<(&str, &str, Value, String)> = vec![
            (
                "the key of a read",
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "p1"}, "sk": {"N": text}}}),
                clause.clone(),
            ),
            (
                "an attribute of an item a write stores",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "p1"}, "sk": {"N": "1"}, "amt": {"N": text}}}),
                validation_envelope(std::slice::from_ref(&clause)),
            ),
        ];
        for (position, operation, request, expected) in positions {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE on the BATCH WRITE, which states a clause on its own: `BatchWriteItem` states it with no
/// envelope, and it names the rejected text behind the separator exactly as the item API's own
/// reads and writes do — in the item a put stores and in the key a delete addresses alike — so a
/// text with nothing to name fills the variable half of the template with nothing.
#[tokio::test]
async fn a_batch_write_names_the_text_it_could_not_convert_behind_the_separator() {
    let router = seeded().await;

    // (the text an `N` carries, the whole message this surface answers it with) — written out
    // per row, so no row reads its expectation off the rule under test. The rows are the forms
    // of [`UNREADABLE`], the text of no characters and the one of only a blank among them.
    for (text, expected) in [
        ("", format!("{NOT_NUMERIC}: ")),
        (" ", format!("{NOT_NUMERIC}:  ")),
        ("abc", format!("{NOT_NUMERIC}: abc")),
        ("1e", format!("{NOT_NUMERIC}: 1e")),
        ("--1", format!("{NOT_NUMERIC}: --1")),
        ("0x10", format!("{NOT_NUMERIC}: 0x10")),
        ("1.2.3", format!("{NOT_NUMERIC}: 1.2.3")),
    ] {
        // (the position inside the batch, the request it rides in)
        let positions: Vec<(&str, Value)> = vec![
            (
                "the key of a delete",
                json!({"RequestItems": {TABLE: [
                    {"DeleteRequest": {"Key": {"pk": {"S": "p1"}, "sk": {"N": text}}}},
                ]}}),
            ),
            (
                "a key attribute of an item a put stores",
                json!({"RequestItems": {TABLE: [
                    {"PutRequest": {"Item": {"pk": {"S": "p1"}, "sk": {"N": text}}}},
                ]}}),
            ),
            (
                "a non-key attribute of an item a put stores",
                json!({"RequestItems": {TABLE: [
                    {"PutRequest": {"Item": {"pk": {"S": "p1"}, "sk": {"N": "2"},
                                             "amt": {"N": text}}}},
                ]}}),
            ),
            (
                "an entry beside a well-formed one",
                json!({"RequestItems": {TABLE: [
                    {"PutRequest": {"Item": {"pk": {"S": "p1"}, "sk": {"N": "3"}}}},
                    {"PutRequest": {"Item": {"pk": {"S": "p1"}, "sk": {"N": "4"},
                                             "amt": {"N": text}}}},
                ]}}),
            ),
        ];
        for (position, request) in positions {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, "BatchWriteItem", request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // Nothing a refused batch named was written: the seeded item stands and no entry of any
    // refused batch stored a second one.
    let item = stored(&router).await;
    assert_eq!(
        item["amt"],
        json!({"N": "5"}),
        "case the seeded item: a refused batch must leave the number where it stands, got {item:?}"
    );
    let count = item_count(&router).await;
    assert_eq!(
        count, 1,
        "case the refused batches: none of them may store an item, expected the one seeded item, \
         got {count}"
    );
}

/// The CONTROL: a well-formed parameter is SERVED in every one of those statement forms, so the
/// rows above are about the text the request carried and not about the statements themselves.
#[tokio::test]
async fn a_well_formed_parameter_is_served_in_every_statement_form() {
    let router = seeded().await;

    // (the case, the statement, the parameter it binds)
    for (case, statement, parameter) in [
        (
            "a comparison of a SELECT",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = ?"),
            "1",
        ),
        (
            "the value of an INSERT",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'fresh', 'sk': ?}}"),
            "2",
        ),
        (
            "the assignment of an UPDATE",
            format!("UPDATE \"{TABLE}\" SET amt = ? WHERE pk = 'p1' AND sk = 1"),
            "9",
        ),
    ] {
        let answered = ok(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement, "Parameters": [{"N": parameter}]}),
        )
        .await;
        assert!(
            answered.is_object(),
            "case {case:?}: a well-formed parameter is served, got {answered}"
        );
    }

    // The two writes above really ran: the inserted item is readable and the assignment stands.
    let inserted = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "fresh"}, "sk": {"N": "2"}}}),
    )
    .await;
    assert_eq!(
        inserted["Item"]["sk"],
        json!({"N": "2"}),
        "case the served INSERT: the item it names must be readable, got {inserted}"
    );
    let item = stored(&router).await;
    assert_eq!(
        item["amt"],
        json!({"N": "9"}),
        "case the served UPDATE: the assignment must stand, got {item:?}"
    );
}
