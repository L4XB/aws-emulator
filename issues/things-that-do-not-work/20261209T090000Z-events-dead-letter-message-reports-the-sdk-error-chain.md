Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.automation-target-missing-required-parameter-accepted-never-runs
Issue-Key: events__ssm.automation-target-missing-required-parameter-accepted-never-runs|run#43|AssertionError|assert got == {(
Issue-Commit: e1d8bf5dd1c526c369d31b357ca084fab9981b80

# events: the ERROR_CODE and ERROR_MESSAGE a dead letter reports for a target call the target's service REFUSED are not yet the pair AWS records

> _Note: this issue was identified against the code base at commit `e1d8bf5dd1c526c369d31b357ca084fab9981b80`, while fixing
> `20261205T150142Z-events-ssm-4-causes-an-eventbridge-automation-target.md` (its cause 3, whose unit now gets as far as this
> assertion). If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you
> might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
A rule target's invocation that the TARGET's own service refuses — an `ssm:StartAutomationExecution` whose parameters the
runbook rejects, in the recorded case — is dispatched and dead-lettered, which is correct, and the letter now carries ONE
account of that one answer, through the workspace's single rendering of a relayed refusal
(`::service_common::relayed_refusal::caught_exception_message`):

```
ERROR_CODE:    UNKNOWN
ERROR_MESSAGE: Missing required parameter: Ticket in user inputs. (Service: AWSSimpleSystemsManagement; Status Code: 400; Error Code: InvalidAutomationExecutionParametersException; Request ID: <id>; Proxy: null)
```

The check that reaches this (`events__ssm.automation-target-missing-required-parameter-accepted-never-runs`) compares the
whole set of `(ERROR_CODE, ERROR_MESSAGE)` the dead-letter queue received against what AWS recorded for the same firing,
and still reports a mismatch — so one or both halves of that pair are not yet AWS's. What this issue needs first is the
recorded pair itself: which `ERROR_CODE` EventBridge puts on a letter for a refusal the TARGET's service answered (this
emulator classifies every answer it does not place as `UNKNOWN`, beside `NO_RESOURCE` and `NO_PERMISSIONS`), and how the
`ERROR_MESSAGE` beside it is worded — whether AWS states the called service's sentence alone, or inside a block of the
call's own facts, and in which of the two renderings AWS's SDKs state such a block.

Recorded behaviour only: the `DeadLetterConfig` message attributes are not modelled, so nothing in the Smithy model decides
either half and no part of this can be settled by reading it.

Why it matters: the dead letter is the only account a client gets of a delivery that failed. A consumer keys its triage off
the `ERROR_CODE` and shows the `ERROR_MESSAGE` to an operator, so a code in a vocabulary AWS does not use sends that
operator down the wrong path, and a message in another shape breaks whatever parses it.

## Evidence
`AssertionError: the dead letter for the omitted parameter read [{'ERROR_MESSAGE': 'Missing required parameter: Ticket in
user inputs. (Service: AWSSimpleSystemsManagement; Status Code: 400; Error Code:
InvalidAutomationExecutionParametersException; Request ID: <id>; Proxy: null)', 'ERROR_CODE': 'UNKNOWN', …}]` — compared
against the recorded set, which the check holds and this checkout does not.

## Where it is decided in the code
`services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs`:

* `fn outcome` reads the answer the target's service gave and words the letter's two attributes from that one answer:
  the class through `fn delivery_condition` (the `ERROR_CODE`) and the sentence through `fn answered_refusal_of` (the
  `ERROR_MESSAGE`), which is the same rendering every other relayed refusal of this service goes through.
* `fn delivery_condition` is the whole vocabulary this service classifies an answer into, and
  `const TARGET_RESOURCE_ABSENT_CODES` / `const TARGET_ACCESS_DENIED_CODES` are the two sets it places; everything else is
  `crate::state::UNKNOWN_CONDITION`.

Both halves are built from the one answer in one place, so a change that corrects the pair corrects it for every target
service at once — and the suites that assert it (`tests/all/queue_policy_refusal_is_not_disclosed.rs`,
`tests/all/queue_target_withheld_send_answer.rs`, `tests/all/queue_target_failure_class_follows_its_answer.rs`,
`tests/all/queue_target_authorization_failure_class.rs`, `tests/all/withheld_delivery_class_is_bounded.rs`,
`core/router/tests/all/ssm_automation_events_and_eventbridge_targets.rs`) are where the corrected pair belongs.

## Steps to Reproduce
1. `ssm CreateDocument` of a `schemaVersion` 0.3 runbook with a required parameter and no default.
2. `events CreateEventBus` + `PutRule`, then `PutTargets` with the automation-definition ARN, a `RoleArn` allowed to start
   it, a `DeadLetterConfig` SQS queue, and an `InputTransformer` whose template OMITS the required parameter.
3. `events PutEvents` a matching event, then drain the queue and read `ERROR_CODE` and `ERROR_MESSAGE`: the pair above.

## Fix
Take the recorded `(ERROR_CODE, ERROR_MESSAGE)` pair for a refusal a target's service answered from the recording, then
word both halves from the answer in the two places above — the class in `fn delivery_condition`, the sentence through the
shared relayed-refusal rendering — and move the suites listed above onto that pair. Nothing should be worded at a call
site: the point of the single rendering is that one dead letter's code and message cannot name two different failures.
