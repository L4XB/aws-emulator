// SPDX-License-Identifier: CC0-1.0

//! Route 53 ARC's cluster (data-plane) API states each of its refusals ONCE, whichever
//! operation answers it.
//!
//! THE RULE UNDER TEST: **a refusal more than one operation of this API can answer is ONE
//! refusal — same modelled class, same status, same named members and the same words — so two
//! sibling operations handed the same unanswerable request answer identically.** Two of this
//! API's refusals are reachable from more than one operation:
//!
//! * the safety-rule refusal, which both `UpdateRoutingControlState` and
//!   `UpdateRoutingControlStates` answer when a deployed rule of the control panel would be
//!   left unsatisfied — whose whole sentence, over every stored `RuleConfig` it is rendered
//!   from, is `super::safety_rule_refusal_message`'s table; what is read HERE is that the two
//!   operations answer it as one;
//! * the routing-control not-found refusal, which `GetRoutingControlState` and both state
//!   updates answer for a `RoutingControlArn` the control plane minted nothing for — one class,
//!   one status and one structured report, whose SENTENCE is worded for how many resources the
//!   asking operation addresses: the two single-ARN operations name the ARN, the batch states
//!   only that one or more of its entries was not found.
//!
//! The fleet every row addresses is minted through the control plane, which is the only way a
//! routing control comes into existence — what [`super::common::emulator`] mounts beside this
//! data plane over ONE engine.
//!
//! The rows span what the rule generalises over: the operation answering the refusal (the read
//! and both updates), the state the request asked for, which routing control of the panel it
//! named, and the form of an ARN that names nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, create_assertion_rule, create_cluster, create_control_panel, create_routing_control,
    emulator, error_code, error_message, get_state, unknown_arn_like, Control, Panel,
    RuleConfigSpec,
};

/// The HTTP status this API states these refusals in.
///
/// Spelled out here independently of the emulator's own constant, so a change to that constant
/// has to agree with this figure rather than redefine it.
const REFUSAL_STATUS: u16 = 400;

/// The modelled classes the two refusals are answered with.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The `ResourceNotFoundException$ResourceType` a routing control lookup reports: the KIND of
/// resource a `RoutingControlArn` addresses.
const ROUTING_CONTROL_RESOURCE_TYPE: &str = "RoutingControl";

/// The operation that addresses a SET of routing controls rather than any one of them.
const BATCH_UPDATE: &str = "UpdateRoutingControlStates";

/// The sentence that operation's not-found refusal states, spelled out here independently of
/// the emulator's own wording.
const SET_NOT_FOUND_MESSAGE: &str = "One or more resources not found";

/// The fixture every row addresses: one cluster, one control panel on it, and `controls`
/// routing controls in that panel.
async fn fleet(router: &MultiServiceRouter, controls: usize) -> (Panel, Vec<Control>) {
    let cluster_arn = create_cluster(router, "one-wording").await;
    let mut panel = create_control_panel(router, &cluster_arn, "one-wording-panel").await;
    let mut created = Vec::with_capacity(controls);
    for index in 0..controls {
        let control =
            create_routing_control(router, &panel, &format!("one-wording-control-{index}")).await;
        created.push(control.clone());
        panel.controls.push(control);
    }
    (panel, created)
}

/// The message Route 53 ARC states when `safety_rule_arn` blocks a change to
/// `routing_control_arns`, with `condition` the rule's condition as the service words it.
///
/// Spelled out here independently of the emulator's own builder, so a change to that builder
/// has to agree with this sentence rather than redefine it.
fn safety_rule_message(
    condition: &str,
    routing_control_arns: &[&str],
    safety_rule_arn: &str,
) -> String {
    format!(
        "Can't update the routing control state because of a configured safety rule: \
         \"{condition}.\" To override the rule and change the state, see the guidance for \
         AllowSafetyRulesOverride in the Route 53 ARC Developer Guide. \nRouting control: \
         [{controls}] \nSafety rule: {safety_rule_arn}",
        controls = routing_control_arns.join(", "),
    )
}

