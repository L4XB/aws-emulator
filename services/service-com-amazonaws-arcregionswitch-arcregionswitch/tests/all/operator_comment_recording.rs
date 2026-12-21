// SPDX-License-Identifier: CC0-1.0

//! What the comment an operator call carries becomes, across EVERY call that carries one.
//!
//! THE RULE UNDER TEST, asserted over a SET of inputs rather than one recorded case: the
//! `ExecutionComment` a call about a plan execution carries is recorded ON that execution
//! and is what the execution reports from then on — whichever of the four operations
//! carried it, whatever that call did to the execution, and whether or not the call changed
//! anything else; a call carrying none leaves the comment the execution already reports
//! where it was. Every reader of the stored record reports the same comment, since both
//! project the same execution: `GetPlanExecution` (`comment`) and the
//! `AbbreviatedExecution` `ListPlanExecutions` reports.
//!
//! The rows differ along what the rule generalises over: the operation carrying the comment
//! (`ApprovePlanExecutionStep`, `CancelPlanExecution`, `UpdatePlanExecution` and
//! `UpdatePlanExecutionStep` — the four whose input carries an `ExecutionComment`), the
//! action it asks for (every value of `Approval`, and the execution-level and step-level
//! actions, including one that finds nothing to change), and the comment the request carries
//! — none, one of its own, and one filling the published maximum length of
//! `ExecutionComment`.
//!
//! Each row drives a different one of the state transitions that record a comment, so the
//! one function all of them write it through is exercised from every call that reaches it.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::EXECUTION_START_SPAN;

use crate::switch_support::{approval_step, get_execution, plan_with_steps, Emulator};

/// The Region every plan below is executed in.
const TARGET_REGION: &str = "us-west-2";

/// The one step of every plan below: a manual-approval gate, so the clock stops the
/// execution on it and every call below has a started, unfinished step to act on.
const GATE: &str = "Gate";

/// The comment `StartPlanExecution` records on the execution, which a later call carrying
/// no comment of its own must leave in place.
const STARTING_COMMENT: &str = "started by the runbook";

/// The maximum length `ExecutionComment` allows, from
/// `smithy_query(query="shape", shape="ExecutionComment",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`
/// (`@length(max: 1024)`).
const COMMENT_MAX_LEN: usize = 1024;

