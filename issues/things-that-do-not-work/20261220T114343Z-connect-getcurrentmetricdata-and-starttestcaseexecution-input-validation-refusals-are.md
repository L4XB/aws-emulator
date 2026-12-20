Issue-Source: trace-sweep-divergence
Issue-Trace: connect-current-metric-data-filter-combination-and-bound-refusals
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-current-metric-data-filter-combination-and-bound-refusals get-current-metric-data-filter-combination-refusals connect-test-case-execution-client-token-and-unknown-instance connect-test-case-execution-unknown-instance connect-test-case-execution-unknown-instance-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|GetCurrentMetricData|4xx->4xx|$.Message
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|$.message
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261216T214223Z-connect-operations-answer-the-wrong-http-status-a.md
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 8f42661e68e462e320615342d201ba17465ed3c3

# connect: GetCurrentMetricData and StartTestCaseExecution input-validation refusals are missing or pre-empted by instance lookup (2 causes)

> _Note: this issue was identified against the code base at commit `8f42661e68e462e320615342d201ba17465ed3c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCurrentMetricData

## Description
Two net-new wire root causes in the Amazon Connect emulator, both about the constraint-validation refusal the service owes on an input member. Cause 1 of 2 and Cause 2 of 2 below; each must be closed before submitting. Neither is covered by an existing open issue: 20261216T225244Z-connect-2-net-new-causes-associateinstancestorageconfig-mints-a.md concerns GetCurrentMetricData's real-time snapshot/paging semantics (behavioral) and not its SortCriteria bound, and 20261216T214223Z-connect-operations-answer-the-wrong-http-status-a.md owns ListTestCaseExecutions' precedence, not StartTestCaseExecution's.

Cause 1 of 2: GetCurrentMetricData refuses an over-long SortCriteria with an empty error body — the Message member is absent.
AWS: Smithy: GetCurrentMetricData (POST /metrics/current/{InstanceId}) input member SortCriteria targets com.amazonaws.connect#CurrentMetricSortCriteriaMaxOne, a list with @length min 0 / max 1; the operation models InvalidParameterException (client, httpError 400) whose only member is Message ("The message about the parameters"). A request carrying two sort fields therefore violates the modelled bound, and AWS answers HTTP 400 with a body whose Message carries the SDK validation-framework wording for a list-length violation: the fixed text "<n> validation error detected: Value '<rendered member value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". Its fixed parts are the "N validation error(s) detected:", "at", "failed to satisfy constraint: Member must have length less than or equal to" frame; its variable parts are the error count, the rendered value of the submitted list, the wire member name ('sortCriteria') and the modelled maximum (1) — all taken from the request and the model. Recorded example (values are one run's, not the requirement): "1 validation error detected: Value '[SortField(sortBy=AGENTS_ONLINE, sortOrder=ASCENDING), SortField(sortBy=CONTACTS_IN_QUEUE, sortOrder=DESCENDING)]' at 'sortCriteria' failed to satisfy constraint: Member must have length less than or equal to 1".
Emulator: the status is right (400) but the body has no Message at all — replay reports "$.Message: missing (expected ... got None)". So the refusal carries no explanation of which member was rejected or why.
Why: every AWS SDK surfaces the error message as the exception text, so a client gets a 400 with an empty reason. Callers that log, branch on, or display the constraint message — and validation layers that re-render the offending member name back to the user — see nothing, and an operator cannot tell a SortCriteria bound violation from any other InvalidParameterException.
Fix: GetCurrentMetricData's input validation and the InvalidParameterException serializer in the operation's handler — the bound is being detected (the status proves it) but the error structure is emitted without its Message member.
Traces: connect-current-metric-data-filter-combination-and-bound-refusals#task#9 (representative), also task#10 of the same fixture and get-current-metric-data-filter-combination-refusals#task#2.

Cause 2 of 2: StartTestCaseExecution resolves the instance before validating its input, so a request that is BOTH malformed and names an unknown instance is refused 404 ResourceNotFoundException instead of 400.
AWS: Smithy: StartTestCaseExecution is PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution and models both InvalidParameterException/InvalidRequestException (client, httpError 400) and ResourceNotFoundException (client, httpError 404); ClientToken targets com.amazonaws.connect#ClientToken (@length 0..500, @idempotencyToken). Recorded behavior only for the precedence and the effective bound: AWS validates the request shape BEFORE any resource lookup, so an empty ClientToken is refused with HTTP 400 and the validation-framework message, even when the InstanceId in the URI does not exist. The recorded refusal reports both the length and the pattern constraint the live service enforces on the member: fixed frame "<n> validation errors detected: Value at '<memberName>' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", with the count, wire member name ('clientToken'), minimum (1) and pattern ([\\S\\s]+) as its variable parts. Recorded example: "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\S\\s]+".
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "The specified resource was not found." — it looks the instance up first and never reaches input validation, so the 400 refusal is unreachable for any malformed request whose instance is unknown.
Why: a client that distinguishes "I sent a bad request" (400, do not retry, fix the call) from "that instance does not exist" (404) is told the wrong thing: it will chase a provisioning/permission problem for what is a client-side bug, and test suites or SDK retry policies keyed on the error class behave differently than against AWS. It also hides the member name, so the caller never learns ClientToken was the problem.
Fix: the StartTestCaseExecution handler's ordering — run the request/member validation (ClientToken length and pattern) before the instance resolution, as the other Connect operations do, and emit the 400 validation error.
Traces: connect-test-case-execution-client-token-and-unknown-instance#task#1 (cluster representative), also connect-test-case-execution-unknown-instance#task#2 and connect-test-case-execution-unknown-instance-refusals#task#4.

## Evidence
Cause 1 — fixture connect-current-metric-data-filter-combination-and-bound-refusals, step task#9, operation GetCurrentMetricData. Expected: HTTP 400 with $.Message = "1 validation error detected: Value '[SortField(sortBy=AGENTS_ONLINE, sortOrder=ASCENDING), SortField(sortBy=CONTACTS_IN_QUEUE, sortOrder=DESCENDING)]' at 'sortCriteria' failed to satisfy constraint: Member must have length less than or equal to 1". Actual: HTTP 400 with $.Message missing (None). Divergence key service=connect|GetCurrentMetricData|status=400->400|keys=$.Message; 3 affected steps.

Cause 2 — fixture connect-test-case-execution-client-token-and-unknown-instance, step task#1, operation StartTestCaseExecution. Expected: HTTP 400 with $.message = "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\S\\s]+". Actual: HTTP 404, header x-amzn-errortype: ResourceNotFoundException, $.message = "The specified resource was not found.". Divergence key service=connect|StartTestCaseExecution|status=400->404|keys=$.message,$headers.x-amzn-errortype,status; 3 affected steps (connect-test-case-execution-client-token-and-unknown-instance#task#1, connect-test-case-execution-unknown-instance#task#2, connect-test-case-execution-unknown-instance-refusals#task#4).

## Steps to Reproduce
Cause 1:
1. POST /metrics/current/{InstanceId} (GetCurrentMetricData) against an existing instance with Filters={Queues:[<queueId>], Channels:["VOICE"]}, Groupings=["QUEUE"], CurrentMetrics=[{Name:"AGENTS_ONLINE",Unit:"COUNT"}] and SortCriteria carrying TWO entries, e.g. [{SortByMetric:"AGENTS_ONLINE",SortOrder:"ASCENDING"},{SortByMetric:"CONTACTS_IN_QUEUE",SortOrder:"DESCENDING"}].
2. Observe the response: AWS answers 400 with a Message naming 'sortCriteria' and the max-length-1 constraint; the emulator answers 400 with no Message member in the body.

Cause 2:
1. PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution (StartTestCaseExecution) with an InstanceId that does not exist AND ClientToken set to the empty string.
2. Observe the response: AWS answers 400 with the two-error clientToken validation message (length >= 1 and pattern [\\S\\s]+); the emulator answers 404 ResourceNotFoundException "The specified resource was not found.".
3. Repeat with a valid instance and an empty ClientToken to confirm the validation itself: the 400 must be produced from the request shape alone, before any instance lookup.