/// The state `arn` reports, through `GetRoutingControlState`.
async fn reported_state(router: &MultiServiceRouter, arn: &str) -> String {
    get_state(router, arn)
        .await
        .get("RoutingControlState")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A string member of a body, looked up under the member name the model declares and under its
/// capitalised form, so the assertion is about the VALUE and not about which casing the
/// protocol renders.
fn string_member(body: &Value, name: &str) -> String {
    let capitalised: String = name
        .char_indices()
        .map(|(index, c)| {
            if index == 0 {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect();
    body.get(name)
        .or_else(|| body.get(&capitalised))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: the safety-rule refusal is ONE refusal of this API — a single update and a batch
/// proposing the same change are answered with the same status, the same modelled class and
/// the same sentence — and it is the standing rule that refuses them, so overriding it lets
/// the identical request through.
#[tokio::test]
async fn both_state_updates_state_the_safety_rule_refusal_identically() {
    let router = emulator();
    let (panel, controls) = fleet(&router, 2).await;
    let arns: Vec<String> = controls.iter().map(|control| control.arn.clone()).collect();
    // The rule asks for one more control `On` than it evaluates, so no transaction over its
    // controls satisfies it.
    let rule_arn = create_assertion_rule(
        &router,
        &panel.arn,
        "one-wording-rule",
        &arns,
        RuleConfigSpec {
            rule_type: "ATLEAST",
            threshold: i32::try_from(arns.len() + 1).expect("the threshold fits an i32"),
            inverted: false,
        },
    )
    .await;
    let condition = format!("At least {} routing controls must be On", arns.len() + 1);

    // (case, the control the request names, the state it asks for)
    let rows = [
        ("the first control, switched on", 0, "On"),
        ("the first control, switched off", 0, "Off"),
        ("the second control, switched on", 1, "On"),
    ];

    for (case, index, state) in rows {
        let arn = arns[index].clone();
        let (single_status, single_body) = call(
            &router,
            "UpdateRoutingControlState",
            &json!({ "RoutingControlArn": arn, "RoutingControlState": state }),
        )
        .await;
        let (batch_status, batch_body) = call(
            &router,
            "UpdateRoutingControlStates",
            &json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": arn, "RoutingControlState": state },
                ],
            }),
        )
        .await;

        let expected = safety_rule_message(&condition, &[arn.as_str()], &rule_arn);
        for (operation, status, body) in [
            ("UpdateRoutingControlState", single_status, &single_body),
            ("UpdateRoutingControlStates", batch_status, &batch_body),
        ] {
            assert_eq!(
                (status, error_code(body).as_str()),
                (REFUSAL_STATUS, VALIDATION_EXCEPTION),
                "case {case:?} {operation}: expected {REFUSAL_STATUS} {VALIDATION_EXCEPTION}, \
                 got {status} with {body}"
            );
            let actual = error_message(body);
            assert_eq!(
                actual, expected,
                "case {case:?} {operation}: expected message {expected:?}, got {actual:?}"
            );
        }
        assert_eq!(
            (single_status, &single_body),
            (batch_status, &batch_body),
            "case {case:?}: one refusal, so both updates answer the same status and body; got \
             {single_status} with {single_body} and {batch_status} with {batch_body}"
        );

        // Nothing moved: the refusal is the whole answer.
        let reported = reported_state(&router, &arn).await;
        assert_eq!(
            reported, "Off",
            "case {case:?}: a refused update must leave {arn} Off, got {reported:?}"
        );
    }

    // The positive control: the rows above are refused by the RULE, so the identical requests
    // naming it in `SafetyRulesToOverride` are served by both operations.
    let (status, body) = call(
        &router,
        "UpdateRoutingControlState",
        &json!({
            "RoutingControlArn": arns[0],
            "RoutingControlState": "On",
            "SafetyRulesToOverride": [rule_arn],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the rule overridden, single update\": expected 200, got {status} with {body}"
    );
    let (status, body) = call(
        &router,
        "UpdateRoutingControlStates",
        &json!({
            "UpdateRoutingControlStateEntries": [
                { "RoutingControlArn": arns[1], "RoutingControlState": "On" },
            ],
            "SafetyRulesToOverride": [rule_arn],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the rule overridden, batch update\": expected 200, got {status} with {body}"
    );
    for arn in &arns {
        let reported = reported_state(&router, arn).await;
        assert_eq!(
            reported, "On",
            "case \"the rule overridden\": {arn} must report On, got {reported:?}"
        );
    }
}

/// RULE: the routing-control not-found refusal is ONE refusal of this API — the read and both
/// state updates answer a `RoutingControlArn` the control plane minted nothing for with the
/// same status, the same modelled class, the same ARN as the resource that was not found and
/// the same resource type — and its sentence is worded for how many resources the asking
/// operation addresses: the read and the single update name that ARN, while the batch, which
/// addresses the set its entries name, states only that one or more resources was not found.
#[tokio::test]
async fn the_not_found_refusal_is_worded_for_the_resources_the_operation_addresses() {
    let router = emulator();
    let (panel, controls) = fleet(&router, 1).await;
    let served = controls[0].arn.clone();

    // The rows differ in the form of an ARN that names nothing: an unknown control in a known
    // panel, a control of an unknown panel, and an id of another form altogether.
    let rows = [
        ("an unknown control in a known panel", unknown_arn_like(&served)),
        (
            "a control of a panel that was never created",
            format!(
                "{}/routingcontrol/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                unknown_arn_like(&panel.arn)
            ),
        ),
        (
            "an id of another form",
            format!("{}/routingcontrol/0", panel.arn),
        ),
    ];

    for (case, arn) in &rows {
        let answers = [
            (
                "GetRoutingControlState",
                call(
                    &router,
                    "GetRoutingControlState",
                    &json!({ "RoutingControlArn": arn }),
                )
                .await,
            ),
            (
                "UpdateRoutingControlState",
                call(
                    &router,
                    "UpdateRoutingControlState",
                    &json!({ "RoutingControlArn": arn, "RoutingControlState": "On" }),
                )
                .await,
            ),
            (
                BATCH_UPDATE,
                call(
                    &router,
                    BATCH_UPDATE,
                    &json!({
                        "UpdateRoutingControlStateEntries": [
                            { "RoutingControlArn": arn, "RoutingControlState": "On" },
                        ],
                    }),
                )
                .await,
            ),
        ];

        for (operation, (status, body)) in &answers {
            assert_eq!(
                (*status, error_code(body).as_str()),
                (REFUSAL_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
                "case {case:?} {operation}: expected {REFUSAL_STATUS} \
                 {RESOURCE_NOT_FOUND_EXCEPTION}, got {status} with {body}"
            );
            let expected_message = if *operation == BATCH_UPDATE {
                SET_NOT_FOUND_MESSAGE.to_string()
            } else {
                format!("Routing Control '{arn}' not found")
            };
            let actual = error_message(body);
            assert_eq!(
                actual, expected_message,
                "case {case:?} {operation}: expected message {expected_message:?}, got \
                 {actual:?}"
            );
            let reported_id = string_member(body, "resourceId");
            assert_eq!(
                &reported_id, arn,
                "case {case:?} {operation}: the refusal reports the ARN the request carried, \
                 got {reported_id:?} in {body}"
            );
            let reported_type = string_member(body, "resourceType");
            assert_eq!(
                reported_type, ROUTING_CONTROL_RESOURCE_TYPE,
                "case {case:?} {operation}: expected resource type \
                 {ROUTING_CONTROL_RESOURCE_TYPE:?}, got {reported_type:?} in {body}"
            );
        }

        // Everything but the sentence is the same refusal, whichever operation answered it:
        // the status, the class, and the structured report of what was looked up.
        let (first_operation, (first_status, first_body)) = &answers[0];
        for (operation, (status, body)) in &answers[1..] {
            let compared = (
                status,
                error_code(body),
                string_member(body, "resourceId"),
                string_member(body, "resourceType"),
            );
            let expected = (
                first_status,
                error_code(first_body),
                string_member(first_body, "resourceId"),
                string_member(first_body, "resourceType"),
            );
            assert_eq!(
                compared, expected,
                "case {case:?}: one refusal, so {operation} reports what {first_operation} \
                 reports; got {body} against {first_body}"
            );
        }
    }

    // The positive control: the control that WAS minted is still served, so the rows above
    // refuse their own ARNs and not the operations.
    let reported = reported_state(&router, &served).await;
    assert_eq!(
        reported, "Off",
        "case \"the minted control\": expected Off, got {reported:?}"
    );
}
