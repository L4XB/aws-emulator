Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole|run#20|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# cloudwatchomni PutExperimentRunResults refuses an undeclared evaluator with error code prefix CASE_EVALUATOR_UNKNOWN and the wrong message wording

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutExperimentRunResults

## Description
Cause 1 of 1: the ValidationException message PutExperimentRunResults returns when a reported case names an evaluator the run does not declare diverges from AWS's wording, in both its fixed reason-code prefix and its trailing clause. Failing check id: cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole.

AWS: PutExperimentRunResults is atomic — Smithy doc for PutExperimentRunResults: "The batch is atomic: an invalid item fails the whole request with a ValidationException that names the item and field (for example, results[3].caseId), and nothing is written." The requirement broken here is modeled: CaseEvaluatorResult$evaluatorId — "The ID of the evaluator that produced this result. Must be one of the run's evaluators"; ReportedRunInfo$evaluators — "The rule and every reported case can name only these evaluators." The model names no reason code for THIS class (it names RUN_DEFINITION_MISMATCH for a different one), so the wording is recorded behavior only: HTTP 400, error code ValidationException, message
  RESULT_EVALUATOR_UNKNOWN: results[<i>].evaluators[<j>].evaluatorId is '<evaluatorId>', which the run doesn't declare
Fixed text of that message: the reason-code prefix "RESULT_EVALUATOR_UNKNOWN: ", the literal member path skeleton "results[", "].evaluators[", "].evaluatorId is ", and the trailing clause ", which the run doesn't declare". Variable parts taken from the request: <i> the 0-based index of the offending item in `results`, <j> the 0-based index of the offending entry in that item's `evaluators`, and <evaluatorId> the evaluator id the request named (quoted with single quotes). The recorded run that grounds this check produced i=1, j=0, evaluatorId='tone' — those are that request's values filling the template, not part of it.

Emulator: the same condition is refused with error code ValidationException (correct) and HTTP 400 (correct), but the message is
  CASE_EVALUATOR_UNKNOWN: results[1].evaluators[0].evaluatorId names evaluator 'tone', which is not one of the run's evaluators
Two divergences in one string: the reason-code prefix is CASE_EVALUATOR_UNKNOWN instead of RESULT_EVALUATOR_UNKNOWN, and the clause after the member path is " names evaluator '<id>', which is not one of the run's evaluators" instead of " is '<id>', which the run doesn't declare". The member path itself (results[<i>].evaluators[<j>].evaluatorId) and the indices are already correct.

Why: the reason-code prefix is the machine-readable discriminator inside a ValidationException for this API — every refusal class of PutExperimentRunResults carries one (RUN_TERMINAL, RUN_ID_DELETED, RUN_DEFINITION_MISMATCH, RUN_INFO_REQUIRED ...). A client, producer SDK, or release gate that branches on the prefix to tell "my batch named an evaluator the run doesn't declare" from other validation refusals never matches RESULT_EVALUATOR_UNKNOWN against the emulator, so it falls through to a generic validation path: it cannot self-correct the batch or surface the right remediation, and any assertion on the refusal text fails against the emulator while passing against AWS.

Fix: the message builder for this refusal class in the service's run-report state — `case_evaluator_unknown_message` in the experiment-run-report state module, which PutExperimentRunResults reaches through `crate::state::results_rejection` from its handler. Emit the RESULT_EVALUATOR_UNKNOWN prefix and AWS's trailing clause, keeping the index/entry/evaluator-id substitutions read from the request. The check asserts further behavior after the refusal (the run must read back as never created, then the corrected batch under the same clientToken must create it with one case write per case and summary (casesTotal, casesReported, completed) == (2,2,2), and exactly two experiment.case records in the results log group); those assertions were never reached because the message assert failed first, so re-replay the check after the wording fix to confirm nothing behind it also diverges.

Traces: cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole — emulator source at services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/experiment_run_report.rs:213-218 (message built) and services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/put_experiment_run_results.rs:266-270 (refusal raised).

## Evidence
Check: [mismatch] cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole

Request (after creating an experiment with a run block declaring exactly one evaluator, 'answer_quality'):
  PutExperimentRunResults(experimentId=exp-..., runId=sim2real-run-..., clientToken=<uuid>,
    run={producer:{kind:CUSTOM,name:release-gate},
         evaluators:[{evaluatorId:'answer_quality', ratingScale:NUMERIC}],
         dataset:{source:OTHER, name:support-questions, caseCount:2}},
    results=[<case 'case-high' scored by 'answer_quality'>,
             <case 'case-low' whose evaluators[0].evaluatorId is 'tone'>])

Expected (AWS, recorded): ClientError with
  Code    = 'ValidationException'  (HTTP 400)
  Message = "RESULT_EVALUATOR_UNKNOWN: results[1].evaluators[0].evaluatorId is 'tone', which the run doesn't declare"

Actual (emulator): ClientError with
  Code    = 'ValidationException'  (HTTP 400)
  Message = "CASE_EVALUATOR_UNKNOWN: results[1].evaluators[0].evaluatorId names evaluator 'tone', which is not one of the run's evaluators"

Assertion raised by the check:
  AssertionError: a batch naming an undeclared evaluator was refused with ('ValidationException', "CASE_EVALUATOR_UNKNOWN: results[1].evaluators[0].evaluatorId names evaluator 'tone', which is not one of the run's evaluators")

Only the message diverges; status and error code match. In the message, the differing pieces are fixed text (the reason-code prefix and the clause after the member path); 'tone', the index 1 and the entry 0 are values the request supplied and are identical on both sides.

## Steps to Reproduce
1. Build and boot the emulator, then point a botocore client at it (service 'cloudwatchomni', plus 'logs' and 'iam').
2. Create a log group /aws/cloudwatch/experiments/<name> and an execution role that can write to it.
3. CreateExperiment(name=<name>, experimentType='DATASET', target={...,definition:{custom:{}}}, experimentConfig={dataset:{executionRoleArn:<role arn>, resultsLogGroup:<group>}}) and keep the returned experimentId.
4. Call PutExperimentRunResults with a new runId, a clientToken, run={producer:{kind:'CUSTOM',name:'release-gate'}, evaluators:[{evaluatorId:'answer_quality', ratingScale:'NUMERIC'}], dataset:{source:'OTHER', name:'support-questions', caseCount:2}} and results=[a COMPLETED case scored by 'answer_quality', a second COMPLETED case whose evaluators[0].evaluatorId is 'tone'].
5. Inspect the raised ClientError: the emulator returns Message prefixed 'CASE_EVALUATOR_UNKNOWN: ' with the clause "names evaluator '<id>', which is not one of the run's evaluators"; AWS returns 'RESULT_EVALUATOR_UNKNOWN: ' with "is '<id>', which the run doesn't declare".
6. Replay check cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole to confirm, and to exercise the post-refusal assertions the message mismatch currently hides.
