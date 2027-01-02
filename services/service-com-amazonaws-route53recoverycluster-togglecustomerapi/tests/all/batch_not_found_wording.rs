// SPDX-License-Identifier: CC0-1.0

//! The sentence Route 53 ARC's cluster (data-plane) API refuses an unknown routing control
//! with is worded for the number of resources the asking operation ADDRESSES.
//!
//! THE RULE UNDER TEST: **`UpdateRoutingControlStates` addresses the SET of routing controls
//! its entries name rather than any one of them, so a batch one of whose entries names an ARN
//! this endpoint serves no routing control for is refused `ResourceNotFoundException` with the
//! fixed sentence `One or more resources not found` — text that interpolates nothing from the
//! request, and so reports neither WHICH entry failed to resolve nor how many did — while the
//! operations that address one routing control (`GetRoutingControlState`,
//! `UpdateRoutingControlState`) name that ARN in their own sentence.**
//!
//! The rows span what the rule generalises over: how many entries the batch carries, where the
//! unknown entries sit among the known ones, how many of them are unknown, the form of an ARN
//! that names nothing, and the state the entries ask for. A batch every entry of which resolves
//! is served, so a run in which the operation refused everything fails here rather than passing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, create_cluster, create_control_panel, create_routing_control, emulator, error_code,
    error_message, get_state, unknown_arn_like, Control, RESOURCE_NOT_FOUND_STATUS,
};

/// The modelled class an ARN naming no routing control is refused in.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The sentence the batch update states for it, spelled out here independently of the
/// emulator's own wording so a change to that wording has to agree with this string rather
/// than redefine it.
const SET_NOT_FOUND_MESSAGE: &str = "One or more resources not found";

/// One cluster with one control panel holding `count` routing controls, all `Off`.
async fn panel_with_controls(count: usize) -> (MultiServiceRouter, Vec<Control>) {
    let router = emulator();
    let cluster = create_cluster(&router, "batch-wording").await;
    let mut panel = create_control_panel(&router, &cluster, "batch-wording-panel").await;
    let mut controls = Vec::with_capacity(count);
    for index in 0..count {
        let control =
            create_routing_control(&router, &panel, &format!("batch-wording-{index}")).await;
        controls.push(control.clone());
        panel.controls.push(control);
    }
    (router, controls)
}

