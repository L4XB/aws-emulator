Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__logs.batch-evaluation-reserved-output-group-rejected bedrock-agentcore__logs.batch-evaluation-result-group-in-reserved-namespace-rejected bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected bedrock-agentcore__logs.batch-evaluation-aws-prefixed-metrics-namespace-rejected bedrock-agentcore__logs.batch-evaluation-source-destination-with-group-name-rejected bedrock-agentcore__logs.source-log-group-destination-with-named-group-rejected bedrock-agentcore__logs.start-batch-evaluation-names-beside-prefixes-rejected bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans
Issue-Key: bedrock-agentcore__logs.batch-evaluation-reserved-output-group-rejected|_error#14|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-result-group-in-reserved-namespace-rejected|run#10|AssertionError|raise AssertionError(f"a reserved-namespace result group was accepted, job {wrong['status']!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected|_refusal#18|AssertionError|raise AssertionError(f"the request was accepted, starting batch evaluation {accepted!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-aws-prefixed-metrics-namespace-rejected|run#9|AssertionError|raise AssertionError(f"an AWS/ metrics namespace was accepted, job {slipped['status']!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-destination-with-group-name-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {reply!r}")
Issue-Key: bedrock-agentcore__logs.source-log-group-destination-with-named-group-rejected|run#17|AssertionError|raise AssertionError(f"a named group with SOURCE_LOG_GROUP was accepted, job {bad['status']!r}")
Issue-Key: bedrock-agentcore__logs.start-batch-evaluation-names-beside-prefixes-rejected|_refusal#10|AssertionError|raise AssertionError(f"the request was accepted as job status {made['status']!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group|_poll#17|AssertionError|raise AssertionError(f"{description}: not within {timeout_s:.0f}s; last {last!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group|run#23|AssertionError|assert counts == (1, 1, 0), f"(total, completed, failed) sessions were {counts!r}, not (1, 1, 0)"
Issue-Key: bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions|_wait_for#18|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans|_wait_for#19|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans|_wait#12|AssertionError|raise AssertionError(f"{what}: not within {timeout_s:.0f}s; last {seen!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__logs: 5 net-new causes — the reserved /aws/bedrock-agentcore/evaluations/ namespace, the SOURCE_LOG_GROUP+logGroupName conflict, AWS/ namespaces and names-beside-prefixes are all accepted, and no job ever writes a result

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Five independent root causes where batch evaluation meets CloudWatch Logs.

Cause 1 of 5: an output log group under the service-reserved namespace is accepted.
AWS: Smithy — CloudWatchOutputConfig.logGroupName documents "The name can't be under the service-reserved /aws/bedrock-agentcore/evaluations/ namespace, apart from the service-managed default group"; such a request draws ValidationException (400) and starts no job.
Emulator: HTTP 202, status 'PENDING', with the reserved logGroupName echoed in outputConfig.
Why: a caller writes results into a namespace AWS reserves for itself; the same configuration is refused in production.
Fix: StartBatchEvaluation's outputConfig.logGroupName validation.
Traces: bedrock-agentcore__logs.batch-evaluation-reserved-output-group-rejected, bedrock-agentcore__logs.batch-evaluation-result-group-in-reserved-namespace-rejected, bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected.

Cause 2 of 5: a metrics namespace beginning with AWS/ is accepted.
AWS: Smithy — CloudWatchOutputConfig.metricsNamespace documents "This value can't begin with AWS/"; the request draws ValidationException (400).
Emulator: accepted, job 'PENDING'.
Why: metrics are directed at a reserved namespace AWS would refuse to accept.
Fix: StartBatchEvaluation's outputConfig.metricsNamespace validation.
Traces: bedrock-agentcore__logs.batch-evaluation-aws-prefixed-metrics-namespace-rejected.

Cause 3 of 5: resultDestination SOURCE_LOG_GROUP together with an explicit logGroupName is accepted.
AWS: Smithy — CloudWatchOutputConfig.resultDestination documents for SOURCE_LOG_GROUP "If you use this value, don't specify logGroupName", and logGroupName "doesn't apply when resultDestination is SOURCE_LOG_GROUP"; the combination draws ValidationException (400).
Emulator: HTTP 202, status 'PENDING', with both members echoed.
Why: a contradictory destination is accepted, so the caller cannot tell where results will land.
Fix: StartBatchEvaluation's outputConfig member-exclusivity validation.
Traces: bedrock-agentcore__logs.batch-evaluation-source-destination-with-group-name-rejected, bedrock-agentcore__logs.source-log-group-destination-with-named-group-rejected.

Cause 4 of 5: logGroupNames beside logGroupNamePrefixes is accepted.
AWS: Smithy — CloudWatchLogsSource.logGroupNamePrefixes documents "Specify either logGroupNames or logGroupNamePrefixes, not both. One of the two is required."; both together draw ValidationException (400).
Emulator: accepted as job status 'PENDING'.
Why: an ambiguous trace source starts a job AWS would refuse.
Fix: StartBatchEvaluation's dataSourceConfig validation.
Traces: bedrock-agentcore__logs.start-batch-evaluation-names-beside-prefixes-rejected.

Cause 5 of 5: a started job never writes a result log event and never reaches a terminal status.
AWS: recorded behavior only — a job reads the configured source log groups, writes one result event per scored session into the configured destination (a created output group, the source group itself, or a prefix-matched result group), counts them in evaluationResults, and settles in a terminal status.
Emulator: GetBatchEvaluation stays 'PENDING' or 'IN_PROGRESS' with evaluationResults all zero (totalNumberOfSessions 0) and never settles; no result event appears in any destination group.
Why: batch evaluation produces no output at all — a client reading results from CloudWatch Logs finds nothing, and one polling for completion hangs.
Fix: the batch-evaluation job engine (session discovery, result-event writing, status progression).
Traces: bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group, bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group, bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions, bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans, bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans.

## Evidence
Cause 1 — "expected a refusal, but the call was accepted: {'HTTPStatusCode': 202, ..., 'outputConfig': {'cloudWatchConfig': {'logGroupName': '/aws/bedrock-agentcore/evaluations/<name>', ...}}, 'status': 'PENDING'}"; "a reserved-namespace result group was accepted, job 'PENDING'".
Cause 2 — "an AWS/ metrics namespace was accepted, job 'PENDING'".
Cause 3 — "a named group with SOURCE_LOG_GROUP was accepted, job 'PENDING'"; "the call was expected to be refused but returned {... 'resultDestination': 'SOURCE_LOG_GROUP', 'logGroupName': '/sim2real/.../named-results'}".
Cause 4 — "the request was accepted as job status 'PENDING'".
Cause 5 — "(total, completed, failed) sessions were (0, 0, 0), not (1, 1, 0)"; "batch evaluation reached a terminal status: not within 5s; last {... 'status': 'IN_PROGRESS', 'evaluationResults': {... 'totalNumberOfSessions': 0}}".

## Steps to Reproduce
1. StartBatchEvaluation with outputConfig.cloudWatchConfig.logGroupName under /aws/bedrock-agentcore/evaluations/ (cause 1).
2. ... with metricsNamespace='AWS/<name>' (cause 2).
3. ... with resultDestination=SOURCE_LOG_GROUP and an explicit logGroupName (cause 3).
4. ... with both logGroupNames and logGroupNamePrefixes (cause 4).
5. Write session spans to a source log group, start a job over it, poll GetBatchEvaluation and read the destination log group for result events (cause 5).
