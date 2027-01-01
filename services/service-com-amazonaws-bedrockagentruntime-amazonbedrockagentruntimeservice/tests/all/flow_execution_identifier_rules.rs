// SPDX-License-Identifier: CC0-1.0

//! How the execution-scoped operations of the flow surface read the identifiers a request
//! addresses one execution by — `GetExecutionFlowSnapshot`, `GetFlowExecution`,
//! `ListFlowExecutionEvents` and `StopFlowExecution`, which bind the same three `@httpLabel`
//! members.
//!
//! THE RULES UNDER TEST:
//!
//! * `executionIdentifier` admits either a bare `flowExecutionName` or the execution's whole
//!   ARN. A value offered in ARN form that is NOT a flow-execution ARN of the addressed flow
//!   is a malformed REQUEST, not an absent resource: it earns the modelled
//!   `ValidationException` (HTTP 400) with this plane's fixed sentence for a bad execution
//!   ARN, decided before the execution store is consulted, while a bare name naming no
//!   execution still earns the `ResourceNotFoundException` (404) a client retries;
//! * a value longer than an `@httpLabel` member's modelled `@length` bound is refused with the
//!   constraint clause: the submitted value, the member path and the bound the model declares.
//!
//! The tables span what those rules generalise over: which operation carried the identifier,
//! what makes an ARN unmintable here (another account, another Region, another flow), what
//! makes a label name no resource of its kind at all, the contrasting forms that are NOT a
//! request fault (the bare name, the ARN of the addressed execution, an ARN of another alias of
//! this plane), and how far past the bound an over-length label runs. A `flowIdentifier` of
//! another form than its own shape admits cannot reach these rules — its `@pattern` refuses it
//! first, as the constraint-layer suite below shows for `executionIdentifier` — so the
//! ill-formed-label rows are the alias the model's own pattern admits at any length.

use serde_json::json;

use crate::agent_and_flow_invocations::{
    execution_arn, execution_not_found, label, passthrough_definition,
};
use crate::agent_memory::{Emulator, Reply, ACCOUNT_KEY, NOT_FOUND, REGION};

/// The wire code and status of a request fault.
const VALIDATION: (&str, u16) = ("ValidationException", 400);

/// The account id every ARN this emulator mints carries, which is the only account a
/// flow-execution ARN this plane could have minted names.
const ACCOUNT: &str = "000000000000";

/// The fixed text this plane states for an `executionIdentifier` offered in ARN form that is
/// no flow-execution ARN of the addressed flow. Spelled here rather than read from the crate,
/// so the test pins the wire text.
const INVALID_EXECUTION_ARN: &str = "Invalid flow execution arn provided in the request";

/// The fixed text this plane states when the ARN's alias segment names another alias than the
/// `flowAliasIdentifier` label does: the pair disagrees about the alias, which is its own
/// request fault.
const ALIAS_MISMATCH: &str = "The Flow Alias Id in the FlowAliasIdentifier does not match the \
                              Flow Alias Id in the FlowExecutionIdentifier. Please confirm the \
                              Flow Alias Ids match when using an Arn for the \
                              FlowExecutionIdentifier.";

/// The `@length` ceiling the three identifier members of these operations carry
/// (`smithy_query(query="operation",operation="GetExecutionFlowSnapshot")` -> each of
/// `flowIdentifier`, `flowAliasIdentifier` and `executionIdentifier` is `len ..2048`).
const IDENTIFIER_MAX_LENGTH: usize = 2048;

/// The four execution-scoped operations, each as the path it binds and the method it answers
/// on: the rules below hold for every one of them, because all four read the same three
/// labels through the same resolution.
///
/// (the operation, its method, the suffix after `/executions/{executionIdentifier}`; the
/// listing's suffix carries the `eventType` its model requires)
const EXECUTION_SCOPED: &[(&str, &str, &str)] = &[
    ("GetExecutionFlowSnapshot", "GET", "/flowsnapshot"),
    ("GetFlowExecution", "GET", ""),
    ("ListFlowExecutionEvents", "GET", "/events?eventType=Node"),
    ("StopFlowExecution", "POST", "/stop"),
];

