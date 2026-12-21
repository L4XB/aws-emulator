Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group
Issue-Key: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected|_wait_for#27|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions|_wait_for#18|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans|_wait_for#19|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans|run#27|KeyError|mean = counts["evaluatorSummaries"][0]["statistics"]["averageScore"]
Issue-Key: bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group|run#35|KeyError|average = results["evaluatorSummaries"][0]["statistics"]["averageScore"]
Issue-Key: bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group|run#34|KeyError|score = attrs["gen_ai.evaluation.score.value"]
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: eaf2f411f439282e6200e1342fda603688a5529d

# bedrock-agentcore__logs: 3 net-new batch-evaluation causes — a Builtin.TrajectoryExactOrderMatch job never leaves PENDING, evaluationResults omits evaluatorSummaries, and the result event carries no score attributes

> _Note: this issue was identified against the code base at commit `eaf2f411f439282e6200e1342fda603688a5529d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Three independent root causes in the CloudWatch-Logs-sourced batch-evaluation surface. All three are reached only AFTER the input validation and the job identity are already correct: in every one of these checks StartBatchEvaluation returned 202 with a well-formed batchEvaluationId (`<name>-<10 alnum>`), the reserved-namespace refusal fired, and the outputConfig read back the requested destination. The divergences are in the job engine and in what it reports.

Related but NOT the same work item: open issue 20261216T200854Z-bedrock-agentcore-7-net-new-batch-evaluation-causes.md, cause 6, describes a job that discovers no sessions and never settles for the plain `bedrock-agentcore` checks. That cause does not carry these replay keys, and it is now only partially true — jobs using `Builtin.Helpfulness` DO settle COMPLETED with the right session counts in this run, so the remaining stall is evaluator-specific (cause 1 below) and the scoring projection defects (causes 2 and 3) are newly observable behind it.

Cause 1 of 3: a batch evaluation whose evaluators list names `Builtin.TrajectoryExactOrderMatch` never leaves PENDING and discovers no sessions.
AWS: Smithy — BatchEvaluationStatus is an enum over PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING; Evaluator.evaluatorId is @pattern `^(Builtin\.[a-zA-Z0-9._-]+|ThirdParty\....|...)$` and so admits every `Builtin.<name>` equally; EvaluationJobResults.totalNumberOfSessions is documented "The total number of sessions included in the batch evaluation." Recorded behavior: a job started over a log group that already holds the session's OpenTelemetry GenAI spans counts the matching sessions into evaluationResults.totalNumberOfSessions, advances through IN_PROGRESS and settles in a terminal status, for ANY built-in evaluator.
Emulator: GetBatchEvaluation keeps answering 200 with status 'PENDING' and evaluationResults all zero (numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0), with createdAt == updatedAt, for every job whose only evaluator is 'Builtin.TrajectoryExactOrderMatch' — including jobs selecting by logGroupNames with a sessionIds filterConfig and jobs selecting resultDestination SOURCE_LOG_GROUP. In the SAME replay run, jobs whose only evaluator is 'Builtin.Helpfulness' do reach COMPLETED with (totalNumberOfSessions, numberOfSessionsCompleted) == (1, 1) and do write their run-named result stream, so the engine is not globally stalled — it is this evaluator that is never dispatched.
Why: a client polling GetBatchEvaluation for a trajectory evaluation never terminates; DeleteBatchEvaluation is gated on a terminal status, so the job is also undeletable, and every trajectory/tool-order evaluation result is unobservable.
Fix: the batch-evaluation job engine's evaluator dispatch and status progression (the path that advances PENDING -> IN_PROGRESS -> terminal must cover every Builtin evaluator id the model admits, not only the ones currently wired).
Traces: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected, bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions, bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans.

Cause 2 of 3: GetBatchEvaluation's evaluationResults omits the modeled evaluatorSummaries member entirely.
AWS: Smithy — EvaluationJobResults.evaluatorSummaries targets EvaluatorSummaryList, documented "A list of per-evaluator summary statistics"; each EvaluatorSummary carries evaluatorId, optional evaluationDimensionName, statistics (EvaluatorStatistics.averageScore, a Double) and totalEvaluated / totalFailed. A COMPLETED job that scored sessions reports one EvaluatorSummary per evaluator, whose statistics.averageScore is the mean of the scores that job emitted and whose totalEvaluated is the number of sessions that evaluator scored.
Emulator: on a job that reads back status 'COMPLETED' with totalNumberOfSessions 1 and numberOfSessionsCompleted 1, evaluationResults contains only the five session counters — the 'evaluatorSummaries' key is absent from the response body, so a client indexing it raises KeyError: 'evaluatorSummaries'.
Why: the modeled aggregate is simply missing, so a caller cannot read any per-evaluator score statistic, cannot cross-check an emitted result event against the job's average, and any SDK/consumer that assumes a scored job reports its evaluator summaries breaks on a response AWS always populates.
Fix: GetBatchEvaluation's output serializer and the batch-evaluation job state that should accumulate per-evaluator statistics (averageScore, totalEvaluated, totalFailed) as sessions are scored.
Traces: bedrock-agentcore__logs.batch-evaluation-source-log-group-result-lands-beside-spans, bedrock-agentcore__logs.batch-evaluation-writes-session-result-to-created-output-group.

Cause 3 of 3: the gen_ai.evaluation.result event written to the result log stream carries no score attributes.
AWS: recorded behavior only — the result record the job writes into its result log stream is a `gen_ai.evaluation.result` event whose attributes carry, beside gen_ai.evaluation.name, session.id and aws.bedrock_agentcore.evaluation_job.arn, the score itself: `gen_ai.evaluation.score.value` (a number within [0, 1]), `gen_ai.evaluation.score.label` (a non-empty string) and `gen_ai.evaluation.explanation` (non-empty text).
Emulator: the record IS written to the named result group in the run-named stream and its identity members are right — name 'gen_ai.evaluation.result', attributes['gen_ai.evaluation.name'] equal to the requested evaluator, attributes['session.id'] equal to the written session, traceId and attributes['gen_ai.response.id'] equal to the span's trace id, resource.attributes['service.name'] equal to the service the spans were written under — but attributes holds no 'gen_ai.evaluation.score.value' at all, so reading it raises KeyError: 'gen_ai.evaluation.score.value'. The emulator emits the envelope of a scored result without ever scoring it.
Why: the result record is the data-plane product of the whole evaluation; a consumer querying the result log group gets events that identify a session but contain no verdict, no label and no explanation, so every downstream dashboard, threshold or alarm over evaluation scores reads nothing.
Fix: the batch-evaluation scoring step and the result-record writer that serializes the evaluation outcome into the result log stream.
Traces: bedrock-agentcore__logs.batch-evaluation-scores-prefix-matched-spans-into-own-result-group.

## Evidence
Cause 1 — GetBatchEvaluation read back immediately after a 202 start and on every subsequent poll: {'batchEvaluationId': '<Name>-<10 alnum>', 'batchEvaluationArn': 'arn:aws:bedrock-agentcore:<region>:<account>:batch-evaluate/<id>', 'status': 'PENDING', 'evaluators': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}], 'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': [...], 'logGroupNames': [...], 'filterConfig': {'sessionIds': [...]}}}, 'outputConfig': {'cloudWatchConfig': {... 'resultDestination': 'DEDICATED_LOG_GROUP' | 'SOURCE_LOG_GROUP'}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}, 'updatedAt': == createdAt}. The harness reports "the control batch evaluation to reach a terminal status did not happen", "batch evaluation over 2 session(s) to reach a terminal status did not happen" and "the batch evaluation to reach a terminal status did not happen". Contrast, same run, same service: the two Builtin.Helpfulness jobs reached status 'COMPLETED' with (totalNumberOfSessions, numberOfSessionsCompleted) == (1, 1) and passed every assertion up to the two causes below.

Cause 2 — on a COMPLETED job: `mean = counts["evaluatorSummaries"][0]["statistics"]["averageScore"]` -> KeyError: 'evaluatorSummaries'; and `average = results["evaluatorSummaries"][0]["statistics"]["averageScore"]` -> KeyError: 'evaluatorSummaries'. Expected one EvaluatorSummary per requested evaluator, e.g. evaluatorId == the requested 'Builtin.<name>', totalEvaluated == the number of sessions that evaluator scored, statistics.averageScore == the mean of the scores emitted into the result stream.

Cause 3 — the result record parsed out of the result log stream satisfied name == 'gen_ai.evaluation.result', attributes['gen_ai.evaluation.name'] == 'Builtin.Helpfulness', attributes['session.id'] == the written session, traceId == the span's traceId; then `score = attrs["gen_ai.evaluation.score.value"]` -> KeyError: 'gen_ai.evaluation.score.value'. attributes['gen_ai.evaluation.score.label'] and attributes['gen_ai.evaluation.explanation'] are asserted next and are equally absent.

## Steps to Reproduce
Cause 1:
1. CreateLogGroup a source group and CreateLogStream in it; PutLogEvents one OpenTelemetry GenAI session (an `invoke_agent` span plus one `execute_tool` child per tool, all carrying attributes['session.id'] and resource.attributes['service.name']).
2. StartBatchEvaluation with evaluators=[{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs naming that serviceName and logGroupName with filterConfig.sessionIds, and outputConfig.cloudWatchConfig naming a result log group.
3. Poll GetBatchEvaluation: status stays 'PENDING' and every evaluationResults counter stays 0 indefinitely. Repeat step 2 with evaluators=[{'evaluatorId': 'Builtin.Helpfulness'}] — that job settles COMPLETED.

Cause 2:
4. Run the Builtin.Helpfulness variant to status 'COMPLETED' and read GetBatchEvaluation(batchEvaluationId=<id>).evaluationResults — no 'evaluatorSummaries' member is present.

Cause 3:
5. For that same COMPLETED job, FilterLogEvents / GetLogEvents the result stream `run-<batchEvaluationId>` in the result log group and parse the single `gen_ai.evaluation.result` message — its `attributes` map has no 'gen_ai.evaluation.score.value', 'gen_ai.evaluation.score.label' or 'gen_ai.evaluation.explanation'.
