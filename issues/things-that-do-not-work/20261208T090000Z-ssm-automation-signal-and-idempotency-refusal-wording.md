Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.approval-signal-from-a-principal-not-named-as-approver-rejected ssm.automation-approval-reject-signal-from-listed-approver-fails-execution ssm.interactive-start-step-out-of-order-rejected ssm.resume-signal-to-a-cancelled-automation-rejected ssm.resume-signal-to-a-cancelled-paused-automation-rejected ssm.start-automation-reused-client-token-with-other-parameters-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.approval-signal-from-a-principal-not-named-as-approver-rejected|run#27|AssertionError|assert got == expected, (
Issue-Key: ssm.automation-approval-reject-signal-from-listed-approver-fails-execution|run#27|AssertionError|assert [(d.get("Approver"), d.get("Decision"), d.get("Comment")) for d in decisions] == [
Issue-Key: ssm.interactive-start-step-out-of-order-rejected|run#17|AssertionError|assert message == (
Issue-Key: ssm.resume-signal-to-a-cancelled-automation-rejected|run#19|AssertionError|assert message.startswith("Failed to process signal Resume, automation ") and message.endswith(
Issue-Key: ssm.resume-signal-to-a-cancelled-paused-automation-rejected|run#23|AssertionError|assert message.replace(stopped_id, "<execution-id>") == (
Issue-Key: ssm.start-automation-reused-client-token-with-other-parameters-rejected|run#14|AssertionError|message.startswith(head)
Issue-Related: 20261127T125407Z-ssm-7-causes-stopautomationexecution-refuses-a-running-execution.md
Issue-Related: 20261124T150000Z-ssm-sendautomationsignal-invalid-state-refusal-message.md

# ssm Automation: the refusal MESSAGES of a signal, of an approval from a principal that is not an approver, and of a reused ClientToken are emulator-authored, and the `ApproverDecisions` entry's members are unconfirmed

> _Filed by the fixer of `20261127T125407Z-ssm-7-causes-stopautomationexecution-refuses-a-running-execution.md`,
> which carried these replay keys. That report's BEHAVIOUR causes are resolved — a cancellation of
> an automation that has ended is served, the `aws:approve` gate now admits an answer only from a
> principal its `Approvers` names, the decision is recorded as the gate step's own outputs, an
> `Interactive` execution runs and ends only where its caller says, and the `signalType` enum
> refusal states the member and the accepted set alone. These causes are NOT resolved: each needs a
> recorded SENTENCE (or a recorded member set) that no artifact available to a fixer discloses, so
> they are filed on their own rather than lost when that report moved._

## Operation
SendAutomationSignal, StartAutomationExecution

## Description
Five refusal messages and one output shape, each of which the replay compares against a recorded
value the corpus withholds. For every one of them the STATUS (400), the modelled error CLASS and the
untouched-execution effect are settled and already right; the message TEXT is the whole remaining
divergence.

- Cause 1 of 4: the refusal of a signal the execution's state does not admit. The check of
  `ssm.resume-signal-to-a-cancelled-automation-rejected` asserts
  `message.startswith("Failed to process signal Resume, automation ") and message.endswith(<tail>)`
  — so the LEADING text is disclosed by the key and is what the emulator now renders, while `<tail>`
  is not. `ssm.resume-signal-to-a-cancelled-paused-automation-rejected` compares the whole sentence
  with the execution id redacted, and `ssm.interactive-start-step-out-of-order-rejected` compares it
  exactly. The emulator renders the disclosed leading text, the execution id from the request and the
  modelled `InvalidAutomationSignalException` sentence after it
  (`crate::state::automation::signal_not_valid_message`).
- Cause 2 of 4: the refusal of an `Approve` from a principal the `aws:approve` step's `Approvers`
  does not name. The check compares `(Error.Code, Error.Message)` against a recorded pair
  (`assert got == expected`), and redacts both the caller ARN and the approver ARN in its own
  assertion text, which suggests the recorded message names one or both. The emulator answers 400
  `InvalidAutomationSignalException` with the class message above; neither the code nor the message
  is confirmed.