impl Emulator {
    /// One call to the execution-scoped operation `suffix` names, over the modelled URI.
    async fn execution_scoped(
        &self,
        method: &str,
        suffix: &str,
        flow: &str,
        alias: &str,
        execution: &str,
    ) -> Reply {
        let body = (method == "POST").then(|| json!({}));
        self.bedrock(
            ACCOUNT_KEY,
            method,
            &format!(
                "/flows/{}/aliases/{}/executions/{}{suffix}",
                label(flow),
                label(alias),
                label(execution)
            ),
            body,
        )
        .await
    }
}

/// RULE: an `executionIdentifier` offered in ARN form that this plane could not itself have
/// minted for the addressed flow is a fault in the REQUEST — the modelled
/// `ValidationException` (400) with the fixed sentence for a bad execution ARN — on every
/// execution-scoped operation, whatever makes the ARN unmintable.
#[tokio::test]
async fn an_unmintable_execution_arn_is_refused_as_a_request_fault() {
    let emulator = Emulator::new();
    let case = "the setup the refusals below are addressed through";
    let (flow, _, alias, _) = emulator
        .executable_flow(case, "execution-arn-rules", passthrough_definition())
        .await;
    let (other_flow, _, _, _) = emulator
        .executable_flow(case, "execution-arn-rules-other", passthrough_definition())
        .await;
    let started = emulator
        .start_flow_execution(
            &flow,
            &alias,
            "FlowInput",
            json!({ "data": "the only execution here" }),
            Some("held"),
        )
        .await;
    assert_eq!(
        started.status,
        200,
        "setup: StartFlowExecution must answer 200, got {} {:?}",
        started.status,
        started.json(case)
    );

    // (why the ARN is no flow-execution ARN of this plane, the identifier the request carries).
    // Every row is a value the modelled `@pattern` ADMITS — an ARN whose shape that pattern
    // refuses never reaches this rule at all (the sibling test below) — so what each row is
    // about is the place the ARN names rather than its spelling.
    let rows: Vec<(&str, String)> = vec![
        (
            "an ARN of another account",
            format!(
                "arn:aws:bedrock:{REGION}:111122223333:flow/{flow}/alias/{alias}/execution/held"
            ),
        ),
        (
            "an ARN of a second other account",
            format!(
                "arn:aws:bedrock:{REGION}:999999999999:flow/{flow}/alias/{alias}/execution/held"
            ),
        ),
        (
            "an ARN of another account naming an execution nothing started",
            format!(
                "arn:aws:bedrock:{REGION}:111122223333:flow/{flow}/alias/{alias}\
                 /execution/never-started"
            ),
        ),
        (
            "an ARN naming another flow of this plane than the path does",
            execution_arn(&other_flow, &alias, "held"),
        ),
        (
            "an ARN naming a flow this plane holds nothing for",
            execution_arn("ABCDEFGHIJ", &alias, "held"),
        ),
        (
            "an ARN naming another flow AND another account",
            format!(
                "arn:aws:bedrock:{REGION}:111122223333:flow/{other_flow}/alias/{alias}\
                 /execution/held"
            ),
        ),
        (
            // Every identifier of this request is read against ONE notion of where a resource
            // is, the place the caller addressed: an ARN naming another Region names an
            // execution of another endpoint's store.
            "an ARN naming another Region than the request addresses",
            format!(
                "arn:aws:bedrock:eu-central-1:{ACCOUNT}:flow/{flow}/alias/{alias}/execution/held"
            ),
        ),
    ];

    for (reason, identifier) in rows {
        for (operation, method, suffix) in EXECUTION_SCOPED {
            let case = format!("{reason}, on {operation}");
            let case = case.as_str();
            let reply = emulator
                .execution_scoped(method, suffix, &flow, &alias, &identifier)
                .await;
            assert_eq!(
                (reply.status, reply.error_code(case).as_str()),
                (VALIDATION.1, VALIDATION.0),
                "case {case:?}: expected a {} {}, got {} {:?}",
                VALIDATION.1,
                VALIDATION.0,
                reply.status,
                reply.json(case)
            );
            assert_eq!(
                reply.message(case),
                INVALID_EXECUTION_ARN,
                "case {case:?}: expected this plane's sentence for a bad execution ARN, got \
                 {:?}",
                reply.json(case)
            );
            assert_eq!(
                reply.header("x-amzn-errortype"),
                VALIDATION.0,
                "case {case:?}: expected the typed-exception header to name {}, got {:?}",
                VALIDATION.0,
                reply.header("x-amzn-errortype")
            );
        }
    }
}

