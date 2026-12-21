// SPDX-License-Identifier: CC0-1.0

//! The `aws:runCommand` action of an Automation runbook: the step that really SENDS a Run
//! Command document to the managed nodes it names and waits for the command to finish.
//!
//! "aws:runCommand — runs the specified commands" on one or more managed nodes (the Systems
//! Manager Automation action reference): the step names a Run Command document and the nodes
//! to run it on, and the automation goes on only once that command has reached a terminal
//! status — "the step is complete when the command completes", which is also what makes a
//! failed command fail the step.
//!
//! A command is not something this module performs itself: Run Command is this same service's
//! own surface, and a command the step sends is a command a client then reads back through
//! `ListCommands`, `ListCommandInvocations` and `GetCommandInvocation`. So the step CALLS
//! `SendCommand` and then READS the command it minted, through the same in-process seam an
//! `aws:executeAwsApi` step's call is dispatched on ([`super::aws_api_step`]) and signed as
//! the role the automation runs as — the effect is one real command of the account, with one
//! invocation per node, and what the step reports is what those reads answered.
//!
//! What the step produces is the action's own documented outputs: `CommandId`, `Status`,
//! `ResponseCode` and `Output` (same reference), each read off the command this step sent
//! rather than composed here.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, Instant};

use ::serde_json::{Map, Value};

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::{
    Answer, AwsAccess,
};

use super::{ActionOutcome, ClaimedAction, ACTION_CEILING};

/// The action this module runs, as the Automation action reference names it.
pub const ACTION_RUN_COMMAND: &str = "aws:runCommand";

/// The input naming the document the command runs: "DocumentName — the name of the Amazon Web
/// Services Systems Manager document (SSM document) to run" (same reference).
pub const DOCUMENT_NAME_INPUT: &str = "DocumentName";

/// The input naming the nodes it runs on (same reference), beside the `Targets` spelling of
/// the same thing.
pub const INSTANCE_IDS_INPUT: &str = "InstanceIds";

/// Every input `aws:runCommand` DEFINES, in the order the action reference lists them — each
/// of them a member `SendCommand` itself takes, which is what the step's call carries.
pub const RUN_COMMAND_INPUTS: &[&str] = &[
    DOCUMENT_NAME_INPUT,
    INSTANCE_IDS_INPUT,
    "Targets",
    "CloudWatchOutputConfig",
    "Comment",
    "DocumentHash",
    "DocumentHashType",
    "NotificationConfig",
    "OutputS3BucketName",
    "OutputS3KeyPrefix",
    "Parameters",
    "ServiceRoleArn",
    "TimeoutSeconds",
    "MaxConcurrency",
    "MaxErrors",
];

/// The outputs the action produces, as the reference names them.
pub const COMMAND_ID_OUTPUT: &str = "CommandId";
pub const STATUS_OUTPUT: &str = "Status";
pub const RESPONSE_CODE_OUTPUT: &str = "ResponseCode";
pub const OUTPUT_OUTPUT: &str = "Output";

/// This service's own signing name, and the three operations this step makes: the send, the
/// read of the command's own status, and the read of what one node's invocation came to.
const SSM_SERVICE: &str = "ssm";
const SEND_COMMAND: &str = "SendCommand";
const LIST_COMMANDS: &str = "ListCommands";
const LIST_COMMAND_INVOCATIONS: &str = "ListCommandInvocations";

/// How long the step waits for the command it sent to reach a terminal status, when the step
/// declares no `timeoutSeconds` window of its own.
///
/// CHOSEN, not an AWS duration: the wait happens inside the call that performs the step, so
/// this is the span this emulator gives one. It is above the span an invocation's move off
/// `Pending` is owed in (`crate::state::commands::INVOCATION_COMPLETES_AFTER`) plus what one
/// call of this seam may take ([`ACTION_CEILING`]), so a command whose node ran its script
/// settles inside it; a step the runbook gave a window is held to what is left of that window
/// instead ([`super::within`]).
pub const RUN_COMMAND_CEILING: Duration = crate::state::commands::INVOCATION_COMPLETES_AFTER
    .saturating_add(ACTION_CEILING);