/// Which operator call a row drives, and what it asks for.
#[derive(Clone, Copy)]
enum Call {
    /// `ApprovePlanExecutionStep` with one value of the model's `Approval` enum
    /// (`approve | decline`).
    Decide(&'static str),
    /// `UpdatePlanExecution` with one `UpdatePlanExecutionAction`.
    UpdateExecution(&'static str),
    /// `UpdatePlanExecutionStep` with one `UpdatePlanExecutionStepAction`.
    UpdateStep(&'static str),
    /// `CancelPlanExecution`, which carries no action of its own.
    Cancel,
}

impl Call {
    /// The operation name the call travels as, for the assertion messages.
    fn operation(self) -> &'static str {
        match self {
            Self::Decide(_) => "ApprovePlanExecutionStep",
            Self::UpdateExecution(_) => "UpdatePlanExecution",
            Self::UpdateStep(_) => "UpdatePlanExecutionStep",
            Self::Cancel => "CancelPlanExecution",
        }
    }

    /// How the row reads in a case name.
    fn described(self) -> String {
        match self {
            Self::Decide(approval) => format!("ApprovePlanExecutionStep({approval})"),
            Self::UpdateExecution(action) => format!("UpdatePlanExecution({action})"),
            Self::UpdateStep(action) => format!("UpdatePlanExecutionStep({action})"),
            Self::Cancel => "CancelPlanExecution".to_string(),
        }
    }
}

/// What comment a row's request carries.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Comment {
    /// The request carries none: the member is left out, or empty where the model makes it
    /// required.
    None,
    /// An ordinary comment of the row's own.
    Own,
    /// One filling the member's published length.
    Longest,
}

/// Every call that carries an `ExecutionComment`, and every action each one can ask for
/// here: the execution-level actions (one of which finds nothing to change, since a running
/// execution is not waiting on a `resume`), both step-level actions, and both decisions.
const CALLS: &[Call] = &[
    Call::Decide("approve"),
    Call::Decide("decline"),
    Call::UpdateExecution("pause"),
    Call::UpdateExecution("resume"),
    Call::UpdateExecution("switchToUngraceful"),
    Call::UpdateStep("skip"),
    Call::UpdateStep("switchToUngraceful"),
    Call::Cancel,
];

/// The comment variants each of those calls is driven with.
const COMMENTS: &[Comment] = &[Comment::None, Comment::Own, Comment::Longest];

/// The comment a case's request carries, and `None` when it carries none.
fn comment_of(comment: Comment, call: Call) -> Option<String> {
    match comment {
        Comment::None => None,
        Comment::Own => Some(format!("operator note for {}", call.described())),
        Comment::Longest => Some("c".repeat(COMMENT_MAX_LEN)),
    }
}

/// Start an `activate` execution of `plan_arn` carrying [`STARTING_COMMENT`], and return
/// its id.
async fn start_with_comment(emulator: &Emulator, case: &str, plan_arn: &str) -> String {
    let (status, started) = emulator
        .call(
            "StartPlanExecution",
            &json!({
                "planArn": plan_arn,
                "targetRegion": TARGET_REGION,
                "action": "activate",
                "comment": STARTING_COMMENT,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartPlanExecution expected 200, got {status} with {started}"
    );
    started["executionId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Drive one call at the gate, carrying `comment` when the case carries one.
async fn operator_call(
    emulator: &Emulator,
    call: Call,
    plan_arn: &str,
    execution_id: &str,
    comment: Option<&String>,
) -> (u16, Value) {
    let mut body = json!({"planArn": plan_arn, "executionId": execution_id});
    match call {
        Call::Decide(approval) => {
            body["stepName"] = json!(GATE);
            body["approval"] = json!(approval);
        }
        Call::UpdateExecution(action) => body["action"] = json!(action),
        Call::UpdateStep(action) => {
            body["stepName"] = json!(GATE);
            body["actionToTake"] = json!(action);
            // Modelled required, documented optional: an empty one carries none.
            body["comment"] = json!("");
        }
        Call::Cancel => {}
    }
    if let Some(comment) = comment {
        body["comment"] = json!(comment);
    }
    emulator.call(call.operation(), &body).await
}

/// The `comment` the `AbbreviatedExecution` projection of one execution reports.
async fn listed_comment(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let (status, page) = emulator
        .call("ListPlanExecutions", &json!({"planArn": plan_arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutions expected 200, got {status} with {page}"
    );
    page["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["executionId"].as_str() == Some(execution_id))
        .map(|item| item["comment"].clone())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn every_operator_call_records_the_comment_it_carries_on_the_execution() {
    for (index, (call, carried)) in CALLS
        .iter()
        .flat_map(|call| COMMENTS.iter().map(move |comment| (*call, *comment)))
        .enumerate()
    {
        let carries = match carried {
            Comment::None => "carrying no comment",
            Comment::Own => "carrying a comment",
            Comment::Longest => "carrying the longest comment the member allows",
        };
        let case = format!("{} {carries}", call.described());
        let case = case.as_str();
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(
            &emulator,
            case,
            &format!("operator-comment-{index}"),
            vec![approval_step(GATE)],
        )
        .await;
        let execution_id = start_with_comment(&emulator, case, &plan_arn).await;

        // The clock reaches the gate, which is where every call below has a step to act on.
        // Applying what the clock WOULD owe is what gets there without waiting for it.
        emulator.settle_ahead(EXECUTION_START_SPAN);
        let waiting = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            waiting["executionState"],
            json!("pendingManualApproval"),
            "case {case:?}: expected the execution standing on its gate, got {}",
            waiting["executionState"]
        );
        assert_eq!(
            waiting["comment"],
            json!(STARTING_COMMENT),
            "case {case:?}: expected the comment the start carried, got {}",
            waiting["comment"]
        );

        let comment = comment_of(carried, call);
        let (status, answered) =
            operator_call(&emulator, call, &plan_arn, &execution_id, comment.as_ref()).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: {} expected 200, got {status} with {answered}",
            call.operation()
        );

        // The execution reports the comment the call carried; one carrying none leaves the
        // comment the execution already had.
        let expected = comment.unwrap_or_else(|| STARTING_COMMENT.to_string());
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            after["comment"],
            json!(expected),
            "case {case:?}: expected the execution to report {expected:?}, got {}",
            after["comment"]
        );
        // Both readers project the same stored record, so they cannot disagree.
        let listed = listed_comment(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            listed,
            json!(expected),
            "case {case:?}: expected ListPlanExecutions to report {expected:?}, got {listed}"
        );
    }
}