/// RULE: an `executionIdentifier` whose SHAPE the modelled `@pattern` refuses is answered by
/// the constraint layer instead — the same 400 `ValidationException`, stating the member and
/// the requirement it broke — so the plane's own sentence for a bad execution ARN is reserved
/// for the values that shape admits.
#[tokio::test]
async fn an_execution_identifier_of_another_shape_is_refused_by_the_constraint_layer() {
    let emulator = Emulator::new();
    let case = "the flow the malformed identifiers are addressed through";
    let (flow, _, alias, _) = emulator
        .executable_flow(case, "execution-arn-shapes", passthrough_definition())
        .await;

    // Each row is an ARN form outside the modelled `@pattern`
    // (`^[a-zA-Z0-9-]{1,36}$|^(arn:aws:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:flow/[0-9a-zA-Z]{10}
    // /alias/[0-9a-zA-Z]{10}/execution/[a-zA-Z0-9-]{1,36})$`): another vendor's namespace,
    // another partition, another kind of resource, a resource field stopping short, an empty
    // execution name, a segment past it, and a value that ends before the resource field.
    let rows: Vec<(&str, String)> = vec![
        (
            "another vendor's namespace",
            format!("arn:aws:s3:{REGION}:{ACCOUNT}:flow/{flow}/alias/{alias}/execution/held"),
        ),
        (
            "another partition",
            format!(
                "arn:aws-cn:bedrock:{REGION}:{ACCOUNT}:flow/{flow}/alias/{alias}/execution/held"
            ),
        ),
        (
            "another kind of resource",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:session/held"),
        ),
        (
            "a resource field stopping at the alias",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:flow/{flow}/alias/{alias}"),
        ),
        (
            "no execution name at all",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:flow/{flow}/alias/{alias}/execution/"),
        ),
        (
            "a segment past the execution name",
            format!(
                "arn:aws:bedrock:{REGION}:{ACCOUNT}:flow/{flow}/alias/{alias}\
                 /execution/held/extra"
            ),
        ),
        (
            "a value ending before the resource field",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}"),
        ),
    ];

    for (reason, identifier) in rows {
        let case = format!("an execution identifier carrying {reason}");
        let case = case.as_str();
        let reply = emulator
            .execution_scoped("GET", "", &flow, &alias, &identifier)
            .await;
        assert_eq!(
            (reply.status, reply.error_code(case).as_str()),
            (VALIDATION.1, VALIDATION.0),
            "case {case:?}: expected a {} {}, got {} {:?}",
            VALIDATION.1,
            VALIDATION.0,
            reply.status,
            reply.json(case)
        );
        let message = reply.message(case);
        assert!(
            message.starts_with("1 validation error detected: ")
                && message.contains("at 'executionIdentifier' failed to satisfy constraint: "),
            "case {case:?}: expected the constraint clause about this member, got {message:?}"
        );
    }
}

