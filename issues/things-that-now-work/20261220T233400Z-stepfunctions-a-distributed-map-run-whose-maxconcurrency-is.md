Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.update-map-run-negative-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.update-map-run-negative-max-concurrency-rejected|_until#33|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last={value!r}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 8cadfbf86a4f4d2f17613b7fba07a6eced1c2245

# stepfunctions: a DISTRIBUTED Map Run whose maxConcurrency is lifted to 0 by UpdateMapRun never dispatches its queued items, so the parent execution stays RUNNING forever

> _Note: this issue was identified against the code base at commit `8cadfbf86a4f4d2f17613b7fba07a6eced1c2245`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMapRun

## Description
One net-new root cause behind 1 failing check in the Step Functions Distributed Map (Map Run) engine. The replay report marks this check neither ALREADY FILED nor OWNED, so no open issue carries its replay key.

Context on prior work: the RESOLVED issue 20261215T142002Z-stepfunctions-2-net-new-causes-a-distributed-map--r2.md (itself a refiling of the resolved 20261213T173349Z-stepfunctions-2-net-new-causes-a-distributed-map.md) listed this same check id and claimed to make a lifted maxConcurrency reschedule the Map Run's queued items. A resolved issue never covers a failure, and the scenario still does not settle, so the cause is filed again here. The failure is NOT a refusal — every call still answers 200, including UpdateMapRun itself — so this is not described as a newly refused call; the fix left the Map Run scheduler non-dispatching rather than refusing anything. The open issues 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md and 20261220T002937Z-stepfunctions-a-distributed-map-with-an-arn-aws.md describe a related non-terminal symptom for S3 ItemReader Map Runs, but neither carries this check's replay key and neither covers an ItemsPath-driven Map Run; cite them when fixing so the scheduler work closes together.

=== Cause 1 of 1: after UpdateMapRun raises maxConcurrency to 0 (no limit) on a RUNNING Map Run, the items queued behind the previous limit are never dispatched and the parent execution never becomes terminal. Failing check: stepfunctions.update-map-run-negative-max-concurrency-rejected ===

AWS: UpdateMapRun accepts maxConcurrency with @range {min: 0} (Smithy com.amazonaws.sfn#AWSStepFunctions: UpdateMapRunInput.mapMaxConcurrency member `maxConcurrency` targets MaxConcurrency, range {min: 0}; errors InvalidArn 400, ResourceNotFound 404, ValidationException 400), where 0 means 'no limit'. Raising the limit on a Map Run that is still RUNNING takes effect on that run: the items held behind the old limit are released, every child workflow runs and completes, the parent DescribeExecution leaves RUNNING and reports status='SUCCEEDED', and DescribeMapRun reports status='SUCCEEDED' together with its @required members maxConcurrency (the new value) and itemCounts, where itemCounts.succeeded == itemCounts.total == the number of input items and itemCounts.failed == 0 (Smithy: DescribeMapRun output members mapRunArn, executionArn, status:MapRunStatus, startDate, maxConcurrency, toleratedFailurePercentage, toleratedFailureCount, itemCounts:MapRunItemCounts, executionCounts are all @required). The negative-value refusal that precedes it — ValidationException with message "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" (fixed text; the rejected value '-1' and the member name 'maxConcurrency' are values taken from the request) — is matched correctly by the emulator and is NOT the divergence; it is quoted only to locate where the check diverges. The dispatch-on-lift behavior itself is recorded behavior only (the model states the range, not the scheduling semantics).

Emulator: the whole prefix of the scenario passes — DescribeMapRun reports the declared maxConcurrency of 1, UpdateMapRun(maxConcurrency=-1) is refused with exactly the ValidationException above, the refused update leaves the limit at 1, UpdateMapRun(maxConcurrency=0) is accepted, and DescribeMapRun reads back maxConcurrency=0. From there the run makes no further progress: DescribeExecution on the parent keeps answering status='RUNNING' and the check fails at its post-update wait with "AssertionError: execution end not reached within 16s; last='RUNNING'". The terminal ExecutionStatus 'SUCCEEDED', the terminal MapRunStatus and the final itemCounts are therefore never observable. The emulator had also consumed most of the check's wall-clock budget before this point, leaving only 16 s for a wait that on AWS needs about one child-workflow hold (the state machine's child is a Wait of 20 s) — so the fixed engine must also release the queued items promptly, not merely eventually.

