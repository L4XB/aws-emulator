Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected|run#27|KeyError|average = done["evaluationResults"]["evaluatorSummaries"][0]["statistics"]["averageScore"]
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected|_wait_for#27|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 350e78fa1073fd968dfb24da4609ad1994da8d5f

# bedrock-agentcore__cloudwatch: a COMPLETED batch evaluation reports no evaluatorSummaries, and a session-filtered job never leaves PENDING (2 causes)

> _Note: this issue was identified against the code base at commit `350e78fa1073fd968dfb24da4609ad1994da8d5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Two root causes where batch evaluation meets CloudWatch metrics. Both are net-new: the reserved 'AWS/' metricsNamespace refusal these two checks also assert now behaves (ValidationException with the documented message), so what remains is the job-result surface behind it.

Cause 1 of 2: GetBatchEvaluation's evaluationResults omits evaluatorSummaries on a COMPLETED job.
AWS: Smithy — GetBatchEvaluation output `evaluationResults` targets `EvaluationJobResults`, documented as "Aggregated results from a batch evaluation, including session completion counts and evaluator score summaries"; its member `evaluatorSummaries` (`EvaluatorSummaryList`) is "A list of per-evaluator summary statistics", each `EvaluatorSummary` carrying `evaluatorId`, `statistics.averageScore` (Double), `totalEvaluated` and `totalFailed`. A COMPLETED job answers one summary per evaluator, and the averageScore is the same value the job publishes as its CloudWatch datapoint in the configured metricsNamespace. The read is HTTP 200; no error code is involved, the member is simply absent.
Emulator: GetBatchEvaluation answers 200 with status 'COMPLETED' and the submitted metricsNamespace echoed back correctly, but evaluationResults holds only the five session counters; reading evaluationResults['evaluatorSummaries'] raises KeyError.
Why: a client cannot read the aggregate score of a finished evaluation, and cannot reconcile it against the datapoint CloudWatch holds for the job — the documented contract that the published metric equals the job average becomes unverifiable and any dashboard or report built on evaluatorSummaries reads an absent field.
Fix: the GetBatchEvaluation handler's EvaluationJobResults serializer plus the batch-evaluation job state that must accumulate per-evaluator score statistics as sessions are scored.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected.

Cause 2 of 2: a batch evaluation whose dataSourceConfig.cloudWatchLogs carries filterConfig.sessionIds (together with evaluationMetadata.sessionMetadata holding an inline groundTruth expectedTrajectory) never leaves status 'PENDING' and discovers no session, so no metric is ever published.
AWS: recorded behavior only — a started job reads the named log groups, narrows to the sessions named by filterConfig.sessionIds, scores each with each evaluator, counts them into evaluationResults, settles in a terminal status ('COMPLETED' here), and publishes one datapoint per evaluator under outputConfig.cloudWatchConfig.metricsNamespace dimensioned by service.name and evaluationJobId (the job ARN), so GetMetricData reports SampleCount 1 and Sum equal to the trajectory-match score.
Emulator: GetBatchEvaluation keeps answering status 'PENDING' with evaluationResults {numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0} and never reaches a terminal status, so the configured namespace stays empty. Note the replay of this check exhausted its wall-clock budget before polling (the harness reported a negative remaining budget), so the evidence for the stall is the zero-session PENDING answer plus the sibling checks of the same shape; a fixer should re-replay this id to confirm.
Why: a client that filters a batch evaluation down to specific sessions hangs forever polling for completion, and its CloudWatch metrics, alarms and ground-truth comparisons never receive a datapoint.
Fix: the batch-evaluation job engine — session discovery from the CloudWatch Logs source when filterConfig.sessionIds is present, status progression to a terminal state, and the per-evaluator CloudWatch metric publication.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected.

Related open issue 20261216T200854Z-bedrock-agentcore-cloudwatch-a-reserved-aws-metrics-namespace.md covers the earlier state of this surface (the AWS/ namespace being accepted, and jobs never settling at all); its AWS/ cause now behaves, and neither of the two causes above carries that issue's replay keys, so they are filed here rather than assumed covered.

## Evidence
Cause 1 — replay of bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected:

  File "check_bedrock_agentcore__cloudwatch_batch_evaluation_aws_prefixed_metrics_namespace_rejected.py", line 82, in run
    average = done["evaluationResults"]["evaluatorSummaries"][0]["statistics"]["averageScore"]
  KeyError: 'evaluatorSummaries'

The check reached that line, so the AWS/-prefixed start was refused with ValidationException and the message "metricsNamespace must not use the reserved 'AWS/' prefix.", the refused request left no job behind, the control job ended 'COMPLETED', and its outputConfig.cloudWatchConfig.metricsNamespace echoed the custom namespace submitted. Only evaluatorSummaries is missing.
Expected (AWS): evaluationResults.evaluatorSummaries[0].statistics.averageScore is a Double equal to the single datapoint the job publishes for that evaluator in the custom namespace. Actual (emulator): evaluationResults has no 'evaluatorSummaries' key.

Cause 2 — replay of bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected:

  AssertionError: the control batch evaluation to reach a terminal status did not happen within -61s; last answer {... 'status': 'PENDING', 'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': [<service>], 'logGroupNames': [<source group>], 'filterConfig': {'sessionIds': [<session>]}}}, 'outputConfig': {'cloudWatchConfig': {'logGroupName': <results group>, 'logStreamName': 'run-<jobId>', 'metricsNamespace': <own namespace>, 'resultDestination': 'DEDICATED_LOG_GROUP'}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}

The AWS/ refusal assertions before it held (ValidationException, "metricsNamespace must not use the reserved 'AWS/' prefix.", no job left behind) and the returned batchEvaluationId matched the modelled '<name>-<10 alphanumerics>' form. Expected (AWS): the control job reaches 'COMPLETED' with totalNumberOfSessions 1, and GetMetricData over the custom namespace with dimensions service.name and evaluationJobId=<the job ARN> reports SampleCount [1.0] and Sum [1.0] for the evaluator, while ListMetrics over the refused 'AWS/...' namespace stays empty. The job ids, names, group names and the namespace suffix above are per-run values, not part of the requirement.

## Steps to Reproduce
Cause 1:
1. CreateLogGroup, CreateLogStream, PutLogEvents with one OpenTelemetry GenAI invoke_agent span carrying service.name, session.id, gen_ai.task.input and gen_ai.task.output.
2. StartBatchEvaluation with outputConfig.cloudWatchConfig.metricsNamespace='AWS/<name>' — correctly refused with ValidationException.
3. Repeat the same request with metricsNamespace='Evaluations/<name>'; poll GetBatchEvaluation until it reads 'COMPLETED'.
4. Read evaluationResults['evaluatorSummaries'][0]['statistics']['averageScore'] — the evaluatorSummaries member is absent.

Cause 2:
1. Create a source log group and a results log group; PutLogEvents with one invoke_agent span plus its execute_tool child spans for a single session.id of one service.name, and wait until a Logs Insights query returns all of them.
2. StartBatchEvaluation with evaluators=[{evaluatorId: 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs={serviceNames:[<service>], logGroupNames:[<source>], filterConfig:{sessionIds:[<session>]}}, evaluationMetadata.sessionMetadata=[{sessionId: <session>, groundTruth:{inline:{expectedTrajectory:{toolNames:[...]}}}}], outputConfig.cloudWatchConfig={logGroupName:<results>, metricsNamespace:'<own>/<suffix>'}.
3. Poll GetBatchEvaluation: it stays 'PENDING' with totalNumberOfSessions 0 and never reaches a terminal status.
4. GetMetricData for the evaluator metric under the configured namespace returns no values.
