// SPDX-License-Identifier: CC0-1.0

//! A `CreateScalingPlan` that asks for a name a stored plan already holds.
//!
//! The RULE pinned here: **a scaling plan is keyed by its `ScalingPlanName`, so a create
//! naming a plan this service already holds is refused with HTTP 400
//! `ValidationException` carrying AWS's sentence for that class —
//! `A scaling plan with name <ScalingPlanName> already exists`, fixed text either side of
//! the name and the name as the request spelled it, unquoted — whatever else the request
//! carries, and leaves the stored plan exactly as it was.**
//!
//! The rows differ along what the rule generalises over: the FORM of the name a plan is
//! stored under (short, long, spaced, punctuated), the application source the second
//! create offers (a stack, a set of tags, the very source the stored plan claims), the
//! instruction set it carries, and the status the stored plan is in when the second create
//! arrives (still being created, or applied).
//!
//! The sentence is spelled out here rather than imported, so a wrong constant in the
//! implementation cannot make this suite pass.
//!
//! The harness (router, dispatch, error-body readers) is reused from
//! [`crate::scaling_plan_lifecycle`]; nothing here builds a second one.

use serde_json::{json, Value};

use crate::scaling_plan_lifecycle::{
    error_code, error_message, instruction, simple_instructions, stack_source, Emulator,
};

/// The only scaling-plan version the model documents as valid.
const ONLY_VERSION: i64 = 1;

/// The documented upper bound of `ScalingPlanName`: `(string, len 1..128)`
/// (`smithy_query(query="shape",shape="ScalingPlanName")`).
const NAME_MAX: usize = 128;

/// AWS's sentence for a name a stored plan already holds.
fn expected_refusal(name: &str) -> String {
    format!("A scaling plan with name {name} already exists")
}

/// An application source naming a set of tags rather than a stack, so a second create can
/// offer a source of another KIND than the one the stored plan claims.
fn tag_source(key: &str) -> Value {
    json!({ "TagFilters": [{ "Key": key, "Values": ["one"] }] })
}

/// A second instruction set, so a row can differ in what the refused create asked for as
/// well as in the name it asked for it under.
fn other_instructions() -> Vec<Value> {
    vec![instruction(
        "dynamodb",
        "table/my-table",
        "dynamodb:table:ReadCapacityUnits",
        2,
        8,
        "DynamoDBReadCapacityUtilization",
        65.0,
    )]
}

/// The names a plan is stored under below: the forms the member's own pattern and length
/// admit, which the refusal interpolates verbatim.
fn stored_names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "plan".to_string()),
        ("one character", "a".to_string()),
        ("the longest name allowed", "a".repeat(NAME_MAX)),
        ("spaces and punctuation", "my plan #2 (staging)".to_string()),
        ("punctuation the printable set keeps", r"plan_v2.1~beta\final".to_string()),
    ]
}

#[tokio::test]
async fn a_create_naming_a_stored_plan_is_refused_in_awss_words() {
    for (label, name) in stored_names() {
        // (case, the source the second create offers, the instructions it carries,
        //  whether the stored plan has been applied by then)
        let rows: Vec<(&str, Value, Vec<Value>, bool)> = vec![
            (
                "another stack, while the stored plan is still being created",
                stack_source(2),
                simple_instructions(),
                false,
            ),
            (
                "another stack, once the stored plan is applied",
                stack_source(2),
                other_instructions(),
                true,
            ),
            (
                "a source of another kind",
                tag_source("suite"),
                other_instructions(),
                true,
            ),
            (
                "the very source the stored plan claims",
                stack_source(1),
                simple_instructions(),
                true,
            ),
        ];

        for (case, source, instructions, applied) in rows {
            // A fresh emulator per row, so each row is judged against one stored plan.
            let emulator = Emulator::new();
            emulator
                .ok(
                    "CreateScalingPlan",
                    json!({
                        "ScalingPlanName": name,
                        "ApplicationSource": stack_source(1),
                        "ScalingInstructions": simple_instructions(),
                    }),
                )
                .await;
            if applied {
                emulator.make_all_due();
            }

            let (status, body) = emulator
                .call(
                    "CreateScalingPlan",
                    &json!({
                        "ScalingPlanName": name,
                        "ApplicationSource": source,
                        "ScalingInstructions": instructions,
                    }),
                )
                .await;
            let reported = error_message(&body);
            let expected = expected_refusal(&name);
            assert_eq!(
                (status, error_code(&body)),
                (400, "ValidationException"),
                "case {case} ({label}, name {name:?}): expected a 400 ValidationException, \
                 got {status} with {body}"
            );
            assert_eq!(
                reported, expected,
                "case {case} ({label}, name {name:?}): expected {expected:?}, got \
                 {reported:?}"
            );

            // The refused create changed nothing: the one stored plan still reports the
            // source and the instructions it was created with.
            let described = emulator
                .ok(
                    "DescribeScalingPlans",
                    json!({ "ScalingPlanNames": [name.clone()] }),
                )
                .await;
            let plans = described["ScalingPlans"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                plans.len(),
                1,
                "case {case} ({label}, name {name:?}): the store still holds one plan of \
                 that name, got {plans:?}"
            );
            assert_eq!(
                (
                    plans[0]["ScalingPlanVersion"].as_i64(),
                    plans[0]["ScalingInstructions"].clone()
                ),
                (Some(ONLY_VERSION), json!(simple_instructions())),
                "case {case} ({label}, name {name:?}): the stored plan must be untouched, \
                 got {:?}",
                plans[0]
            );
        }
    }
}

#[tokio::test]
async fn a_name_no_plan_holds_is_not_refused_for_a_collision() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": "stored plan",
                "ApplicationSource": stack_source(1),
                "ScalingInstructions": simple_instructions(),
            }),
        )
        .await;
    emulator.make_all_due();

    // Names that are NOT the stored one, including the near misses a collision test must
    // not catch: the stored name with a character added, with its case flipped, and with
    // surrounding space.
    for (label, name) in [
        ("an unrelated name", "another plan".to_string()),
        ("the stored name with a character added", "stored planX".to_string()),
        ("the stored name in another case", "STORED PLAN".to_string()),
        ("the stored name with trailing space", "stored plan ".to_string()),
    ] {
        let (status, body) = emulator
            .call(
                "CreateScalingPlan",
                &json!({
                    "ScalingPlanName": name,
                    "ApplicationSource": tag_source(&name),
                    "ScalingInstructions": simple_instructions(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label} ({name:?}): a name no plan holds is created, got {status} with \
             {body}"
        );
        let reported = error_message(&body);
        assert!(
            !reported.contains("already exists"),
            "case {label} ({name:?}): no collision refusal may be reported, got \
             {reported:?}"
        );
    }

    // And the plan whose name WAS taken is still refused, once, under its own name: the
    // rule keys on the name and on nothing else.
    let (status, body) = emulator
        .call(
            "CreateScalingPlan",
            &json!({
                "ScalingPlanName": "stored plan",
                "ApplicationSource": tag_source("late"),
                "ScalingInstructions": simple_instructions(),
            }),
        )
        .await;
    assert_eq!(
        (status, error_message(&body)),
        (400, expected_refusal("stored plan").as_str()),
        "case the taken name: expected the collision refusal, got {status} with {body}"
    );
}
