// SPDX-License-Identifier: CC0-1.0

//! Route 53 ARC's cluster (data-plane) API answers each refusal of its ONE write path in one
//! modelled class, whichever state update drove that path.
//!
//! THE RULE UNDER TEST: **a transaction this API's write path refuses is answered in the class
//! that refusal has — an ARN the control plane minted no routing control for is the not-found
//! class, a deployed safety rule the transaction would leave unsatisfied is the validation
//! class — so the single update and the batch, which drive that same path, answer one
//! unanswerable change with the same status and the same class, and with the same words where
//! the refusal's wording does not depend on how many resources the asking operation
//! addresses.**
//!
//! The rows span what the rule generalises over: which refusal of the write path stops the
//! transaction, the state the request asked for, and the operation that asked — plus a change
//! the path SERVES, so a run in which one of the two updates refused everything (or refused
//! nothing) fails here rather than passing.
//!
//! What is read here is the CLASS each refusal of that one path is answered in, per refusal and
//! per operation; the whole WORDING of those refusals, and the read that answers the not-found
//! one too, is [`super::one_refusal_per_class`]'s table.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, create_assertion_rule, create_cluster, create_control_panel, create_routing_control,
    emulator, error_code, error_message, get_state, unknown_arn_like, RuleConfigSpec,
    RESOURCE_NOT_FOUND_STATUS,
};

/// The HTTP status this API states a `ValidationException` in.
///
/// Spelled out here independently of the emulator's own constant, so a change to that constant
/// has to agree with this figure rather than redefine it.
const VALIDATION_STATUS: u16 = 400;

/// The modelled classes the write path's two refusals are answered with.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The operation that addresses a SET of routing controls, whose not-found refusal therefore
/// states that one or more of them was not found rather than naming one.
const BATCH_UPDATE: &str = "UpdateRoutingControlStates";

/// The sentence that refusal states, spelled out here independently of the emulator's own
/// wording.
const SET_NOT_FOUND_MESSAGE: &str = "One or more resources not found";

/// The state a routing control the control plane just minted reports.
const INITIAL_STATE: &str = "Off";

