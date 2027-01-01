Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group
Issue-Key: emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream|run#43|AssertionError|assert (final["state"], final.get("failureReason")) == ("FAILED", "USER_ERROR"), (
Issue-Key: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group|_until#49|AssertionError|raise AssertionError(f"{what}: still {value!r} at the deadline")
Issue-Finder-Service: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# emr-containers__logs: 2 causes — a job run whose driver throws still ends COMPLETED/no failureReason, and the driver stdout stream is created but carries no driver log events

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Two net-new root causes in the EMR-on-EKS job-run → CloudWatch Logs path, found by replaying the behavioral suite. This issue is NOT closed until BOTH causes below are fixed and both named checks replay clean.

Context on neighbouring issues (neither covers these two causes): the RESOLVED issue 20261229T170000Z-emr-containers-logs-emr-containers-a-submitted-job-run-never-leaves.md claimed to fix exactly these two checks by making a submitted job run leave RUNNING and deliver driver logs. Its fix only landed in part: the run now does reach a terminal state and the driver log STREAM is now created, but the terminal state is unconditionally COMPLETED and the stream is empty, so both checks still fail — at new assertions, on behavior that was previously masked by the run never settling. No call here is refused (every request is answered 2xx), so this is not a refusal regression. The open issue 20261128T011817Z-emr-containers-3-net-new-root-causes-job.md describes the same unconditional-COMPLETED defect for the emr-containers-only checks; Cause 1 here is the same defect observed through a different check that issue does not carry, and a fixer may well close both together, but this check's key is not on that issue.