Why: a client that uses UpdateMapRun to unblock an under-provisioned Map Run gets an acknowledged, read-back-able update that changes nothing. DescribeMapRun advertises the new limit while the queued items stay unscheduled, so the Map Run and its parent execution hang: any code polling DescribeExecution for a terminal status, or reading itemCounts to confirm that every item ran, blocks until its own deadline. AWS's documented remediation for a throttled Distributed Map becomes a silent no-op, and an operator cannot distinguish a stuck run from a slow one.

Fix: the sfn crate's UpdateMapRun handler plus the Map-Run scheduler in its execution state — storing a new maxConcurrency must re-evaluate the run's dispatch queue and start the children held back by the old limit, after which the Map Run and its parent execution must advance to a terminal status with itemCounts updated (succeeded == total, failed == 0 when every child succeeds), instead of persisting the new limit without rescheduling.

Traces: stepfunctions.update-map-run-negative-max-concurrency-rejected.

## Evidence
Expected (AWS), after UpdateMapRun(mapRunArn, maxConcurrency=0) on a RUNNING DISTRIBUTED Map Run whose declared limit was 1 over N input items:
- DescribeMapRun: maxConcurrency == 0 (observed correctly), then status == 'SUCCEEDED' with itemCounts (succeeded, failed, total) == (N, 0, N).
- DescribeExecution (parent): leaves RUNNING and reports status == 'SUCCEEDED'.

Actual (emulator):
- UpdateMapRun(maxConcurrency=-1) is refused exactly as AWS does — ValidationException, "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" — and the limit stays 1. This part MATCHES.
- UpdateMapRun(maxConcurrency=0) returns 200 and DescribeMapRun reads back maxConcurrency == 0.
- DescribeExecution (parent) then keeps answering status == 'RUNNING'; the check raises "AssertionError: execution end not reached within 16s; last='RUNNING'" from its post-update wait (check_stepfunctions_update_map_run_negative_max_concurrency_rejected.py, _until). No terminal ExecutionStatus, no terminal MapRunStatus and no final itemCounts are ever produced.

Note on values: the state-machine and execution names, the role name, the Map Run id, region/account, request ids and timestamps in the recording are per-run values and are not part of the requirement. The requirements are the ValidationException code and message template for a negative maxConcurrency, the acceptance of maxConcurrency=0, and the subsequent terminal ExecutionStatus='SUCCEEDED' / MapRunStatus='SUCCEEDED' with itemCounts succeeded == total and failed == 0.

## Steps to Reproduce
1. CreateRole trusted by states.amazonaws.com, allowing states:StartExecution and states:DescribeStateMachine on the flow and states:DescribeExecution/states:StopExecution on its executions.
2. CreateStateMachine (type=STANDARD) with one state: {"Type":"Map","Label":"Spread","ItemsPath":"$.regions","MaxConcurrency":1,"ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"},"StartAt":"Linger","States":{"Linger":{"Type":"Wait","Seconds":20,"End":true}}},"End":true}.
3. StartExecution with input {"regions":["north","south","east"]}; poll ListMapRuns(executionArn) until the single mapRunArn appears; DescribeMapRun shows maxConcurrency == 1.
4. UpdateMapRun(mapRunArn, maxConcurrency=-1) with client-side parameter validation disabled — expect ValidationException "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0"; DescribeMapRun still shows 1. (Matches today.)
5. UpdateMapRun(mapRunArn, maxConcurrency=0); DescribeMapRun now shows maxConcurrency == 0.
6. Poll DescribeExecution on the parent — expect it to leave RUNNING and report 'SUCCEEDED' once the remaining items run under the lifted limit, then DescribeMapRun status == 'SUCCEEDED' with itemCounts (succeeded, failed, total) == (3, 0, 3). Observed: DescribeExecution keeps answering 'RUNNING'; the items queued behind the old limit are never dispatched.