/// How often the step looks again at the command it sent.
///
/// CHOSEN: short enough that a command settling on this emulator's own clock is noticed
/// straight away, and long enough that the wait is a handful of reads rather than a spin.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Send the command the step names, wait for it, and answer what the step came to.
pub async fn run(claimed: &ClaimedAction, access: Option<&AwsAccess>) -> ActionOutcome {
    let Some(document_name) = super::text_input(&claimed.inputs, DOCUMENT_NAME_INPUT) else {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} declares no {DOCUMENT_NAME_INPUT} to run",
            claimed.action, claimed.step_name
        ));
    };
    let Some(access) = access else {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} could not run {document_name}: this emulator has no \
             in-process seam to dispatch the call on",
            claimed.action, claimed.step_name
        ));
    };
    // Every input the action defines IS a member `SendCommand` takes, so the send carries the
    // step's own inputs: the document, the nodes it names or describes, the parameters it
    // passes to that document, and the output, notification and rate members beside them.
    let mut sent = Map::new();
    for (member, value) in &claimed.inputs {
        if RUN_COMMAND_INPUTS.contains(&member.as_str()) {
            sent.insert(member.clone(), value.clone());
        }
    }
    let answer = match call(claimed, access, SEND_COMMAND, &Value::Object(sent)).await {
        Ok(answer) => answer,
        Err(outcome) => return outcome,
    };
    let document: Value = ::serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    let Some(command_id) = document
        .get("Command")
        .and_then(|command| command.get("CommandId"))
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} sent the command but Run Command reported no CommandId \
             for it",
            claimed.action, claimed.step_name
        ));
    };
    // The command's own status, read until it is one a command does not leave again: the
    // automation goes on when the command is complete, so this is the step's wait.
    let deadline = Instant::now() + super::within(claimed, RUN_COMMAND_CEILING);
    let status = loop {
        let answered = match call(
            claimed,
            access,
            LIST_COMMANDS,
            &::serde_json::json!({ "CommandId": command_id }),
        )
        .await
        {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        let status = command_status(&answered.body);
        if crate::state::commands::is_terminal_status(&status) {
            break status;
        }
        if Instant::now() >= deadline {
            // Nothing about the command is established yet — it is still running — so the
            // step stays parked and a later call reads it again rather than this one
            // recording an outcome the command has not reached.
            return ActionOutcome::NotRun(format!(
                "the command {command_id} the {} action of step {} sent has not reached a \
                 terminal status yet",
                claimed.action, claimed.step_name
            ));
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    };
    // What ONE node's invocation came to, which is where the action's `ResponseCode` and
    // `Output` come from: "the output of the command" is the per-node plugin's own, asked for
    // with the details the read only reports when asked.
    let invocations = match call(
        claimed,
        access,
        LIST_COMMAND_INVOCATIONS,
        &::serde_json::json!({ "CommandId": command_id, "Details": true }),
    )
    .await
    {
        Ok(answer) => answer,
        Err(outcome) => return outcome,
    };
    let (response_code, output) = first_invocation_result(&invocations.body);
    let mut produced: BTreeMap<String, Vec<String>> = BTreeMap::new();
    produced.insert(COMMAND_ID_OUTPUT.to_string(), vec![command_id.clone()]);
    produced.insert(STATUS_OUTPUT.to_string(), vec![status.clone()]);
    if let Some(response_code) = response_code {
        produced.insert(
            RESPONSE_CODE_OUTPUT.to_string(),
            vec![response_code.to_string()],
        );
    }
    if let Some(output) = output {
        produced.insert(OUTPUT_OUTPUT.to_string(), vec![output]);
    }
    // "The step is complete when the command completes": a command that ended anywhere but
    // `Success` is what fails the step, worded with the status Run Command itself reports for
    // it.
    if status != crate::state::commands::INVOCATION_STATUS_SUCCESS {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} ran {document_name} as command {command_id}, which \
             ended {status}",
            claimed.action, claimed.step_name
        ));
    }
    ActionOutcome::Succeeded(produced)
}

/// Make ONE of this step's calls, answering the called service's own answer or the outcome the
/// step is reported with when the call was refused or not made at all.
async fn call(
    claimed: &ClaimedAction,
    access: &AwsAccess,
    api: &str,
    body: &Value,
) -> Result<Answer, ActionOutcome> {
    // The span this call is given: the action's own ceiling, cut short by what is left of the
    // step's own `timeoutSeconds` window ([`super::within`]).
    let within_span = super::within(claimed, ACTION_CEILING);
    match access
        .call_within(
            SSM_SERVICE,
            api,
            &claimed.region,
            &body.to_string(),
            within_span,
        )
        .await
    {
        Ok(answer) if (200..300).contains(&answer.status) => Ok(answer),
        Ok(answer) => Err(ActionOutcome::Verification(
            super::aws_api_step::client_error(api, &answer),
        )),
        // A call that did not finish inside the step's OWN window established nothing: the
        // step stays parked and is reported as having outlived that window rather than as a
        // call this emulator refused.
        Err(_) if super::window_closed(claimed) => Err(ActionOutcome::NotRun(format!(
            "the {} action of step {} did not finish inside the window its timeoutSeconds gave \
             it",
            claimed.action, claimed.step_name
        ))),
        Err(refusal) => Err(ActionOutcome::Failed(format!(
            "The {} action of step {} could not call {SSM_SERVICE}:{api}: {}",
            claimed.action,
            claimed.step_name,
            super::aws_api_step::not_made(&refusal, within_span)
        ))),
    }
}

