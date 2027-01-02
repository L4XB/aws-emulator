Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics|_poll#17|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label|_wait_for#23|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions|_poll#19|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: f2daa9206387f5d1426ee3fe21060bbb4a3d6432

# bedrock-agentcore: a CloudWatch-Logs-sourced batch evaluation never leaves PENDING, so no session is ever scored and no evaluation metric is ever published

> _Note: this issue was identified against the code base at commit `f2daa9206387f5d1426ee3fe21060bbb4a3d6432`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Cause 1 of 1: a batch-evaluation job accepted by StartBatchEvaluation never progresses out of PENDING. Failing checks: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics, bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label, bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions.

AWS: Smithy (com.amazonaws.bedrockagentcore) — StartBatchEvaluation POST /evaluations/batch-evaluate answers 202 with a required `status` of BatchEvaluationStatus; GetBatchEvaluation GET /evaluations/batch-evaluate/{batchEvaluationId} answers 200 with the same required `status` plus `evaluationResults` (EvaluationJobResults: numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / totalNumberOfSessions / numberOfSessionsIgnored / evaluatorSummaries) and `updatedAt`. BatchEvaluationStatus values are PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING. A started job therefore advances PENDING -> IN_PROGRESS -> a terminal status (COMPLETED / COMPLETED_WITH_ERRORS / FAILED / STOPPED), its session counters move as the dataSourceConfig.cloudWatchLogs sessions (honouring filterConfig.sessionIds / serviceNames / logGroupNames) are read and scored by the named evaluators, and the per-evaluator scores are published into the metrics namespace given by outputConfig.cloudWatchConfig.metricsNamespace. The scoring itself is recorded behavior only; the status progression and the counters are modeled output members.

Emulator: GetBatchEvaluation answers 200 forever with `status: 'PENDING'` and `evaluationResults` all zero (numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0) — for a job whose dataSourceConfig.cloudWatchLogs names an existing log group and either a sessionIds filter that matches logged sessions, a sessionIds filter that matches none, or the ground-truth-labelled source. The job is accepted (a batchEvaluationId/Arn is minted) but nothing ever runs it: no session is read from CloudWatch Logs, no evaluator runs, and nothing is published to the configured metricsNamespace, so every poll loop exhausts its budget against a job still PENDING.

Why: a client that starts a batch evaluation and polls GetBatchEvaluation for a terminal status hangs forever — it never observes IN_PROGRESS, never sees totalNumberOfSessions become non-zero, never gets a score, and never gets the AWS-published evaluation metrics it would alarm on. The negative case is equally unverifiable: a filter matching no session must still settle terminal with totalNumberOfSessions 0, which is indistinguishable here from a job that was never started.

Why this is net-new: open issues 20261226T102151Z-bedrock-agentcore-cloudwatch-a-cloudwatch-logs-sourced-batch-35af4a.md, 20261224T221200Z-bedrock-agentcore-cloudwatch-a-timerange-filtered-cloudwatch-logs--r2.md, 20261224T141630Z-bedrock-agentcore-logs-a-builtin-trajectoryexactordermatch-batch-evaluation.md and 20261223T060241Z-bedrock-agentcore-4-net-new-causes-startbatchevaluation-accepts.md describe the same shape of defect for other replay keys, but none of them carries the three check ids listed above, so those checks stay unowned until this issue is closed against them.

Fix: the batch-evaluation job driver behind StartBatchEvaluation/GetBatchEvaluation in the bedrock-agentcore service — the state that holds a job must advance it off PENDING, enumerate the dataSourceConfig.cloudWatchLogs sessions under filterConfig, run the requested evaluators (here Builtin.TrajectoryExactOrderMatch), maintain evaluationResults and updatedAt, publish per-label scores into outputConfig.cloudWatchConfig.metricsNamespace, and settle a terminal status.

Traces: the three failing check ids above; each asserts only that GetBatchEvaluation reaches a terminal status within its budget and that the metrics namespace does or does not receive datapoints.

## Evidence
Expected (AWS): GetBatchEvaluation eventually answers 200 with status in {COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPED} and evaluationResults reflecting the sessions selected by filterConfig; the configured metricsNamespace receives one datapoint per evaluator label (and none when the filter matches no session).

Actual (emulator): GetBatchEvaluation answers 200 with status 'PENDING' on every poll until the check's budget is exhausted, e.g. AssertionError: "the batch evaluation to reach a terminal status did not happen"; last answer {'batchEvaluationId': ...,'status': 'PENDING','evaluationResults': {'numberOfSessionsCompleted': 0,'numberOfSessionsInProgress': 0,'numberOfSessionsFailed': 0,'totalNumberOfSessions': 0,'numberOfSessionsIgnored': 0}, ...}. Identical PENDING-forever answers for the matching-sessions filter, the no-match filter and the ground-truth run (the ids, names and timestamps in those payloads are per-run values, not requirements).

## Steps to Reproduce
1. Create a CloudWatch Logs log group holding agent session spans, and an output log group.
2. Call StartBatchEvaluation with evaluators=[{evaluatorId: 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs naming the span log group and serviceName (optionally filterConfig.sessionIds listing one or more logged sessions), and outputConfig.cloudWatchConfig with a resultDestination of DEDICATED_LOG_GROUP and a caller-owned metricsNamespace.
3. Poll GetBatchEvaluation(batchEvaluationId=<returned id>) — status stays PENDING and evaluationResults stays all-zero indefinitely.
4. Query the configured metricsNamespace via CloudWatch ListMetrics/GetMetricStatistics — no evaluation metric is ever published.
