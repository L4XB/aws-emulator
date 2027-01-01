// SPDX-License-Identifier: CC0-1.0

//! The SET this service's own check of the returned-values member states, and the spelling it
//! states it in.
//!
//! THE RULE UNDER TEST: the admissible set a refusal's constraint clause ends with is the set as
//! the SERVICE words it, which is a property of the service's sentence and not of the model. The
//! member a single-item write and a keyed update name the report they want under is one this
//! service checks itself, and the clause that check states names the set
//! `[ALL_OLD, UPDATED_OLD, ALL_NEW, <updated>, NONE]` — the spellings
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#ReturnValue")` declares
//! (`NONE ALL_OLD UPDATED_OLD ALL_NEW UPDATED_NEW`), read out with the value that reports nothing
//! LAST rather than first, and the value that reports the updated attributes spelled PER
//! OPERATION: the single-item writes print the service's own `UPDATE_NEW` for it, the keyed
//! UPDATE the member's declared `UPDATED_NEW`. A
//! value the set does not list — a declared spelling in another case, a prefix of one, one with a
//! trailing space — is refused by that very sentence, and so is the listed spelling the enum does
//! not declare: what the sentence names is the set the service PRINTS, not the set the API
//! accepts.
//!
//! The rows differ along what the rule generalises over: WHICH operation carries the member (a
//! single-item put, a single-item delete, a keyed update) and HOW the value sits outside the
//! enum (a declared value in another case, a prefix of one, a declared value with trailing space,
//! a value nothing like one).
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`; the clause's FORM (the requirement alone, with neither the
//! member path nor the rejected value) and where it stands among the other report members are
//! `request_shape_choice_refusal_wording.rs`'s and `recorded_refusal_templates.rs`'s subject.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, validation_envelope};
use crate::table_items::create_active_table;

/// The table every row addresses.
const TABLE: &str = "ReturnValuesStatedSet";

/// The clause the single-item WRITES state for the member: the requirement alone, over the set
/// those operations print — with `UPDATE_NEW` for the value that reports the updated attributes.
const WRITE_CLAUSE: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                            [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]";

/// The same clause as the keyed UPDATE states it, which prints the member's DECLARED spelling of
/// that value: one member, two operations, two sentences.
const UPDATE_CLAUSE: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                             [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]";

/// The operations that carry the member, each with a well-formed request for `TABLE` so the only
/// thing a row can be refused for is the value it names the member with.
fn requests(value: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "one"}}, "ReturnValues": value}),
        ),
        (
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}}, "ReturnValues": value}),
        ),
        (
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}}, "ReturnValues": value}),
        ),
    ]
}

/// RULE: every value outside the member's declared enum — the spelling either clause itself lists
/// included — is refused 400 `ValidationException` with that check's own sentence, over the set
/// the operation that carried the member states.
#[tokio::test]
async fn a_value_outside_the_declared_enum_is_refused_over_the_set_the_service_states() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    for (case, value) in [
        ("the spelling the writes list that the enum does not declare", "UPDATE_NEW"),
        ("a declared value in another case", "updated_new"),
        ("a prefix of a declared value", "UPDATED"),
        ("a declared value with trailing space", "ALL_NEW "),
        ("a value nothing like a declared one", "BOGUS"),
    ] {
        for (operation, request) in requests(value) {
            let (status, answered) = call(&router, operation, request).await;
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?} ({operation}, {value:?}): expected 400 ValidationException, got \
                 {status} with {answered}"
            );
            let expected = validation_envelope(&[match operation {
                "UpdateItem" => UPDATE_CLAUSE.to_string(),
                _ => WRITE_CLAUSE.to_string(),
            }]);
            let stated = message(&answered);
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}, {value:?}): expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE: the set the clause states is the service's own wording, so each spelling the member's
/// enum DECLARES is served by the keyed update that admits all five declared values, and reports
/// what that value asks for, as do the two a single-item write admits — the one the clause lists
/// instead of a declared spelling is refused by the test above.
///
/// Each row gets an ITEM of its own, seeded with the same pre-image, so no row reads what another
/// wrote and the report asserted is the one that row's own value asks for.
#[tokio::test]
async fn every_value_the_enum_declares_is_served_and_reports_what_it_asks_for() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // A keyed update "recognizes" all five (`UpdateItem$ReturnValues`): "NONE - If ReturnValues
    // is not specified, or if its value is NONE, then nothing is returned", "ALL_OLD - Returns
    // all of the attributes of the item, as they appeared before the UpdateItem operation",
    // "UPDATED_OLD - Returns only the updated attributes, as they appeared before", "ALL_NEW -
    // Returns all of the attributes of the item, as they appear after" and "UPDATED_NEW -
    // Returns only the updated attributes, as they appear after". A single-item put and delete
    // "do not recognize any values other than NONE or ALL_OLD" (`PutItem$ReturnValues`,
    // `DeleteItem$ReturnValues`), which is their own rule and not this one, so they are driven
    // with the two they admit, each reporting the item the write replaced or removed.
    //
    // (the operation, the declared value, the `Attributes` the answer must report)
    let rows: Vec<(&str, &str, Option<Value>)> = vec![
        ("UpdateItem", "NONE", None),
        ("UpdateItem", "ALL_OLD", Some(json!({"n": {"N": "1"}}))),
        ("UpdateItem", "UPDATED_OLD", Some(json!({"n": {"N": "1"}}))),
        ("UpdateItem", "ALL_NEW", Some(json!({"n": {"N": "2"}}))),
        ("UpdateItem", "UPDATED_NEW", Some(json!({"n": {"N": "2"}}))),
        ("PutItem", "NONE", None),
        ("PutItem", "ALL_OLD", Some(json!({"n": {"N": "1"}}))),
        ("DeleteItem", "NONE", None),
        ("DeleteItem", "ALL_OLD", Some(json!({"n": {"N": "1"}}))),
    ];

    for (operation, value, reported) in rows {
        // One key per row, seeded with the pre-image every row shares.
        let key = format!("{operation}-{value}");
        let (status, seeded) = call(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": key}, "n": {"N": "1"}}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {operation} with {value:?}: the row's item must be seeded, got {status} with \
             {seeded}"
        );

        // The write each operation makes to that item: the update sets the attribute through an
        // `#alias`, so no attribute name of this suite's can collide with a reserved word; the
        // put replaces the whole item and the delete removes it.
        let request = match operation {
            "UpdateItem" => json!({"TableName": TABLE, "Key": {"pk": {"S": key}},
                                   "UpdateExpression": "SET #attr = :two",
                                   "ExpressionAttributeNames": {"#attr": "n"},
                                   "ExpressionAttributeValues": {":two": {"N": "2"}},
                                   "ReturnValues": value}),
            "PutItem" => json!({"TableName": TABLE,
                                "Item": {"pk": {"S": key}, "n": {"N": "2"}},
                                "ReturnValues": value}),
            _ => json!({"TableName": TABLE, "Key": {"pk": {"S": key}},
                        "ReturnValues": value}),
        };
        let (status, answered) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {operation} with the declared value {value:?}: expected it served, got {status} \
             with {answered}"
        );

        // What the value asks to be reported: the whole item for the two that answer every
        // attribute (the key included), the changed attribute alone for the two that answer only
        // what the update touched, and no member at all for `NONE`.
        let expected = reported.map(|mut attributes| {
            if matches!(value, "ALL_OLD" | "ALL_NEW") {
                attributes["pk"] = json!({"S": key});
            }
            attributes
        });
        assert_eq!(
            answered.get("Attributes").cloned(),
            expected,
            "case {operation} with {value:?}: expected the report {expected:?}, got {answered}"
        );
    }
}