Cause 1 of 2: a job run whose Spark driver throws is reported COMPLETED with no failureReason.
Failing check: emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream.
AWS: Smithy (com.amazonaws.emrcontainers#AwsChicagoWebService): StartJobRun POST /virtualclusters/{virtualClusterId}/jobruns takes jobDriver (JobDriver) and returns the run id; DescribeJobRun GET /virtualclusters/{virtualClusterId}/jobruns/{id} returns a JobRun whose `state` targets the JobRunState enum [PENDING, SUBMITTED, RUNNING, FAILED, CANCELLED, CANCEL_PENDING, COMPLETED], whose `failureReason` targets the FailureReason enum [INTERNAL_ERROR, USER_ERROR, VALIDATION_ERROR, CLUSTER_UNAVAILABLE] (member doc: "The reasons why the job run has failed"), and whose `stateDetails` (String256) carries "Additional details of the job run state". AWS derives the terminal state from the submitted driver's outcome: a run whose Spark driver raises — here SparkPi given a non-numeric slice-count argument, so the driver throws java.lang.NumberFormatException — ends in state FAILED with failureReason USER_ERROR (a user-caused driver failure, not an EMR fault), and stateDetails describing that failure. Only a driver that exits successfully ends COMPLETED with failureReason absent. Recorded behavior confirms the (FAILED, USER_ERROR) pair for a driver that raises.
Emulator: the submitted jobDriver is ignored when the terminal state is chosen; the run ends state 'COMPLETED' with failureReason absent (the check reports failureReason None).
Why: an EMR-on-EKS client polls DescribeJobRun until a terminal state and then branches on state == 'FAILED' plus failureReason to decide whether to alarm, retry or surface a user error. Every run reads as a success, so failure handling, retry policy and the FailureReason classification path never execute; a genuinely broken Spark job is reported green, and the downstream stderr inspection a caller would do to diagnose it is never reached.
Fix: the job-run lifecycle/state machine behind StartJobRun in the emr-containers service crate (the state DescribeJobRun and ListJobRuns read back) — the terminal state must be derived from the submitted driver's outcome, yielding state=FAILED, failureReason=USER_ERROR and a stateDetails naming the driver failure when the driver raises or exits non-zero, and COMPLETED with no failureReason only when it succeeds.
Traces: emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream.

Cause 2 of 2: the driver's CloudWatch log stream is created but no driver stdout events are ever delivered to it.
Failing check: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group.
AWS: Smithy: ConfigurationOverrides.monitoringConfiguration.cloudWatchMonitoringConfiguration (CloudWatchMonitoringConfiguration) has a @required logGroupName (LogGroupName, @length 1..512, @pattern ^[\.\-_/#A-Za-z0-9]+$) and a logStreamNamePrefix (String256), documented as "You can configure your jobs to send log information to CloudWatch Logs". With that configuration AWS publishes the driver container's stdout and stderr into the named log group as log streams named <logStreamNamePrefix>/<virtualClusterId>/jobs/<jobRunId>/containers/<pod>/spark-<jobRunId>-driver/stdout (and .../stderr), and the events in the stdout stream are the driver's own stdout — for a successful SparkPi submission that includes the line "Pi is roughly <value>", with <value> near pi. The stream names are a template: the prefix, virtual-cluster id and job-run id come from the request and the created run; only the enclosing path shape is fixed. Emitting the stream with no events is not a partial success: a CloudWatch stream with no events is indistinguishable from logging having never happened.
Emulator: the stream is created — the check's poll for a stream whose name ends in /spark-<runId>-driver/stdout under the run prefix succeeds — but GetLogEvents(startFromHead=true) on it returns no event containing the driver's output for the whole arrival budget; the check reports "SparkPi result line: still [] at the deadline". The run itself is reported COMPLETED, so the emulator claims the driver ran to completion while delivering none of its output.
Why: CloudWatch Logs is the documented and only way to read an EMR-on-EKS driver's output. A client that tails the driver stdout/stderr stream to obtain a job's result, to confirm a job did the work it claims, or to diagnose a failure sees an empty stream for a run the control plane reports COMPLETED — so log-based verification, log-driven metric filters and subscription filters on that group, and any operator runbook that reads driver logs all see nothing.
Fix: the monitoring-delivery side of the job-run lifecycle in the emr-containers service crate — the component that, for a run with a cloudWatchMonitoringConfiguration, creates the driver stdout/stderr streams must also PutLogEvents for the driver's actual output into them (the stdout stream must carry the driver's stdout for the submitted driver, the stderr stream its stderr, including the thrown exception and the rejected argument when the driver raises — see Cause 1).
Traces: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the booted emulator. Overall 28/38 passed; emr-containers__logs 0/2 (both [mismatch]). The emulator is up and serving — 28 checks passed and every call in these two checks was answered 2xx.

Cause 1 — [mismatch] emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream
  check source, line 360:
    assert (final["state"], final.get("failureReason")) == ("FAILED", "USER_ERROR"), (
        f"the run whose driver throws ended {final['state']!r} with failureReason "
        f"{final.get('failureReason')!r}")
  AssertionError: the run whose driver throws ended 'COMPLETED' with failureReason None
  request: StartJobRun(virtualClusterId=<vc>, releaseLabel='emr-6.15.0-latest',
           jobDriver.sparkSubmitJobDriver={entryPoint: 'local:///usr/lib/spark/examples/jars/spark-examples.jar',
           entryPointArguments: ['not-a-slice-count'], sparkSubmitParameters: '--class org.apache.spark.examples.SparkPi ...'},
           configurationOverrides.monitoringConfiguration.cloudWatchMonitoringConfiguration={logGroupName: <group>, logStreamNamePrefix: 'failing'})
  expected: DescribeJobRun -> jobRun.state = 'FAILED', jobRun.failureReason = 'USER_ERROR', stateDetails describing the driver failure
  actual:   jobRun.state = 'COMPLETED', jobRun.failureReason absent
  (The check then goes on to require java.lang.NumberFormatException and the rejected argument 'not-a-slice-count' in the driver stderr stream; it never gets there. The group name and ids above are per-run values, not requirements.)

Cause 2 — [mismatch] emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group
  check source, line 407 (via _until at line 50):
    lines = _until(pi_lines, bool, _bounded(LOG_ARRIVAL_TIMEOUT_S, ctx), "SparkPi result line")
  AssertionError: SparkPi result line: still [] at the deadline
  request: StartJobRun(... entryPointArguments: ['10'], --class org.apache.spark.examples.SparkPi ...,
           configurationOverrides.monitoringConfiguration.cloudWatchMonitoringConfiguration={logGroupName: <group>, logStreamNamePrefix: 'sparkpi'})
  the run reached 'COMPLETED' and DescribeLogStreams(logGroupName=<group>,
           logStreamNamePrefix='sparkpi/<vcId>/jobs/<runId>/containers/') DID list a stream ending
           '/spark-<runId>-driver/stdout' — so the stream exists.
  expected: GetLogEvents(logGroupName=<group>, logStreamName=<that stream>, startFromHead=True) returns the driver's stdout, including an event whose message contains 'Pi is roughly ' followed by a value near pi (the check asserts 3.0 < value < 3.3)
  actual:   no event in that stream contains 'Pi is roughly ' for the whole 300 s arrival budget — the event list stays empty ([]).

Model evidence (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json):
  JobRun.state -> JobRunState enum [PENDING, SUBMITTED, RUNNING, FAILED, CANCELLED, CANCEL_PENDING, COMPLETED]
  JobRun.failureReason -> FailureReason enum [INTERNAL_ERROR, USER_ERROR, VALIDATION_ERROR, CLUSTER_UNAVAILABLE], doc "The reasons why the job run has failed"
  JobRun.stateDetails -> String256 @length 1..256, doc "Additional details of the job run state"
  CloudWatchMonitoringConfiguration.logGroupName required (@length 1..512, @pattern ^[\.\-_/#A-Za-z0-9]+$); .logStreamNamePrefix -> String256; shape doc "You can configure your jobs to send log information to CloudWatch Logs."
  StartJobRun: POST /virtualclusters/{virtualClusterId}/jobruns; DescribeJobRun: GET /virtualclusters/{virtualClusterId}/jobruns/{id}

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look at the emr-containers__logs section (0/2).

Cause 1 (check job-run-driver-exception-reaches-driver-stderr-stream):
3. Create an EKS cluster with a node group, logs:CreateLogGroup for the monitoring destination, an execution role with logs:CreateLogStream/PutLogEvents/DescribeLogStreams on that group, and emr-containers:CreateVirtualCluster over the cluster namespace.
4. StartJobRun with releaseLabel 'emr-6.15.0-latest', jobDriver.sparkSubmitJobDriver = SparkPi (entryPoint local:///usr/lib/spark/examples/jars/spark-examples.jar, --class org.apache.spark.examples.SparkPi) and the single entryPointArgument 'not-a-slice-count', plus configurationOverrides.monitoringConfiguration.cloudWatchMonitoringConfiguration = {logGroupName: <group>, logStreamNamePrefix: 'failing'}.
5. Poll DescribeJobRun until terminal. Expected state 'FAILED' with failureReason 'USER_ERROR' and a stateDetails naming the driver failure; observed 'COMPLETED' with no failureReason.
6. Then DescribeLogStreams under 'failing/<vcId>/jobs/<runId>/containers/' and GetLogEvents on the stream ending '/spark-<runId>-driver/stderr': it must contain java.lang.NumberFormatException and the rejected argument 'not-a-slice-count'.

Cause 2 (check job-run-driver-stdout-delivered-to-own-log-group):
7. With the same setup, StartJobRun with entryPointArguments ['10'] (a valid slice count) and cloudWatchMonitoringConfiguration {logGroupName: <group>, logStreamNamePrefix: 'sparkpi'}.
8. Poll DescribeJobRun until it reports 'COMPLETED'.
9. DescribeLogStreams(logGroupName=<group>, logStreamNamePrefix='sparkpi/<vcId>/jobs/<runId>/containers/') — the stream ending '/spark-<runId>-driver/stdout' IS listed.
10. GetLogEvents(logGroupName=<group>, logStreamName=<that stream>, startFromHead=True). Expected the driver's stdout, including an event containing 'Pi is roughly <value>' with value near pi; observed no events containing that line for the whole 300 s budget.

11. Re-replay both checks in trace_ids to confirm the fix; both must pass.
