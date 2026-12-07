// SPDX-License-Identifier: CC0-1.0

//! RULE under test: `StartFlowExecution` enters the flow at the INPUT NODE of the version its
//! alias routes to — `inputs[].nodeName` is "the name of the flow input node that begins the
//! prompt flow" (`smithy_query(query="shape",shape="FlowInput")`) — so a `nodeName` that names
//! any other node is a fault of the REQUEST: the call is refused with the modelled
//! `ValidationException` (HTTP 400, `smithy_query(query="shape",shape="ValidationException")`)
//! stating the name the request carried and the input node the executed version declares, and
//! no execution is created.
//!
//! The table spans what that rule generalises over: WHICH wrong name the request carries (one
//! the definition does not hold at all, a node it holds of another kind, the input node's own
//! name in another case, a name of the greatest length the member admits), the NAME the
//! executed version's input node carries, and WHICH version is being executed — a draft, or a
//! published version whose draft has since moved to a definition with a differently named
//! input node, where only the version's own name may be stated.
//!
//! The control row of every scenario is the accepted start: the same alias, entered at the
//! name the refusals quoted, which runs and is the ONE execution the alias then lists.

use serde_json::{json, Value};

use crate::agent_and_flow_invocations::passthrough_definition;
use crate::agent_memory::Emulator;
use crate::flow_node_execution::summaries;

/// The sentence this operation refuses a mis-addressed input with: the fixed text of the
/// class, closing on the name the request submitted and the input node of the version being
/// executed. Spelled here rather than read from the crate, so the suite pins the wire text.
fn not_the_input_node(submitted: &str, input_node: &str) -> String {
    format!(
        "Node '{submitted}' is not the flow input node of the flow version being executed. \
         Provide '{input_node}'."
    )
}

/// A passthrough flow — one `Input` node wired straight to one `Output` node — whose nodes
/// carry the names the caller chooses, so a scenario can execute a version whose input node is
/// named something other than the fixed name
/// [`crate::agent_and_flow_invocations::passthrough_definition`] uses.
fn named_passthrough(input: &str, output: &str) -> Value {
    json!({
        "nodes": [
            {
                "name": input,
                "type": "Input",
                "configuration": { "input": {} },
                "outputs": [{ "name": "document", "type": "Object" }],
            },
            {
                "name": output,
                "type": "Output",
                "configuration": { "output": {} },
                "inputs": [{ "name": "document", "type": "Object", "expression": "$.data" }],
            },
        ],
        "connections": [
            {
                "name": "InputToOutput",
                "type": "Data",
                "source": input,
                "target": output,
                "configuration": {
                    "data": { "sourceOutput": "document", "targetInput": "document" },
                },
            },
        ],
    })
}

/// A `nodeName` of the greatest length the member admits: the modelled `NodeName` pattern
/// `^[a-zA-Z]([_]?[0-9a-zA-Z]){0,99}$` (`smithy_query(query="shape",shape="FlowInput")`) takes
/// a leading letter and at most 99 further characters, so this is 100 characters the boundary
/// validator accepts and no definition below declares.
fn longest_node_name() -> String {
    let mut name = "A".to_string();
    name.push_str(&"b".repeat(99));
    name
}

/// One scenario's flow: the alias to execute it through, and the input node of the version
/// that alias routes to.
struct Executable {
    flow: String,
    alias: String,
    input_node: String,
}

/// One refused start: which scenario it addresses, the node its input names, and the input
/// node the refusal must provide.
struct Row {
    case: &'static str,
    /// Index into the scenarios below.
    scenario: usize,
    submitted: String,
}