/// `UpdateRoutingControlStates` with one entry per `(routing control ARN, state)` pair.
async fn update_batch(router: &MultiServiceRouter, entries: &[(String, &str)]) -> (u16, Value) {
    call(
        router,
        "UpdateRoutingControlStates",
        &json!({
            "UpdateRoutingControlStateEntries": entries
                .iter()
                .map(|(arn, state)| json!({
                    "RoutingControlArn": arn,
                    "RoutingControlState": state,
                }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await
}

/// The state `GetRoutingControlState` reports for `arn`.
async fn reported_state(router: &MultiServiceRouter, arn: &str) -> String {
    get_state(router, arn)
        .await
        .get("RoutingControlState")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: a batch naming one or more routing controls this endpoint serves none for is refused
/// with the one fixed sentence for a request that addresses a SET of resources — the same
/// sentence whatever the batch carried, naming no entry — and nothing it asked for is written.
#[tokio::test]
async fn the_batch_states_one_fixed_sentence_whichever_entries_were_not_found() {
    let (router, controls) = panel_with_controls(3).await;
    let known: Vec<String> = controls.iter().map(|control| control.arn.clone()).collect();

    // The forms an ARN that names nothing can take: one hex digit of a real routing control's
    // id changed, a control of a panel that was never created, and an id of another form
    // altogether.
    let unknown: Vec<String> = vec![
        unknown_arn_like(&known[0]),
        format!(
            "{}/routingcontrol/0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9",
            unknown_arn_like(&controls[0].panel_arn)
        ),
        format!("{}/routingcontrol/0", controls[0].panel_arn),
    ];

    // (case, the entries the batch carries) — differing in how many entries it has, how many
    // of them name nothing, where those sit among the ones that resolve, the form of the
    // unknown ARN, and the state each entry asks for.
    let rows: Vec<(&str, Vec<(String, &str)>)> = vec![
        ("a one-entry batch naming nothing", vec![(unknown[0].clone(), "On")]),
        (
            "the unknown entry first of two",
            vec![(unknown[0].clone(), "On"), (known[0].clone(), "On")],
        ),
        (
            "the unknown entry last of two",
            vec![(known[0].clone(), "On"), (unknown[1].clone(), "Off")],
        ),
        (
            "the unknown entry in the middle of three",
            vec![
                (known[0].clone(), "On"),
                (unknown[2].clone(), "On"),
                (known[1].clone(), "On"),
            ],
        ),
        (
            "two unknown entries among four",
            vec![
                (known[0].clone(), "Off"),
                (unknown[0].clone(), "On"),
                (known[1].clone(), "On"),
                (unknown[1].clone(), "Off"),
            ],
        ),
        (
            "every entry of the batch unknown",
            vec![
                (unknown[0].clone(), "On"),
                (unknown[1].clone(), "On"),
                (unknown[2].clone(), "Off"),
            ],
        ),
    ];

    for (case, entries) in &rows {
        let (status, body) = update_batch(&router, entries).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {case:?}: expected {RESOURCE_NOT_FOUND_STATUS} \
             {RESOURCE_NOT_FOUND_EXCEPTION}, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, SET_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the sentence {SET_NOT_FOUND_MESSAGE:?}, got {message:?}"
        );
        // The sentence is fixed text, so no ARN the request carried — resolvable or not —
        // appears in it.
        for (arn, _) in entries {
            assert!(
                !message.contains(arn.as_str()),
                "case {case:?}: the sentence must carry nothing of the request, but it names \
                 {arn}: {message:?}"
            );
        }

        // A refused batch applies none of its entries, so every control is still where the
        // control plane minted it.
        for arn in &known {
            let reported = reported_state(&router, arn).await;
            assert_eq!(
                reported, "Off",
                "case {case:?}: a refused batch must leave {arn} Off, got {reported:?}"
            );
        }
    }

    // The positive control: a batch every entry of which resolves is served, so the rows above
    // are refused by their own unknown entries and not by the operation.
    let served: Vec<(String, &str)> = known.iter().map(|arn| (arn.clone(), "On")).collect();
    let (status, body) = update_batch(&router, &served).await;
    assert_eq!(
        status, 200,
        "case \"a batch every entry of which resolves\": expected 200, got {status} with {body}"
    );
    for arn in &known {
        let reported = reported_state(&router, arn).await;
        assert_eq!(
            reported, "On",
            "case \"a batch every entry of which resolves\": expected {arn} On, got {reported:?}"
        );
    }
}

/// RULE: the operations that address ONE routing control word the same refusal the other way —
/// they name the ARN the request carried — so the batch sentence belongs to the batch alone.
#[tokio::test]
async fn the_single_arn_operations_name_the_routing_control_they_did_not_find() {
    let (router, controls) = panel_with_controls(1).await;
    let panel_arn = controls[0].panel_arn.clone();

    // The same forms of an ARN that names nothing the batch rows carry.
    let unknown = [
        unknown_arn_like(&controls[0].arn),
        format!(
            "{}/routingcontrol/0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9",
            unknown_arn_like(&panel_arn)
        ),
        format!("{panel_arn}/routingcontrol/0"),
    ];

    for arn in &unknown {
        // (the operation, the request it takes) — the two that name one `RoutingControlArn`.
        let rows = [
            (
                "GetRoutingControlState",
                json!({ "RoutingControlArn": arn }),
            ),
            (
                "UpdateRoutingControlState",
                json!({ "RoutingControlArn": arn, "RoutingControlState": "On" }),
            ),
        ];
        for (operation, request) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
                "case {arn} via {operation}: expected {RESOURCE_NOT_FOUND_STATUS} \
                 {RESOURCE_NOT_FOUND_EXCEPTION}, got {status} with {body}"
            );
            let expected = format!("Routing Control '{arn}' not found");
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {arn} via {operation}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
