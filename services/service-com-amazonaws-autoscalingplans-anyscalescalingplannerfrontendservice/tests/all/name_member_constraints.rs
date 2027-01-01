// SPDX-License-Identifier: CC0-1.0

//! What a request breaking SEVERAL of the `ScalingPlanName` member's modelled constraints is
//! refused with, and where those clauses sit beside this service's own semantic rules.
//!
//! The RULE pinned here: **the modelled constraints of a member are rules about the REQUEST,
//! so every one of them a value breaks earns its own clause inside ONE counted refusal — the
//! member's `@pattern` stated ahead of the `@length` bound on the same member — and the whole
//! refusal is answered ahead of any rule this service applies to what the request MEANS (its
//! "at least 1 scaling instruction" rule, the one-plan-per-name rule, the
//! one-plan-per-application-source rule), whichever operation carries the member and whatever
//! else the request asks for.**
//!
//! The rows span what the rule generalises over: WHICH constraints of the member one value
//! breaks (the expression alone, the length floor, the length ceiling, the expression and
//! either bound together), the OPERATION carrying the member, and what else about the request
//! this service would refuse on its own (an empty instruction list, a name a stored plan
//! already holds, a source a stored plan already claims).
//!
//! The envelope and its clauses are spelled out here rather than imported, so a wrong constant
//! in the implementation cannot make this suite pass.
//!
//! The harness (router, dispatch, error-body readers) is reused from
//! [`crate::scaling_plan_lifecycle`]; nothing here builds a second one.

use serde_json::{json, Value};

use service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::ops::get_scaling_plan_resource_forecast_data::{
    FORECAST_SCALABLE_DIMENSION, FORECAST_SERVICE_NAMESPACE,
};

use crate::scaling_plan_lifecycle::{
    error_code, error_message, now_secs, simple_instructions, stack_source, Emulator,
};

/// The only scaling-plan version the model documents as valid.
const ONLY_VERSION: i64 = 1;

/// The documented bounds of `ScalingPlanName`: `(string, len 1..128)` with the pattern
/// `^[\p{Print}&&[^|:/]]+$` (`smithy_query(query="shape",shape="ScalingPlanName")`); a clause
/// quotes the expression between the anchors.
const NAME_MIN: usize = 1;
const NAME_MAX: usize = 128;
const PATTERN_BODY: &str = r"[\p{Print}&&[^|:/]]+";

/// The Auto Scaling group [`simple_instructions`] instructs, which is also the resource a
/// forecast request names.
const FORECAST_RESOURCE_ID: &str = "autoScalingGroup/my-asg";

/// The clause a value outside the member's expression earns.
fn pattern_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'scalingPlanName' failed to satisfy constraint: Member must \
         satisfy regular expression pattern: {PATTERN_BODY}"
    )
}

/// The clause a value under the member's `@length` floor earns.
fn floor_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'scalingPlanName' failed to satisfy constraint: Member must have \
         length greater than or equal to {NAME_MIN}"
    )
}

/// The clause a value past the member's `@length` ceiling earns.
fn ceiling_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'scalingPlanName' failed to satisfy constraint: Member must have \
         length less than or equal to {NAME_MAX}"
    )
}

/// The envelope `clauses` are counted and stated in.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// Every operation that carries `ScalingPlanName` as a top-level member, as the request each
/// takes around that name.
///
/// Source: `smithy_query(query="shape",shape="CreateScalingPlanRequest,UpdateScalingPlanRequest,
/// DeleteScalingPlanRequest,DescribeScalingPlanResourcesRequest,
/// GetScalingPlanResourceForecastDataRequest")`. Each request below carries every other member
/// its shape requires, so nothing but the name can be at fault — except where a row
/// deliberately adds a second fault.
fn name_carriers(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": name,
                "ApplicationSource": stack_source(7),
                "ScalingInstructions": simple_instructions(),
            }),
        ),
        (
            "UpdateScalingPlan",
            json!({
                "ScalingPlanName": name,
                "ScalingPlanVersion": ONLY_VERSION,
                "ScalingInstructions": simple_instructions(),
            }),
        ),
        (
            "DeleteScalingPlan",
            json!({ "ScalingPlanName": name, "ScalingPlanVersion": ONLY_VERSION }),
        ),
        (
            "DescribeScalingPlanResources",
            json!({ "ScalingPlanName": name, "ScalingPlanVersion": ONLY_VERSION }),
        ),
        ("GetScalingPlanResourceForecastData", forecast_request(name)),
    ]
}

/// A `GetScalingPlanResourceForecastData` request carrying every member the model marks
/// required, over a window well inside the documented limits — so nothing but the name can
/// refuse it.
fn forecast_request(name: &str) -> Value {
    let start = now_secs();
    json!({
        "ScalingPlanName": name,
        "ScalingPlanVersion": ONLY_VERSION,
        "ServiceNamespace": FORECAST_SERVICE_NAMESPACE,
        "ResourceId": FORECAST_RESOURCE_ID,
        "ScalableDimension": FORECAST_SCALABLE_DIMENSION,
        "ForecastDataType": "CapacityForecast",
        "StartTime": start,
        "EndTime": start + 3_600,
    })
}

