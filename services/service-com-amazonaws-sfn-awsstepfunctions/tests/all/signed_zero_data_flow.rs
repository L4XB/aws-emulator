// SPDX-License-Identifier: CC0-1.0

//! The SIGN a JSON number keeps while a state's data flows through `TestState`, driven
//! over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.TestState`) through the production router, so what is
//! asserted is the text a signed AWS SDK request observes.
//!
//! The rule under test: a JSON number in the state's data keeps its VALUE through every
//! data-flow stage the state reports, the sign of a negative zero included — negative zero
//! is a number of its own, not the zero it is spelled like, so a document the state carries
//! is never rewritten from one into the other. The figures beside it keep their own value
//! the same way: a whole number wider than a double holds keeps its digits and a fraction
//! is written as the shortest decimal that reads back as it.
//!
//! The rows differ along what the rule generalises over: where the signed zero sits in the
//! document (alone, a member of an object, an element of an array, nested under another
//! object), the form it was written in (with a fraction, with more fractional digits than
//! one, with an exponent), the figures written beside it, and the sign of the zero — a
//! positive zero written the same way stays the zero it is.
//!
//! The document under test is the state's own static `Result`, which is a document the
//! state BUILDS from the definition it was handed rather than one the request supplied as
//! text: a document supplied as text comes back in those bytes, which
//! `test_state_reported_detail` covers, so the rows here are the ones whose figures are
//! written by this service's own JSON writer.
//!
//! The harness (`Emulator`, `ROLE_ARN`) is the one `state_machine_lifecycle` builds;
//! `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{Emulator, ROLE_ARN};

/// `TestState`'s request body at the level that reports the whole data flow.
fn traced(definition: &str) -> Value {
    json!({
        "definition": definition,
        "input": "{}",
        "roleArn": ROLE_ARN,
        "inspectionLevel": "TRACE",
    })
}

/// The stages a `Pass` state's own result passes through, and the output it becomes: each
/// one carries the state's data as a JSON document, so the rule holds for all of them.
const RESULT_STAGES: &[&str] = &["result", "afterResultSelector", "afterResultPath"];

/// The TEXT one `inspectionData` stage carries.
fn stage(case: &str, answered: &Value, member: &str) -> String {
    answered
        .get("inspectionData")
        .and_then(|data| data.get(member))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected inspectionData.{member} in {answered:?}")
        })
        .to_string()
}

/// RULE: every stage of the data flow reports the state's data with each figure's own
/// value, a negative zero's sign included.
#[tokio::test]
async fn a_signed_zero_keeps_its_sign_through_every_data_flow_stage() {
    // (case, the Result the definition writes, the document every stage must carry)
    let rows: [(&str, &str, &str); 9] = [
        (
            // The recorded shape: a signed zero beside an integer wider than a double
            // holds, a whole number written as a fraction and a small fraction.
            "a signed zero beside figures of every other kind",
            r#"{"big":12345678901234567890,"f":1.0,"e":0.002,"neg":-0.0}"#,
            r#"{"big":12345678901234567890,"f":1.0,"e":0.002,"neg":-0.0}"#,
        ),
        (
            "a signed zero as the whole document",
            "-0.0",
            "-0.0",
        ),
        (
            "a signed zero written with more fractional digits than one",
            r#"{"neg":-0.00}"#,
            r#"{"neg":-0.0}"#,
        ),
        (
            "a signed zero written with an exponent",
            r#"{"neg":-0.0e0}"#,
            r#"{"neg":-0.0}"#,
        ),
        (
            "a signed zero as an element of an array",
            r#"[1.5,-0.0,2]"#,
            r#"[1.5,-0.0,2]"#,
        ),
        (
            "a signed zero nested under another object",
            r#"{"outer":{"inner":{"neg":-0.0}}}"#,
            r#"{"outer":{"inner":{"neg":-0.0}}}"#,
        ),
        (
            "two signed zeros and a zero of the other sign in one object",
            r#"{"a":-0.0,"b":0.0,"c":-0.0}"#,
            r#"{"a":-0.0,"b":0.0,"c":-0.0}"#,
        ),
        (
            // The other sign, written the same way: a zero that carries none keeps none.
            "a zero written as a fraction",
            r#"{"zero":0.0}"#,
            r#"{"zero":0.0}"#,
        ),
        (
            // And the whole number zero, which this service writes with the digits it
            // holds.
            "a zero written as a whole number",
            r#"{"zero":0}"#,
            r#"{"zero":0}"#,
        ),
    ];

    let emulator = Emulator::new();
    for (case, result, expected) in rows {
        let definition = format!(r#"{{"Type":"Pass","Result":{result},"End":true}}"#);
        let answered = emulator.ok("TestState", &traced(&definition)).await;
        for member in RESULT_STAGES {
            let actual = stage(case, &answered, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected inspectionData.{member} to carry {expected:?}, got \
                 {actual:?}"
            );
        }
        let actual = answered
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {answered:?}"))
            .to_string();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the output {expected:?}, got {actual:?}"
        );
    }
}

/// RULE, over the stage a state's data reaches through a FILTER rather than as the
/// state's own result: a `Task` whose mocked result carries a signed zero reports it with
/// its sign through the filter the state selects it with and the path it places it at.
#[tokio::test]
async fn a_signed_zero_selected_by_a_result_filter_keeps_its_sign() {
    let emulator = Emulator::new();

    const DEFINITION: &str = r#"{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"greet"},"ResultSelector":{"kept.$":"$.neg"},"End":true}"#;

    let mut request = traced(DEFINITION);
    request["mock"] = json!({ "result": r#"{"neg":-0.0,"other":1.0}"# });
    let answered = emulator.ok("TestState", &request).await;
    let case = "a mocked result whose selected member is a signed zero";
    // The filter BUILDS the document it selects into, so what it carries is written by
    // this service's own writer rather than echoed from the mock's bytes.
    for (member, expected) in [
        ("afterResultSelector", r#"{"kept":-0.0}"#),
        ("afterResultPath", r#"{"kept":-0.0}"#),
    ] {
        let actual = stage(case, &answered, member);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected inspectionData.{member} to carry {expected:?}, got {actual:?}"
        );
    }
}
