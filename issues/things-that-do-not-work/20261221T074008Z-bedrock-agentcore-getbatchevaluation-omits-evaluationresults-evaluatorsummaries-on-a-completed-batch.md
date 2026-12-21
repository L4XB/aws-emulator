Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions|run#27|KeyError|summaries = results["evaluatorSummaries"]
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 350e78fa1073fd968dfb24da4609ad1994da8d5f

# GetBatchEvaluation omits evaluationResults.evaluatorSummaries on a COMPLETED batch evaluation

> _Note: this issue was identified against the code base at commit `350e78fa1073fd968dfb24da4609ad1994da8d5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
One net-new root cause in the batch-evaluation result surface. The job engine now discovers sessions and settles the job COMPLETED with correct per-state counts, but the aggregated per-evaluator summary block is never emitted.

Cause 1 of 1: GetBatchEvaluation's evaluationResults carries only the session counters and no evaluatorSummaries member.
AWS: Smithy — GetBatchEvaluation output member `evaluationResults` targets `EvaluationJobResults`, documented as "Aggregated results from a batch evaluation, including session completion counts and evaluator score summaries". `EvaluationJobResults.evaluatorSummaries` targets `EvaluatorSummaryList` and is documented "A list of per-evaluator summary statistics"; each `EvaluatorSummary` carries `evaluatorId`, `statistics` (`EvaluatorStatistics.averageScore`, a Double), `totalEvaluated` and `totalFailed`. A COMPLETED job that ran one evaluator over N discovered sessions therefore answers one EvaluatorSummary per evaluator (per rating dimension where the evaluator is multi-dimensional), whose averageScore is the mean of the per-session scores the job wrote to its result stream and whose totalEvaluated/totalFailed account for the sessions it scored. The status is 200 on this read — no error code is involved, the member is simply absent.
Emulator: GetBatchEvaluation answers HTTP 200 with status 'COMPLETED', totalNumberOfSessions and numberOfSessionsCompleted correct, but `evaluationResults` holds ONLY {numberOfSessionsCompleted, numberOfSessionsInProgress, numberOfSessionsFailed, totalNumberOfSessions, numberOfSessionsIgnored} — reading `evaluationResults['evaluatorSummaries']` raises KeyError.
Why: a client cannot read any aggregate score for a finished evaluation. Every consumer that reports a job's averageScore, or cross-checks it against the per-session result events in the output log stream, or counts how many sessions an evaluator actually scored versus failed, finds nothing to read and breaks with a missing-key/absent-field error rather than reading the job's headline numbers.
Fix: the GetBatchEvaluation handler's EvaluationJobResults serializer and the batch-evaluation job state that must accumulate per-evaluator statistics (score sum/count per evaluatorId, and failure count) as sessions are scored.
Traces: bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions.

Related open issue 20261216T200854Z-bedrock-agentcore-7-net-new-batch-evaluation-causes.md describes the earlier state of this surface (jobs discovering no sessions and never reaching a terminal status); that part now behaves and this missing-summary cause is what remains, so it is filed separately rather than assumed covered.

## Evidence
Replay of bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions:

  File "check_bedrock_agentcore_batch_evaluation_results_count_only_named_service_sessions.py", line 184, in run
    summaries = results["evaluatorSummaries"]
  KeyError: 'evaluatorSummaries'

The check reached that line, so the preceding assertions held: the job ended 'COMPLETED', evaluationResults.totalNumberOfSessions equalled the number of sessions the named service wrote, numberOfSessionsCompleted equalled the same number, and the per-state counts summed to the total. Only the evaluatorSummaries member is missing.

Expected (AWS): evaluationResults.evaluatorSummaries == [ {evaluatorId: <the evaluator submitted, e.g. 'Builtin.Helpfulness'>, statistics: {averageScore: <Double in the judge's range>}, totalEvaluated: <sessions scored>, totalFailed: 0} ]. The evaluator id, the session counts and the score value are values from the request and from the job's own scoring; the member names and the one-summary-per-evaluator shape are the requirement.
Actual (emulator): evaluationResults == {'numberOfSessionsCompleted': N, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': N, 'numberOfSessionsIgnored': 0} — no 'evaluatorSummaries' key at all.

## Steps to Reproduce
1. CreateLogGroup and CreateLogStream, then PutLogEvents with OpenTelemetry GenAI invoke_agent spans for two sessions of one service.name (plus one session of another service), and wait until a Logs Insights query over the group returns every event.
2. StartBatchEvaluation with evaluators=[{evaluatorId: 'Builtin.Helpfulness'}], dataSourceConfig.cloudWatchLogs={serviceNames:[<named service>], logGroupNames:[<group>]}, outputConfig.cloudWatchConfig={resultDestination: 'SOURCE_LOG_GROUP'}.
3. Poll GetBatchEvaluation until status is terminal; it reaches 'COMPLETED' with totalNumberOfSessions 2.
4. Read evaluationResults['evaluatorSummaries'] — the member is absent. AWS returns one summary for the evaluator whose statistics.averageScore equals the mean of the per-session gen_ai.evaluation.result scores written to the job's result stream, with totalEvaluated 2 and totalFailed 0.