/// Each name below with the clauses the member's own constraints earn for it, in the order one
/// refusal states them.
fn names_and_their_clauses() -> Vec<(&'static str, String, Vec<String>)> {
    let under_the_floor = String::new();
    let past_the_ceiling = "a".repeat(NAME_MAX + 1);
    // Past the ceiling AND outside the expression: a character above the ASCII range the
    // expression's `Print` class ends at, in a value one longer than the ceiling.
    let both_broken = format!("{}é", "a".repeat(NAME_MAX));
    vec![
        (
            "a name outside the expression alone",
            "bad|name".to_string(),
            vec![pattern_clause("bad|name")],
        ),
        (
            "a name above the ASCII range alone",
            "café".to_string(),
            vec![pattern_clause("café")],
        ),
        (
            "the empty name, which breaks the expression and the floor",
            under_the_floor.clone(),
            vec![
                pattern_clause(&under_the_floor),
                floor_clause(&under_the_floor),
            ],
        ),
        (
            "a name past the ceiling the expression admits",
            past_the_ceiling.clone(),
            vec![ceiling_clause(&past_the_ceiling)],
        ),
        (
            "a name past the ceiling and outside the expression",
            both_broken.clone(),
            vec![pattern_clause(&both_broken), ceiling_clause(&both_broken)],
        ),
    ]
}

#[tokio::test]
async fn every_broken_constraint_of_the_name_member_earns_its_own_clause() {
    let emulator = Emulator::new();

    for (label, name, clauses) in names_and_their_clauses() {
        let expected = envelope(&clauses);
        for (operation, request) in name_carriers(&name) {
            let (status, body) = emulator.call(operation, &request).await;
            assert_eq!(
                (status, error_code(&body)),
                (400, "ValidationException"),
                "case {operation} ({label}, name {name:?}): expected a 400 ValidationException, \
                 got {status} with {body}"
            );
            let reported = error_message(&body);
            assert_eq!(
                reported, expected,
                "case {operation} ({label}, name {name:?}): expected $.message {expected:?}, got \
                 {reported:?}"
            );
        }
    }

    // Nothing was stored under any of those names: a create AWS stops at the API boundary
    // leaves no plan behind.
    let body = emulator.ok("DescribeScalingPlans", json!({})).await;
    let plans = body["ScalingPlans"].as_array().cloned().unwrap_or_default();
    assert!(
        plans.is_empty(),
        "case refused creates: no plan may be stored under a refused name, got {plans:?}"
    );
}

#[tokio::test]
async fn the_name_members_constraints_are_answered_before_this_services_own_rules() {
    let emulator = Emulator::new();
    // One stored plan, so a row can ALSO ask for a name this service already holds and a
    // source it already claims — the rules that would answer were the member admitted.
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

    let under_the_floor = String::new();
    let off_pattern = "bad|name".to_string();
    // (case, operation, the request, the clauses the name member earns)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a create whose instruction list is empty as well",
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": under_the_floor,
                "ApplicationSource": stack_source(2),
                "ScalingInstructions": [],
            }),
            vec![
                pattern_clause(&under_the_floor),
                floor_clause(&under_the_floor),
            ],
        ),
        (
            "an update whose instruction list is empty as well",
            "UpdateScalingPlan",
            json!({
                "ScalingPlanName": under_the_floor,
                "ScalingPlanVersion": ONLY_VERSION,
                "ScalingInstructions": [],
            }),
            vec![
                pattern_clause(&under_the_floor),
                floor_clause(&under_the_floor),
            ],
        ),
        (
            "a create whose instruction list is empty and whose name is outside the expression",
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": off_pattern,
                "ApplicationSource": stack_source(2),
                "ScalingInstructions": [],
            }),
            vec![pattern_clause(&off_pattern)],
        ),
        (
            "a create claiming the stored plan's own application source",
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": off_pattern,
                "ApplicationSource": stack_source(1),
                "ScalingInstructions": simple_instructions(),
            }),
            vec![pattern_clause(&off_pattern)],
        ),
        (
            "a create naming no application source at all",
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": off_pattern,
                "ApplicationSource": {},
                "ScalingInstructions": simple_instructions(),
            }),
            vec![pattern_clause(&off_pattern)],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let expected = envelope(&clauses);
        let (status, body) = emulator.call(operation, &request).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {case}: expected a 400 ValidationException, got {status} with {body}"
        );
        let reported = error_message(&body);
        assert_eq!(
            reported, expected,
            "case {case}: expected $.message {expected:?}, got {reported:?}"
        );
    }

    // The stored plan is untouched, and the one name this service's own rules WOULD answer for
    // is still answered once the member is admitted: a create naming it earns the
    // already-exists sentence rather than a constraint clause.
    let (status, body) = emulator
        .call(
            "CreateScalingPlan",
            &json!({
                "ScalingPlanName": "stored plan",
                "ApplicationSource": stack_source(3),
                "ScalingInstructions": simple_instructions(),
            }),
        )
        .await;
    assert_eq!(
        (status, error_message(&body)),
        (400, "A scaling plan with name stored plan already exists"),
        "case a create naming the stored plan: this service's own rule still answers, got \
         {status} with {body}"
    );
}