/// The status the command this step sent is reported at, read off the answer of the read that
/// reports commands.
///
/// A read that reports no command at all leaves the status empty, which is no terminal status:
/// the step goes on waiting for the command it minted rather than treating a missing row as an
/// outcome.
fn command_status(body: &str) -> String {
    let document: Value = ::serde_json::from_str(body).unwrap_or(Value::Null);
    document
        .get("Commands")
        .and_then(Value::as_array)
        .and_then(|commands| commands.first())
        .and_then(|command| command.get("Status"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The exit code and the output of the FIRST invocation the command reports, which is what the
/// action's `ResponseCode` and `Output` carry.
///
/// Read off the plugin that ran on that node — the step the node's agent performed — because
/// that is what holds the code the script exited with and what it wrote. `None` for a command
/// no node has finished yet, which carries no plugin at all.
fn first_invocation_result(body: &str) -> (Option<i64>, Option<String>) {
    let document: Value = ::serde_json::from_str(body).unwrap_or(Value::Null);
    let Some(plugin) = document
        .get("CommandInvocations")
        .and_then(Value::as_array)
        .and_then(|invocations| invocations.first())
        .and_then(|invocation| invocation.get("CommandPlugins"))
        .and_then(Value::as_array)
        .and_then(|plugins| plugins.first())
    else {
        return (None, None);
    };
    (
        plugin.get("ResponseCode").and_then(Value::as_i64),
        plugin
            .get("Output")
            .and_then(Value::as_str)
            .map(str::to_string),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One answer of a read, as its body reads.
    fn answered(body: Value) -> String {
        body.to_string()
    }

    /// RULE: the status the step waits on is the status the read of commands reports for the
    /// command this step sent, and an answer carrying no command reports no status at all — so
    /// the step keeps waiting rather than reading a missing row as an outcome.
    ///
    /// The rows span what the reading generalises over: each status a command carries, an
    /// answer with no commands in it, and an answer that is no document at all.
    #[test]
    fn the_status_the_step_waits_on_is_the_one_the_command_is_reported_at() {
        let rows: &[(&str, String, &str, bool)] = &[
            (
                "a command still pending",
                answered(::serde_json::json!({"Commands": [{"Status": "Pending"}]})),
                "Pending",
                false,
            ),
            (
                "a command in progress",
                answered(::serde_json::json!({"Commands": [{"Status": "InProgress"}]})),
                "InProgress",
                false,
            ),
            (
                "a command that succeeded",
                answered(::serde_json::json!({"Commands": [{"Status": "Success"}]})),
                "Success",
                true,
            ),
            (
                "a command that failed",
                answered(::serde_json::json!({"Commands": [{"Status": "Failed"}]})),
                "Failed",
                true,
            ),
            (
                "a command that timed out",
                answered(::serde_json::json!({"Commands": [{"Status": "TimedOut"}]})),
                "TimedOut",
                true,
            ),
            (
                "an answer reporting no command",
                answered(::serde_json::json!({"Commands": []})),
                "",
                false,
            ),
            (
                "an answer that is no document",
                "not a document".to_string(),
                "",
                false,
            ),
        ];
        for (case, body, expected, terminal) in rows {
            let read = command_status(body);
            assert_eq!(
                &read, expected,
                "case {case:?}: expected the status {expected:?}, got {read:?}"
            );
            let reached = crate::state::commands::is_terminal_status(&read);
            assert_eq!(
                reached, *terminal,
                "case {case:?}: expected terminal={terminal}, got {reached}"
            );
        }
    }

    /// RULE: the action's `ResponseCode` and `Output` are the exit code and the output of the
    /// invocation's own plugin, and a command no node has finished carries neither.
    #[test]
    fn the_exit_code_and_output_come_from_the_invocations_own_plugin() {
        let with_plugin = answered(::serde_json::json!({
            "CommandInvocations": [{
                "InstanceId": "i-0123456789abcdef0",
                "CommandPlugins": [{"ResponseCode": 0, "Output": "ready\n"}]
            }]
        }));
        let (code, output) = first_invocation_result(&with_plugin);
        assert_eq!(
            (code, output.clone()),
            (Some(0), Some("ready\n".to_string())),
            "case \"a finished invocation\": expected the plugin's code and output, got \
             {code:?} and {output:?}"
        );
        let without = answered(::serde_json::json!({
            "CommandInvocations": [{"InstanceId": "i-0123456789abcdef0"}]
        }));
        let (code, output) = first_invocation_result(&without);
        assert_eq!(
            (code, output.clone()),
            (None, None),
            "case \"an invocation with no plugin yet\": expected nothing, got {code:?} and \
             {output:?}"
        );
    }
}