/// RULE: the forms an `executionIdentifier` admits that are NOT a request fault keep answering
/// for themselves — the bare name and the ARN of the addressed execution both read the same
/// execution, a bare name nothing started is the 404, and an ARN whose alias segment names
/// another alias of this plane is the alias-pair refusal rather than the bad-ARN one.
#[tokio::test]
async fn the_admissible_identifier_forms_answer_for_themselves() {
    let emulator = Emulator::new();
    let case = "the setup the forms below are read against";
    let (flow, _, alias, _) = emulator
        .executable_flow(case, "execution-arn-contrast", passthrough_definition())
        .await;
    let (_, _, other_alias, _) = emulator
        .executable_flow(case, "execution-arn-contrast-other", passthrough_definition())
        .await;
    let started = emulator
        .start_flow_execution(
            &flow,
            &alias,
            "FlowInput",
            json!({ "data": "the only execution here" }),
            Some("held"),
        )
        .await;
    assert_eq!(
        started.status,
        200,
        "setup: StartFlowExecution must answer 200, got {} {:?}",
        started.status,
        started.json(case)
    );

    // (the form, the identifier it takes, the status and the message it earns; an empty
    // message is a served answer rather than a refusal)
    let rows: Vec<(&str, String, u16, &str)> = vec![
        (
            "the bare name of the execution the alias holds",
            "held".to_string(),
            200,
            "",
        ),
        (
            "the ARN of that same execution",
            execution_arn(&flow, &alias, "held"),
            200,
            "",
        ),
        (
            "a bare name nothing started on this alias",
            "never-started".to_string(),
            NOT_FOUND.1,
            "",
        ),
        (
            "an ARN whose alias segment names another alias of this plane",
            execution_arn(&flow, &other_alias, "held"),
            VALIDATION.1,
            ALIAS_MISMATCH,
        ),
    ];

    for (form, identifier, status, message) in rows {
        // `GetFlowExecution` is the read every form is checked through: it reports the
        // execution itself, so a served answer is visible in the body.
        let case = format!("{form}, on GetFlowExecution");
        let case = case.as_str();
        let reply = emulator
            .execution_scoped("GET", "", &flow, &alias, &identifier)
            .await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected {status}, got {} {:?}",
            reply.status,
            reply.json(case)
        );
        let expected_message = if status == NOT_FOUND.1 {
            execution_not_found()
        } else {
            message.to_string()
        };
        if status == 200 {
            assert_eq!(
                reply.json(case)["status"].as_str(),
                Some("Running"),
                "case {case:?}: expected the execution the identifier names to be reported, \
                 got {:?}",
                reply.json(case)
            );
        } else {
            assert_eq!(
                reply.message(case),
                expected_message,
                "case {case:?}: expected the sentence this class is worded with, got {:?}",
                reply.json(case)
            );
        }
    }
}

/// RULE: a value longer than an `@httpLabel` member's modelled `@length` ceiling is refused
/// with AWS's constraint clause — the error count, the submitted value, the member path and
/// the bound the model declares — on every operation binding that member.
///
/// The rows differ along how far past the ceiling the value runs, from one character to far
/// beyond it.
#[tokio::test]
async fn an_over_length_label_is_refused_with_the_constraint_clause() {
    /// The whole message one over-length `@length` violation earns.
    fn one_length_error(value: &str, member: &str, max: usize) -> String {
        format!(
            "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
             constraint: Member must have length less than or equal to {max}"
        )
    }

    let emulator = Emulator::new();
    let case = "the flow the over-length labels are addressed through";
    let (flow, _, _, _) = emulator
        .executable_flow(case, "over-length-label", passthrough_definition())
        .await;

    // Each row is a length past the ceiling: the first value outside it, a round number
    // beyond, and twice the ceiling.
    let rows = [
        IDENTIFIER_MAX_LENGTH + 1,
        IDENTIFIER_MAX_LENGTH + 64,
        IDENTIFIER_MAX_LENGTH * 2,
    ];

    for length in rows {
        // The alias label admits `[0-9a-zA-Z]+` at any length, so the ONLY requirement a
        // value of this shape breaks is the ceiling.
        let over_length = "Q".repeat(length);
        for (operation, method, suffix) in EXECUTION_SCOPED {
            let case = format!("a flowAliasIdentifier of {length} characters, on {operation}");
            let case = case.as_str();
            let reply = emulator
                .execution_scoped(method, suffix, &flow, &over_length, "held")
                .await;
            assert_eq!(
                (reply.status, reply.error_code(case).as_str()),
                (VALIDATION.1, VALIDATION.0),
                "case {case:?}: expected a {} {}, got {} {:?}",
                VALIDATION.1,
                VALIDATION.0,
                reply.status,
                reply.json(case)
            );
            assert_eq!(
                reply.message(case),
                one_length_error(&over_length, "flowAliasIdentifier", IDENTIFIER_MAX_LENGTH),
                "case {case:?}: expected AWS's constraint clause for the ceiling, got {:?}",
                reply.message(case)
            );
        }
    }
}