#[tokio::test]
async fn a_start_whose_input_is_not_the_versions_input_node_is_refused_and_starts_nothing() {
    let emulator = Emulator::new();
    let setup = "the versions a start enters";

    // A draft whose input node carries the fixed name of the shared passthrough definition.
    let (draft_flow, _, draft_alias, _) = emulator
        .executable_flow(setup, "entered-at-the-draft", passthrough_definition())
        .await;

    // A draft whose input node carries another name, so the name the refusal provides can
    // only have come from the stored definition.
    let (named_flow, _, named_alias, _) = emulator
        .executable_flow(
            setup,
            "entered-at-a-named-node",
            named_passthrough("Entry", "Exit"),
        )
        .await;

    // A PUBLISHED version, whose draft has since moved to a definition with a differently
    // named input node: the version is what the alias routes to, so the version's own input
    // node is the one a refusal may name.
    let (versioned_flow, _) = emulator
        .create_flow("entered-at-a-published-version", named_passthrough("Entry", "Exit"))
        .await;
    emulator.prepare_flow(setup, &versioned_flow).await;
    let published = emulator.create_flow_version(setup, &versioned_flow).await;
    let (versioned_alias, _) = emulator
        .create_named_flow_alias(setup, &versioned_flow, "routes-to-a-version", &published)
        .await;
    emulator
        .update_flow(
            setup,
            &versioned_flow,
            "entered-at-a-published-version",
            named_passthrough("Begin", "End"),
        )
        .await;

    let scenarios = [
        Executable {
            flow: draft_flow,
            alias: draft_alias,
            input_node: "FlowInput".to_string(),
        },
        Executable {
            flow: named_flow,
            alias: named_alias,
            input_node: "Entry".to_string(),
        },
        Executable {
            flow: versioned_flow,
            alias: versioned_alias,
            input_node: "Entry".to_string(),
        },
    ];

    let rows = [
        Row {
            case: "a node name the definition does not hold",
            scenario: 0,
            submitted: "Elsewhere".to_string(),
        },
        Row {
            case: "a node the definition DOES hold, of another kind",
            scenario: 0,
            submitted: "FlowOutput".to_string(),
        },
        Row {
            case: "the input node's own name in another case",
            scenario: 0,
            submitted: "Flowinput".to_string(),
        },
        Row {
            case: "the longest node name the member admits",
            scenario: 0,
            submitted: longest_node_name(),
        },
        Row {
            case: "a flow whose input node carries another name",
            scenario: 1,
            submitted: "Elsewhere".to_string(),
        },
        Row {
            case: "the input node of the version being executed, named on another flow",
            scenario: 1,
            submitted: "FlowInput".to_string(),
        },
        Row {
            case: "the input node of the moved draft, not of the version being executed",
            scenario: 2,
            submitted: "Begin".to_string(),
        },
        Row {
            case: "a node name the executed version does not hold either",
            scenario: 2,
            submitted: "Elsewhere".to_string(),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let executable = &scenarios[row.scenario];
        let refused_name = format!("refused-{index}");
        let reply = emulator
            .start_flow_execution(
                &executable.flow,
                &executable.alias,
                &row.submitted,
                json!({ "data": "the document that never entered" }),
                Some(&refused_name),
            )
            .await;
        let body = reply.json(case);
        assert_eq!(
            (reply.status, reply.error_code(case), reply.message(case)),
            (
                400,
                "ValidationException".to_string(),
                not_the_input_node(&row.submitted, &executable.input_node)
            ),
            "case {case:?}: expected the refusal to name the submitted node and the input node \
             of the version being executed, got {body}"
        );

        // Nothing of the refused start reached this plane's own store: the execution the
        // request named is one no later read resolves.
        let reply = emulator
            .get_flow_execution(&executable.flow, &executable.alias, &refused_name)
            .await;
        assert_eq!(
            (reply.status, reply.error_code(case)),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: expected the refused start to have persisted no execution, got {}",
            reply.json(case)
        );
    }

    // The control of every scenario: the same alias entered at the name the refusals
    // provided runs, and is the ONE execution that alias lists.
    for (index, executable) in scenarios.iter().enumerate() {
        let case = "the accepted start of the same alias";
        let accepted_name = format!("accepted-{index}");
        let reply = emulator
            .start_flow_execution(
                &executable.flow,
                &executable.alias,
                &executable.input_node,
                json!({ "data": "the document that entered" }),
                Some(&accepted_name),
            )
            .await;
        let started = reply.json(case);
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected the start at {:?} to be served, got {} {started}",
            executable.input_node,
            reply.status
        );
        let execution_arn = started["executionArn"].as_str().unwrap_or_default().to_string();
        assert!(
            execution_arn.ends_with(&format!("/execution/{accepted_name}")),
            "case {case:?}: expected the started execution's own ARN, got {started}"
        );

        let reply = emulator
            .list_flow_executions(&executable.flow, Some(&executable.alias), "")
            .await;
        let listed = reply.json(case);
        assert_eq!(
            reply.status, 200,
            "case {case:?}: ListFlowExecutions must answer 200, got {} {listed}",
            reply.status
        );
        let listed = summaries(case, &listed);
        assert_eq!(
            listed
                .iter()
                .map(|summary| summary["executionArn"].as_str().unwrap_or_default())
                .collect::<Vec<_>>(),
            vec![execution_arn.as_str()],
            "case {case:?}: expected the alias to list only the accepted start, got {listed:?}"
        );
    }
}
