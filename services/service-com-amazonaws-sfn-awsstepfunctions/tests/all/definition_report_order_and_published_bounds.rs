// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for three rules of the ONE walk a definition is judged by, driven
//! over this service's own wire protocol through the production `MultiServiceRouter`, so
//! what is asserted is what a signed SDK request observes:
//!
//! 1. every problem found in ONE state BY THE SAME PASS over the definition is reported in
//!    the order the SUBMITTED definition writes the member it is located at — whichever
//!    rule of that pass found it, since the rules are read one after another and that order
//!    is the service's own (what the document's own nodes earn is reported before what the
//!    transition graph earns, whichever member each sits at: `definition_validation_passes`
//!    is where that rule is pinned);
//! 2. a figure the language publishes a CEILING for is held to it wherever the schema
//!    declares that figure, exactly as one with a published floor is — an `ItemBatcher`
//!    bounds a batch by the bytes one child workflow execution's input carries;
//! 3. a `Task` state whose `Resource` names a call that cannot be made without members
//!    declares the payload template that builds that call's request, and a name the
//!    language RESERVES is no name a state can assign a variable under.
//!
//! Every row is a definition submitted as TEXT rather than as a built document: what the
//! first rule is about is the order the member names are written in, which a parse that
//! sorts them would not keep.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    reserved_variable_name_message, RESERVED_VARIABLE_NAME, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// One diagnostic as the tables below state it: where it sits in the document, and what
/// it says there.
type Located = (&'static str, String);

/// The ordering table: the case, the definition as submitted, and the located diagnostics
/// it earns, in order.
type OrderRows = Vec<(&'static str, &'static str, Vec<Located>)>;

/// The bound table: the case, the object under test, and the diagnostic it earns, if any.
type BoundRows = Vec<(&'static str, String, Option<Located>)>;

/// The name table: the case, the definition, and the `(code, location, message)` triples
/// it earns.
type NameRows = Vec<(&'static str, String, Vec<(String, String, String)>)>;

/// What `ValidateStateMachineDefinition` reports for `definition`, as the pairs
/// `(location, message)` of the diagnostics that are located somewhere in the document,
/// in the order they are reported.
///
/// A diagnostic bound to no position — a workflow with no terminal state — says nothing
/// about where in the document it sits, so it is left out of a reading that is about
/// WHERE things are reported.
async fn located(emulator: &Emulator, case: &str, definition: &str) -> Vec<(String, String)> {
    let reported = validate(emulator, case, &json!({ "definition": definition })).await;
    diagnostics(&reported)
        .iter()
        .filter_map(|diagnostic| {
            let location = diagnostic.get("location").and_then(Value::as_str)?;
            let message = diagnostic
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("<no message>");
            Some((location.to_string(), message.to_string()))
        })
        .collect()
}

/// Every code the validation reported for `definition`, paired with where it was found.
async fn coded(emulator: &Emulator, case: &str, definition: &str) -> Vec<(String, String, String)> {
    let reported = validate(emulator, case, &json!({ "definition": definition })).await;
    diagnostics(&reported)
        .iter()
        .map(|diagnostic| {
            let member = |name: &str| {
                diagnostic
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string()
            };
            (member("code"), member("location"), member("message"))
        })
        .collect()
}

/// That `CreateStateMachine` refuses `definition` too, quoting the same problem: one walk
/// answers both, so a definition the validation reports as FAILING is one no create
/// deploys.
async fn refused(emulator: &Emulator, case: &str, name: &str, definition: &str) -> String {
    let (status, body) = emulator
        .call(
            "CreateStateMachine",
            &json!({ "name": name, "definition": definition, "roleArn": ROLE_ARN }),
        )
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {body:?}"
    );
    string(&body, "message")
}

/// That `CreateStateMachine` deploys `definition`, which is what makes each table about
/// the bound rather than about the member it is written at.
async fn admitted(emulator: &Emulator, case: &str, name: &str, definition: &str) {
    let (status, body) = emulator
        .call(
            "CreateStateMachine",
            &json!({ "name": name, "definition": definition, "roleArn": ROLE_ARN }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the definition to be deployed, got {status} with {body:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 1: one state's problems are reported as the document writes its members
// ---------------------------------------------------------------------------

/// The problems one state earns from ONE pass over the definition are reported in the
/// order the submitted definition writes the members they are located at, whichever rule
/// of that pass found each of them.
///
/// The rows differ along the members at stake (a `Resource`, a bounded figure, the two
/// ways a `Choice` state names a transition, a `Catch` catcher's own), along WHICH rules
/// found them (a request with no template, a figure below its floor, a transition target
/// no state declares) and along the order the document writes them in: each pair of rows
/// is one definition with its two offending members written the other way round, so what
/// decides the order within a pass is the document and nothing else. The last pair is the
/// exception that states the pass rule: a schema finding and a transition-graph finding of
/// one state keep their passes' order however the document writes the two members.
#[tokio::test]
async fn one_states_problems_follow_the_order_the_document_writes_its_members_in() {
    let emulator = Emulator::new();

    // (case, the definition AS SUBMITTED, the located diagnostics it earns, in order)
    let rows: OrderRows = vec![
        (
            "a Task whose Resource is written before its bounded figure",
            r#"{"StartAt":"A","States":{"A":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","TimeoutSeconds":0,"End":true}}}"#,
            vec![
                (
                    "/States/A/Resource",
                    "Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke"
                        .to_string(),
                ),
                ("/States/A/TimeoutSeconds", "Minimum value is 1".to_string()),
            ],
        ),
        (
            "the same two members written the other way round",
            r#"{"StartAt":"A","States":{"A":{"Type":"Task","TimeoutSeconds":0,"Resource":"arn:aws:states:::lambda:invoke","End":true}}}"#,
            vec![
                ("/States/A/TimeoutSeconds", "Minimum value is 1".to_string()),
                (
                    "/States/A/Resource",
                    "Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke"
                        .to_string(),
                ),
            ],
        ),
        (
            "a Choice state whose Choices are written before its Default",
            r#"{"StartAt":"A","States":{"A":{"Type":"Choice","Choices":[{"Variable":"$.x","BooleanEquals":true,"Next":"Q"}],"Default":"R"}}}"#,
            vec![
                (
                    "/States/A/Choices[0]/Next",
                    "Missing 'Next' target: Q".to_string(),
                ),
                ("/States/A/Default", "Missing 'Next' target: R".to_string()),
            ],
        ),
        (
            "the same Choice state with its Default written first",
            r#"{"StartAt":"A","States":{"A":{"Type":"Choice","Default":"R","Choices":[{"Variable":"$.x","BooleanEquals":true,"Next":"Q"}]}}}"#,
            vec![
                ("/States/A/Default", "Missing 'Next' target: R".to_string()),
                (
                    "/States/A/Choices[0]/Next",
                    "Missing 'Next' target: Q".to_string(),
                ),
            ],
        ),
        (
            "a Task whose Resource is written before its Catch",
            r#"{"StartAt":"A","States":{"A":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Catch":[{"ErrorEquals":["States.ALL"],"Next":"Gone"}],"End":true}}}"#,
            vec![
                (
                    "/States/A/Resource",
                    "Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke"
                        .to_string(),
                ),
                (
                    "/States/A/Catch[0]/Next",
                    "Missing 'Next' target: Gone".to_string(),
                ),
            ],
        ),
        (
            // The same two members the other way round: these two findings belong to
            // DIFFERENT passes — the `Resource` is what the state's own schema says, the
            // `Catch` target what the transition graph does — so the document's order does
            // not decide between them and the schema finding keeps the first place.
            "the same Task with its Catch written first",
            r#"{"StartAt":"A","States":{"A":{"Type":"Task","Catch":[{"ErrorEquals":["States.ALL"],"Next":"Gone"}],"Resource":"arn:aws:states:::lambda:invoke","End":true}}}"#,
            vec![
                (
                    "/States/A/Resource",
                    "Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke"
                        .to_string(),
                ),
                (
                    "/States/A/Catch[0]/Next",
                    "Missing 'Next' target: Gone".to_string(),
                ),
            ],
        ),
    ];

    for (case, definition, expected) in rows {
        let reported = located(&emulator, case, definition).await;
        let wanted: Vec<(String, String)> = expected
            .into_iter()
            .map(|(location, message)| (location.to_string(), message))
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the diagnostics {wanted:?}, got {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: a published ceiling is held wherever the schema declares the figure
// ---------------------------------------------------------------------------

/// A DISTRIBUTED `Map` state whose `ItemBatcher` is `batcher`, as text.
fn batched(batcher: &str) -> String {
    format!(
        r#"{{"StartAt":"Batch","States":{{"Batch":{{"Type":"Map","ItemBatcher":{batcher},"ItemProcessor":{{"ProcessorConfig":{{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"}},"StartAt":"P","States":{{"P":{{"Type":"Pass","End":true}}}}}},"End":true}}}}}}"#
    )
}

/// The bytes an `ItemBatcher` may bound one batch by, as the member's own documentation
/// publishes it ("Specify the maximum size of a batch in bytes, up to 262,144 bytes"),
/// and the sentence a figure past it earns.
///
/// Spelled literally here rather than read off the service, so this suite fails if the
/// bound or the sentence is reworded.
const MAX_BATCH_INPUT_BYTES: i64 = 262_144;

/// A batch bounded at both ends of what the language publishes for it is deployed, and
/// one figure past either end is refused where the definition is submitted — the same
/// rule, at both ends, wherever the schema declares such a figure.
///
/// The rows differ along the figure (the bytes a batch carries, the items it carries),
/// which end is at stake, and whether the figure sits ON the bound, one past it, or well
/// past it; the `*Path` row carries no figure at all, since what reads one from the
/// state's data is judged when the state RUNS.
#[tokio::test]
async fn a_batch_is_held_to_the_bounds_the_language_publishes() {
    let emulator = Emulator::new();

    // (case, the ItemBatcher, the diagnostic it earns at that member, if any)
    let rows: BoundRows = vec![
        (
            "a batch of as many bytes as the language publishes",
            format!(r#"{{"MaxInputBytesPerBatch":{MAX_BATCH_INPUT_BYTES}}}"#),
            None,
        ),
        (
            "a batch of one byte past the published ceiling",
            format!(r#"{{"MaxInputBytesPerBatch":{}}}"#, MAX_BATCH_INPUT_BYTES + 1),
            Some((
                "/States/Batch/ItemBatcher/MaxInputBytesPerBatch",
                format!("Maximum value is {MAX_BATCH_INPUT_BYTES}"),
            )),
        ),
        (
            "a batch of far more bytes than the published ceiling",
            format!(r#"{{"MaxInputBytesPerBatch":{}}}"#, MAX_BATCH_INPUT_BYTES * 4),
            Some((
                "/States/Batch/ItemBatcher/MaxInputBytesPerBatch",
                format!("Maximum value is {MAX_BATCH_INPUT_BYTES}"),
            )),
        ),
        (
            "a batch of one byte, the smallest the language admits",
            r#"{"MaxInputBytesPerBatch":1}"#.to_string(),
            None,
        ),
        (
            "a batch of no bytes at all",
            r#"{"MaxInputBytesPerBatch":0}"#.to_string(),
            Some((
                "/States/Batch/ItemBatcher/MaxInputBytesPerBatch",
                "Minimum value is 1".to_string(),
            )),
        ),
        (
            "a batch of no items at all",
            r#"{"MaxItemsPerBatch":0}"#.to_string(),
            Some((
                "/States/Batch/ItemBatcher/MaxItemsPerBatch",
                "Minimum value is 1".to_string(),
            )),
        ),
        (
            "a batch of as many items as a batch of bytes may hold",
            format!(r#"{{"MaxItemsPerBatch":{MAX_BATCH_INPUT_BYTES}}}"#),
            None,
        ),
        (
            "a batch whose size is READ from the state's data",
            format!(
                r#"{{"MaxInputBytesPerBatchPath":"$.bytes","BatchInput":{{"size":{}}}}}"#,
                MAX_BATCH_INPUT_BYTES * 4
            ),
            None,
        ),
    ];

    for (index, (case, batcher, expected)) in rows.into_iter().enumerate() {
        let definition = batched(&batcher);
        let reported = located(&emulator, case, &definition).await;
        let name = format!("batch-bound-{index}");
        match expected {
            Some((location, message)) => {
                let wanted = vec![(location.to_string(), message.clone())];
                assert_eq!(
                    reported, wanted,
                    "case {case:?}: expected the diagnostics {wanted:?}, got {reported:?}"
                );
                let refusal = refused(&emulator, case, &name, &definition).await;
                assert!(
                    refusal.contains(&message) && refusal.contains(location),
                    "case {case:?}: expected the refusal to state {message:?} at {location:?}, \
                     got {refusal:?}"
                );
            }
            None => {
                assert!(
                    reported.is_empty(),
                    "case {case:?}: expected no diagnostic, got {reported:?}"
                );
                admitted(&emulator, case, &name, &definition).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: a call with required members needs the template that builds it
// ---------------------------------------------------------------------------

/// A `Task` state whose `Resource` names a call that cannot be made without members owes
/// the payload template that builds that call's request, located at the `Resource` that
/// named the work; one whose work is a worker's or a function invoked directly owes none.
///
/// The rows differ along the integration (which service, which operation, which family),
/// along whether the state writes a template at all and along the FORM the `Resource`
/// takes — an activity and a function ARN each pass their input on as the request, so
/// neither owes a template.
#[tokio::test]
async fn a_task_whose_call_requires_members_owes_the_request_that_carries_them() {
    let emulator = Emulator::new();

    // (case, the members of the Task state beside its Type, whether a template is owed)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an optimized Lambda invocation with no template",
            r#""Resource":"arn:aws:states:::lambda:invoke""#.to_string(),
            true,
        ),
        (
            "an optimized Lambda invocation that builds its request",
            r#""Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"f"}"#
                .to_string(),
            false,
        ),
        (
            "an Amazon SQS send with no template",
            r#""Resource":"arn:aws:states:::sqs:sendMessage""#.to_string(),
            true,
        ),
        (
            "an Amazon DynamoDB write with no template",
            r#""Resource":"arn:aws:states:::dynamodb:putItem""#.to_string(),
            true,
        ),
        (
            "a nested execution started with the callback pattern and no template",
            r#""Resource":"arn:aws:states:::states:startExecution.waitForTaskToken""#.to_string(),
            true,
        ),
        (
            "the AWS SDK family's spelling of the same Amazon SNS publish",
            r#""Resource":"arn:aws:states:::aws-sdk:sns:publish""#.to_string(),
            true,
        ),
        (
            "an activity, whose work a worker answers",
            r#""Resource":"arn:aws:states:us-west-2:000000000000:activity:work""#.to_string(),
            false,
        ),
        (
            "a function invoked directly by its ARN",
            r#""Resource":"arn:aws:lambda:us-west-2:000000000000:function:f""#.to_string(),
            false,
        ),
    ];

    for (index, (case, members, owed)) in rows.into_iter().enumerate() {
        let definition = format!(
            r#"{{"StartAt":"A","States":{{"A":{{"Type":"Task",{members},"End":true}}}}}}"#
        );
        let resource = serde_json::from_str::<Value>(&definition)
            .ok()
            .and_then(|parsed| {
                parsed
                    .pointer("/States/A/Resource")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| panic!("case {case:?}: the row declares a Resource"));
        let reported = located(&emulator, case, &definition).await;
        let name = format!("owed-request-{index}");
        if owed {
            let wanted = vec![(
                "/States/A/Resource".to_string(),
                format!("Parameters field is required for resource ARN: {resource}"),
            )];
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected the diagnostics {wanted:?}, got {reported:?}"
            );
            let refusal = refused(&emulator, case, &name, &definition).await;
            assert!(
                refusal.contains(&format!(
                    "Parameters field is required for resource ARN: {resource}"
                )),
                "case {case:?}: expected the refusal to state the template the call owes, got \
                 {refusal:?}"
            );
        } else {
            assert!(
                reported.is_empty(),
                "case {case:?}: expected no diagnostic, got {reported:?}"
            );
            admitted(&emulator, case, &name, &definition).await;
        }
    }
}

/// A state that assigns a variable under a name the language RESERVES is reported as the
/// reserved name it is — the service's own code for it, the STATE as its location, and a
/// sentence naming the term as the language reads it — and a name the language cannot
/// read as a variable at all keeps the sentence about its characters.
///
/// The rows differ along WHERE the block of assignments sits (a state's own, a `Catch`
/// catcher's, a `Choice` rule's), along how the key is written (as a literal, as the
/// reference field a JSONPath state reads a path at) and along what is wrong with the
/// name — reserved, malformed, or nothing at all.
#[tokio::test]
async fn a_state_cannot_assign_a_name_the_language_reserves() {
    let emulator = Emulator::new();

    /// The reserved term the language binds itself: the context object an expression
    /// reads (`$states.input`, `$states.context`), which no state assigns.
    const RESERVED: &str = "states";

    // (case, the definition, the diagnostics it earns)
    let rows: NameRows = vec![
        (
            "a state assigning the reserved context object",
            format!(
                r#"{{"StartAt":"A","States":{{"A":{{"Type":"Pass","Assign":{{"{RESERVED}":1}},"End":true}}}}}}"#
            ),
            vec![(
                RESERVED_VARIABLE_NAME.to_string(),
                "/States/A".to_string(),
                reserved_variable_name_message(RESERVED),
            )],
        ),
        (
            "the same name written as the reference field a path is read at",
            format!(
                r#"{{"StartAt":"A","States":{{"A":{{"Type":"Pass","Assign":{{"{RESERVED}.$":"$.x"}},"End":true}}}}}}"#
            ),
            vec![(
                RESERVED_VARIABLE_NAME.to_string(),
                "/States/A".to_string(),
                reserved_variable_name_message(RESERVED),
            )],
        ),
        (
            // The key may carry the sigil the language READS a term through, which names
            // the same reserved term and is reported in the same words.
            "the same name written with the sigil a term is read through",
            format!(
                r#"{{"StartAt":"A","States":{{"A":{{"Type":"Pass","Assign":{{"${RESERVED}":1}},"End":true}}}}}}"#
            ),
            vec![(
                RESERVED_VARIABLE_NAME.to_string(),
                "/States/A".to_string(),
                reserved_variable_name_message(RESERVED),
            )],
        ),
        (
            "a Catch catcher assigning it",
            format!(
                r#"{{"StartAt":"A","States":{{"A":{{"Type":"Task","Resource":"arn:aws:states:us-west-2:000000000000:activity:work","Catch":[{{"ErrorEquals":["States.ALL"],"Assign":{{"{RESERVED}":1}},"Next":"Done"}}],"End":true}},"Done":{{"Type":"Succeed"}}}}}}"#
            ),
            vec![(
                RESERVED_VARIABLE_NAME.to_string(),
                "/States/A".to_string(),
                reserved_variable_name_message(RESERVED),
            )],
        ),
        (
            "a Choice rule assigning it",
            format!(
                r#"{{"StartAt":"C","States":{{"C":{{"Type":"Choice","Choices":[{{"Variable":"$.x","BooleanEquals":true,"Assign":{{"{RESERVED}":1}},"Next":"Done"}}],"Default":"Done"}},"Done":{{"Type":"Succeed"}}}}}}"#
            ),
            vec![(
                RESERVED_VARIABLE_NAME.to_string(),
                "/States/C".to_string(),
                reserved_variable_name_message(RESERVED),
            )],
        ),
        (
            "a name the language cannot read as a variable at all",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","Assign":{"9bad":1},"End":true}}}"#
                .to_string(),
            vec![(
                SCHEMA_VALIDATION_FAILED.to_string(),
                "/States/A/Assign".to_string(),
                "Invalid variable name '9bad': the variable name contains invalid characters."
                    .to_string(),
            )],
        ),
        (
            "a name the language admits",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","Assign":{"ok":1},"End":true}}}"#
                .to_string(),
            vec![],
        ),
    ];

    for (index, (case, definition, expected)) in rows.into_iter().enumerate() {
        let reported = coded(&emulator, case, &definition).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the diagnostics {expected:?}, got {reported:?}"
        );
        let validated = validate(&emulator, case, &json!({ "definition": definition })).await;
        let name = format!("reserved-name-{index}");
        if expected.is_empty() {
            assert_eq!(
                result_of(&validated),
                VALIDATION_RESULT_OK,
                "case {case:?}: expected an OK result, got {validated:?}"
            );
            admitted(&emulator, case, &name, &definition).await;
        } else {
            assert_eq!(
                result_of(&validated),
                VALIDATION_RESULT_FAIL,
                "case {case:?}: expected a FAIL result, got {validated:?}"
            );
            let refusal = refused(&emulator, case, &name, &definition).await;
            for (code, _, message) in &expected {
                assert!(
                    refusal.contains(code.as_str()) && refusal.contains(message.as_str()),
                    "case {case:?}: expected the refusal to state {code} {message:?}, got \
                     {refusal:?}"
                );
            }
        }
    }
}