/// RULE: a value the `@length` ceiling ADMITS still has to be an identifier of its own kind —
/// the three labels together name one flow execution, the ids its ARN is spelled from — so a
/// `flowAliasIdentifier` the ceiling admits that names no alias at all is the plane's
/// request fault for an unaddressable execution rather than an absent one.
///
/// The rows differ along how the admitted value fails to name an alias: at the ceiling, well
/// under it, and one character off the id length this plane mints. The contrast is a
/// well-formed id of a flow and an alias this plane holds nothing for, which IS resolved and
/// answers 404.
#[tokio::test]
async fn a_label_the_ceiling_admits_that_names_no_alias_is_a_request_fault() {
    let emulator = Emulator::new();
    let case = "the flow the admitted labels are addressed through";
    let (flow, _, _, _) = emulator
        .executable_flow(case, "at-the-ceiling-label", passthrough_definition())
        .await;

    // (why the admitted value names no alias, the value)
    let rows: Vec<(&str, String)> = vec![
        ("a value exactly at the ceiling", "Q".repeat(IDENTIFIER_MAX_LENGTH)),
        ("a value far under the ceiling", "Q".repeat(32)),
        ("one character more than a minted id", "Q".repeat(11)),
        ("one character less than a minted id", "Q".repeat(9)),
    ];

    for (reason, alias) in rows {
        for (operation, method, suffix) in EXECUTION_SCOPED {
            let case = format!("{reason}, on {operation}");
            let case = case.as_str();
            let reply = emulator
                .execution_scoped(method, suffix, &flow, &alias, "held")
                .await;
            assert_eq!(
                (reply.status, reply.error_code(case).as_str()),
                (VALIDATION.1, VALIDATION.0),
                "case {case:?}: expected a {} {}, got {} {:?}",
                VALIDATION.1,
                VALIDATION.0,
                reply.status,
                reply.json(case)
            );
            assert_eq!(
                reply.message(case),
                INVALID_EXECUTION_ARN,
                "case {case:?}: expected this plane's sentence for an unaddressable execution, \
                 got {:?}",
                reply.json(case)
            );
        }
    }

    // The contrast: ids of the form this plane mints, for an alias it holds nothing for, are
    // RESOLVED — so the refusals above are about the form of the label and not about the
    // resources being absent.
    for (operation, method, suffix) in EXECUTION_SCOPED {
        let case = format!("a minted-form id this plane holds no alias for, on {operation}");
        let case = case.as_str();
        let reply = emulator
            .execution_scoped(method, suffix, &flow, "ZYXWVUTSRQ", "held")
            .await;
        assert_eq!(
            (reply.status, reply.error_code(case).as_str()),
            (NOT_FOUND.1, NOT_FOUND.0),
            "case {case:?}: expected the label to be resolved and answered {} {}, got {} {:?}",
            NOT_FOUND.1,
            NOT_FOUND.0,
            reply.status,
            reply.json(case)
        );
    }
}