- Cause 3 of 4: the members of one `ApproverDecisions` entry. The output NAME is confirmed — the
  check reads `ApproverDecisions` off the gate step and parses each entry as a JSON object — and the
  sibling `ApprovalStatus` assertion passes against `["Rejected"]`. What the check then compares is
  `[(d.get("Approver"), d.get("Decision"), d.get("Comment")) for d in decisions]` against a recorded
  list. The emulator records `Approver` as the approver the step names (the role ARN the runbook
  declared), `Decision` as `Approved`/`Rejected` and `Comment` as the signal's payload comment; the
  caller's own session ARN was tried for `Approver` too. Which of those three members diverges is
  not disclosed.
- Cause 4 of 4: the `IdempotentParameterMismatch` message of a start reusing a `ClientToken` with
  other parameters. The check asserts `message.startswith(head)` where `head` is built from the
  token; the emulator's sentence names the token first and the execution already running under it,
  and does not match.

## Evidence
Replaying the units of the parent report, with the behaviour causes fixed, leaves exactly these six
keys failing, each on message text or on the decision entry's members. The replay withholds
`expected` for a check unit (`"expected": ""`), no file in the checkout carries the recorded
sentence, and the same wall is recorded for the neighbouring refusal in
`20261124T150000Z-ssm-sendautomationsignal-invalid-state-refusal-message.md`, where 15 candidate
sentences were each built and re-replayed and every one diverged.

Candidates built and re-replayed for these causes, all diverging:

- the invalid-state refusal: `"… automation <id> is in Cancelled status."`;
  `"… automation <id> is in Cancelled status. Signal request is only supported in Waiting status."`;
  `"… automation <id> is in Cancelled state."`; `"… automation <id> is in a terminal state."`;
  `"… automation <id> is not in Waiting status."`
- the out-of-order `StartStep`: `"… automation <id> is not waiting at step <named>."`;
  `"… step <named> is not in Waiting status."`; `"… automation <id> is waiting at step <parked>."`
- the non-approver refusal: `"… automation <id> is not waiting for approval from <caller>."`;
  `"… <caller> is not an approver for step <step>."`;
  `"… <caller> is not an approver for step <step>. The approvers are [<approvers>]."`;
  `"… <caller> is not an approver of automation <id>."`
- the `ClientToken` mismatch: `"The ClientToken <token> was already used to start automation
  execution <id>, with different parameters"` (the text in the tree);
  `"The ClientToken <token> is already in use with different parameters."`;
  `"The client token <token> was already used to start automation execution <id>, with different
  parameters"`; `"The ClientToken <token> was already used with different parameters."`;
  `"The ClientToken <token> is already in use for automation execution <id>, with different
  parameters."`
- the decision entry: `Approver` as the caller's assumed-role session ARN, and as the approver the
  step names.

So each of these causes needs the recorded response quoted in the report, the way cause 5 of
`20261115T084659Z-ssm-10-net-new-behavioral-causes-maintenance-window.md` quoted the `StopStep`
sentence. With the sentence in hand each is a one-function change
(`crate::state::automation::signal_not_valid_message`, the approval refusal in
`src/ops/send_automation_signal.rs`, `StepExecutionRecord::record_decision` and the
`IdempotentParameterMismatch` arm of `src/ops/start_automation_execution.rs`).

## Steps to Reproduce
1. Create an Automation runbook whose steps are `aws:pause` then `aws:executeAwsApi`, start it, wait
   until it is `Waiting`, stop it, then `SendAutomationSignal` `Resume` naming the paused step:
   observe 400 `InvalidAutomationSignalException` and compare the message with the recorded one.
2. Start a runbook in `Interactive` mode and send `StartStep` for a step it is not waiting at:
   compare the message.
3. Create a runbook with an `aws:approve` step naming one approver, start it, and send `Approve` as
   a principal that is not that approver: compare `(Error.Code, Error.Message)`.
4. Send `Reject` as the listed approver and read the gate step's `Outputs.ApproverDecisions`:
   compare the `Approver`, `Decision` and `Comment` of its entry.
5. Call `StartAutomationExecution` twice with the same `ClientToken` and different `Parameters`:
   compare the `IdempotentParameterMismatch` message.
