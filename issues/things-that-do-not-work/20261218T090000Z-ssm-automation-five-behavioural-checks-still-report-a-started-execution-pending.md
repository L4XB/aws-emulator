Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-api-step-typed-outputs-feed-the-next-step-and-the-run-outputs ssm.automation-parameter-outside-its-character-bounds-rejected ssm.automation-runs-the-requested-runbook-version-and-follows-the-default ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound ssm.automation-string-list-outside-its-item-bounds-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-api-step-typed-outputs-feed-the-next-step-and-the-run-outputs|run#22|AssertionError|raise AssertionError(
Issue-Key: ssm.automation-parameter-outside-its-character-bounds-rejected|_finish#7|AssertionError|raise AssertionError(
Issue-Key: ssm.automation-runs-the-requested-runbook-version-and-follows-the-default|_ran#9|AssertionError|raise AssertionError(
Issue-Key: ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound|_finish#11|AssertionError|raise AssertionError(
Issue-Key: ssm.automation-string-list-outside-its-item-bounds-rejected|_terminal#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ssm Automation: five behavioural checks still report a started execution 'Pending' at their deadline, and the symptom has no reproduction through the front door

> _Split out of `issues/things-that-now-work/20261216T215252Z-ssm-10-net-new-divergences-sendcommand-refusal-wording.md` (its cause 2 of 10), whose other nine causes are fixed. This report carries the five replay keys that do NOT pass, re-filed here so they are not recorded as working. A later fixer starts from here rather than from scratch._

## Operation
StartAutomationExecution

## Description
One cause, as the five checks report it: each starts an Automation execution and polls it, and
each raises `AssertionError: execution still 'Pending' at the deadline` (the max-attempts check
words it `automation still 'Pending' after -0s`). The checks are
`ssm.automation-api-step-typed-outputs-feed-the-next-step-and-the-run-outputs`,
`ssm.automation-parameter-outside-its-character-bounds-rejected`,
`ssm.automation-runs-the-requested-runbook-version-and-follows-the-default`,
`ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound` and
`ssm.automation-string-list-outside-its-item-bounds-rejected`.

AWS: recorded behaviour only. `StartAutomationExecution` answers an execution that moves
Pending -> InProgress -> a terminal `AutomationExecutionStatus`; a runbook whose step is an
`aws:executeAwsApi` call, or a wait, ends within seconds, and `GetAutomationExecution` /
`DescribeAutomationExecutions` report each status as it is reached.

Emulator: the five checks above report the execution at `Pending` for the whole of their own
wait.

## What a fix attempt established (2026-12-18)

The attempt that fixed the other nine causes of the parent report also went after this one. It
did NOT reproduce the symptom and it did NOT fix these five keys; what it DID establish is
recorded here so the next fixer does not repeat it.

* The walk leaves `Pending` on the first call that reports an execution once the pickup span
  has passed (`state::automation::AutomationExecutionRecord::materialize_due`), and every
  reporting operation materialises what the clock owes before it reads. The only state in which
  an execution can report `Pending` after that span is a rate-control CHILD its parent has not
  released yet — which none of these five checks starts.
* Through the front door, an execution does reach a terminal status with nothing touching the
  store: `tests/all/automation_settles_on_the_services_own_clock.rs` (a wait inside and past its
  window, and a rate-controlled parent), `tests/all/automation_clock_performs_parked_steps.rs`
  (one and three executions whose step is an `aws:executeAwsApi` call, carried by the clock
  alone, each reporting the value its call really answered) and
  `tests/all/automation_step_max_attempts_retries.rs` all pass. So whatever the checks observe
  is not "no step is ever started" as the older report of this symptom described it.
* Three real defects of that engine path were found and fixed on the way, and none of them moved
  these keys: a report was held open performing the parked step's API call or script instead of
  letting the service's own clock perform it (so a poll could take longer than a client waits,
  and a listing of the Region paid for every execution it reported); a clock performing a step's
  action recorded no heartbeat, so the next start took its claim over and aborted it mid-run,
  leaving the step claimed with nothing recorded for it; and a step's `maxAttempts` was reported
  but never honoured, so the first failing try failed the step.
* What is left unexplained is the checks' own reading. Two shapes are worth testing next, and
  neither can be settled from inside the emulator: that the checks' wait is already spent before
  they poll (the max-attempts check prints a NEGATIVE remaining budget, which is what a wait
  given no time at all looks like), or that the status in the message is a value read once before
  the pickup span and reported again at the end, in which case the real divergence is whatever
  the check's own loop waits for — the typed outputs feeding the next step, the runbook version
  that ran, the parameter bounds, or the retries' bound.

## Steps to Reproduce
1. Replay the five checks in `Issue-Trace-Ids` and read what each one actually polls and with
   what deadline — that, rather than the status in the message, is what the next attempt needs.
2. For comparison, the same plane through the front door:
   `CreateDocument` an Automation runbook whose single step is
   `{"name":"read","action":"aws:executeAwsApi","inputs":{"Service":"ssm","Api":"GetParameter","Name":"/probe"},"outputs":[{"Name":"Held","Selector":"$.Parameter.Value","Type":"String"}]}`,
   `PutParameter` that parameter, `StartAutomationExecution`, then poll
   `GetAutomationExecution`: the execution leaves `Pending` about three seconds after the start
   (the span the service's clock owes a start) and ends `Success` with the value the step's own
   call answered.