/// One row of the table: the change a request asks for, and the answer this API's write path
/// states for it — the status and modelled class of its refusal, or `None` for a change the
/// write path serves.
struct Row {
    case: &'static str,
    arn: String,
    state: &'static str,
    refusal: Option<(u16, &'static str)>,
}

/// Both operations that drive this API's write path, asked for the SAME change — one routing
/// control to one state — and what each of them answered.
async fn write_path_answers(
    router: &MultiServiceRouter,
    arn: &str,
    state: &str,
) -> Vec<(&'static str, u16, Value)> {
    let (single_status, single_body) = call(
        router,
        "UpdateRoutingControlState",
        &json!({ "RoutingControlArn": arn, "RoutingControlState": state }),
    )
    .await;
    let (batch_status, batch_body) = call(
        router,
        "UpdateRoutingControlStates",
        &json!({
            "UpdateRoutingControlStateEntries": [
                { "RoutingControlArn": arn, "RoutingControlState": state },
            ],
        }),
    )
    .await;
    vec![
        ("UpdateRoutingControlState", single_status, single_body),
        (BATCH_UPDATE, batch_status, batch_body),
    ]
}

/// One answered body as the two operations must answer it ALIKE: the not-found refusal's
/// sentence is the one part worded for how many resources the asking operation addresses — a
/// single update names the ARN it could not resolve, the batch states that one or more of its
/// entries was not found — so it is asserted per operation and left out of the comparison
/// between them.
fn shared_members(body: &Value) -> Value {
    let mut body = body.clone();
    if error_code(&body) == RESOURCE_NOT_FOUND_EXCEPTION {
        if let Some(members) = body.as_object_mut() {
            members.remove("message");
            members.remove("Message");
        }
    }
    body
}

/// RULE: each refusal of this API's write path has one modelled class and one wording, so the
/// single update and the batch answer the same refused change identically — and a change the
/// path does not refuse is served by both.
#[tokio::test]
async fn both_state_updates_answer_each_write_path_refusal_in_its_one_class() {
    let router = emulator();
    let cluster_arn = create_cluster(&router, "write-path").await;
    let mut panel = create_control_panel(&router, &cluster_arn, "write-path-panel").await;
    let guarded = create_routing_control(&router, &panel, "write-path-guarded").await;
    panel.controls.push(guarded.clone());
    let served = create_routing_control(&router, &panel, "write-path-served").await;
    panel.controls.push(served.clone());

    // A rule asking for one more control `On` than it asserts, so no transaction over the
    // control it guards satisfies it; the other control is not among its `AssertedControls`,
    // so no transaction over that one is governed by it.
    let rule_arn = create_assertion_rule(
        &router,
        &panel.arn,
        "write-path-rule",
        std::slice::from_ref(&guarded.arn),
        RuleConfigSpec {
            rule_type: "ATLEAST",
            threshold: 2,
            inverted: false,
        },
    )
    .await;
    let condition = "At least 2 routing controls must be On";

    let rows = vec![
        Row {
            case: "an ARN the control plane minted no routing control for, switched on",
            arn: unknown_arn_like(&served.arn),
            state: "On",
            refusal: Some((RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION)),
        },
        Row {
            case: "an ARN the control plane minted no routing control for, switched off",
            arn: unknown_arn_like(&guarded.arn),
            state: "Off",
            refusal: Some((RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION)),
        },
        Row {
            case: "a control a deployed rule would be left unsatisfied by, switched on",
            arn: guarded.arn.clone(),
            state: "On",
            refusal: Some((VALIDATION_STATUS, VALIDATION_EXCEPTION)),
        },
        Row {
            case: "a control a deployed rule would be left unsatisfied by, switched off",
            arn: guarded.arn.clone(),
            state: "Off",
            refusal: Some((VALIDATION_STATUS, VALIDATION_EXCEPTION)),
        },
        Row {
            case: "a control no rule governs, switched on",
            arn: served.arn.clone(),
            state: "On",
            refusal: None,
        },
    ];

    for Row {
        case,
        arn,
        state,
        refusal,
    } in &rows
    {
        let answers = write_path_answers(&router, arn, state).await;

        for (operation, status, body) in &answers {
            match refusal {
                Some((expected_status, expected_class)) => {
                    assert_eq!(
                        (*status, error_code(body).as_str()),
                        (*expected_status, *expected_class),
                        "case {case:?} {operation}: expected {expected_status} \
                         {expected_class}, got {status} with {body}"
                    );
                    let message = error_message(body);
                    if *expected_class == RESOURCE_NOT_FOUND_EXCEPTION {
                        // The not-found refusal is worded for the resources the operation
                        // addresses: the single update names the ARN the request carried, the
                        // batch states only that one or more of its entries was not found.
                        let expected = if *operation == BATCH_UPDATE {
                            SET_NOT_FOUND_MESSAGE.to_string()
                        } else {
                            format!("Routing Control '{arn}' not found")
                        };
                        assert_eq!(
                            message, expected,
                            "case {case:?} {operation}: expected message {expected:?}, got \
                             {message:?}"
                        );
                    } else {
                        // The safety-rule refusal states the rule that refused the change and
                        // the condition of its configuration.
                        for fragment in [rule_arn.as_str(), condition] {
                            assert!(
                                message.contains(fragment),
                                "case {case:?} {operation}: expected the refusal's sentence to \
                                 carry {fragment:?}, got {message:?}"
                            );
                        }
                    }
                }
                None => assert_eq!(
                    *status, 200,
                    "case {case:?} {operation}: expected 200, got {status} with {body}"
                ),
            }
        }

        let (first_operation, first_status, first_body) = &answers[0];
        for (operation, status, body) in &answers[1..] {
            assert_eq!(
                (status, &shared_members(body)),
                (first_status, &shared_members(first_body)),
                "case {case:?}: one write path, so {operation} answers what \
                 {first_operation} answers; got {status} with {body} against {first_status} \
                 with {first_body}"
            );
        }
    }

    // What the rows left behind: the refused control never moved, and the served one did — so
    // the refusals above are the write path's own and not either operation refusing outright.
    for (case, arn, expected) in [
        ("the control the rule guards", &guarded.arn, INITIAL_STATE),
        ("the control no rule governs", &served.arn, "On"),
    ] {
        let reported = get_state(&router, arn)
            .await
            .get("RoutingControlState")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {arn} to report {expected:?}, got {reported:?}"
        );
    }
}
