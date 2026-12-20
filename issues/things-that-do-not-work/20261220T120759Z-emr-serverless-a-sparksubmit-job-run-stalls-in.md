Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.job-run-id-scoped-to-its-application-rejected
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless.job-run-id-scoped-to-its-application-rejected|_wait#25|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 57b52a999a227e5bc642686eb416c767b25af205

# EMR Serverless: a sparkSubmit job run stalls in QUEUED and never reaches a terminal JobRunState, so SUCCESS is never observable

> _Note: this issue was identified against the code base at commit `57b52a999a227e5bc642686eb416c767b25af205`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
One net-new root cause in the emr-serverless crate.

Cause 1 of 1: a single accepted sparkSubmit job run (SparkPi from the bundled examples JAR, autoStart application, no other run in flight) advances SUBMITTED -> PENDING -> QUEUED and then stops advancing: it never reaches RUNNING and never reaches any terminal JobRunState, so a client polling GetJobRun for SUCCESS/FAILED/CANCELLED polls forever. Failing check: emr-serverless.job-run-id-scoped-to-its-application-rejected.

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — JobRunState enum = SUBMITTED | PENDING | SCHEDULED | RUNNING | SUCCESS | FAILED | CANCELLING | CANCELLED | QUEUED; JobRun.state and JobRun.stateDetails are both required, and JobRun carries startedAt ("the date and time when the job moved to the RUNNING state"), endedAt ("when the job was terminated"), queuedDurationMilliseconds ("the total time for a job in the QUEUED state") and totalExecutionDurationSeconds ("only available for job runs in a COMPLETED, FAILED, or CANCELLED state"). The model therefore states that QUEUED is a transient admission state a run leaves for SCHEDULED/RUNNING and then for a terminal state. Recorded behavior only for the timing: on AWS a SparkPi run on an application with capacity leaves QUEUED, runs, and settles in SUCCESS; the run is not parked in QUEUED indefinitely.

Emulator: GetJobRun(applicationId=<owner>, jobRunId=<run>) keeps answering state 'QUEUED' with stateDetails 'Job run queued, waiting for capacity.' for the whole remaining poll window; updatedAt stops moving after the QUEUED transition, startedAt/endedAt/totalExecutionDurationSeconds are never populated, and the check is cut off with "an ended job run not reached". The run was the only run on its application and the application had maximumCapacity cpu=8vCPU/memory=32GB, so there is no capacity condition that would legitimately hold it queued. Everything in the same check that precedes the wait passes, including the cross-application ResourceNotFoundException "Job Run with given ID doesn't exist" refusals for GetJobRun and CancelJobRun — the divergence is purely that the run's state machine stops at QUEUED.

Why: every EMR Serverless client workflow is "StartJobRun, then poll GetJobRun/ListJobRuns until the state is terminal". A run that parks in QUEUED makes that poll non-terminating: orchestrators (Step Functions .sync-style waiters, Airflow sensors, CI jobs) hang until their own timeout and then report a false timeout failure rather than the job's real outcome, and no run ever exposes startedAt, endedAt, queuedDurationMilliseconds or totalExecutionDurationSeconds because those are only set on the transitions the emulator never makes.

Fix: the job-run state machine / scheduler in the emr-serverless crate's job-run state layer — the component that advances a run's state and stamps updatedAt must drive QUEUED on to SCHEDULED, RUNNING and a terminal state (SUCCESS for a workload that completes) and populate the transition timestamps, rather than leaving the run parked in QUEUED.

Not covered by the open emr-serverless issues: 20261130T134035Z-emr-serverless-a-job-run-submitted-alongside-another.md (a run stuck in SUBMITTED when another run of the same application is in flight — here there is exactly one run and it does leave SUBMITTED), 20261024T013257Z-emr-serverless-job-runs-never-execute-the-submitted.md / 20261022T154846Z / 20261026T072046Z (a run that DOES reach a terminal state, the wrong one), and the 20261216T222858Z..20261219T042236Z StopApplication-teardown family. They are named here for dedup only, not as coverage.

Traces: failing behavioral check emr-serverless.job-run-id-scoped-to-its-application-rejected.

## Evidence
Behavioral suite replay against this checkout: 62/77 checks passed; failing check emr-serverless.job-run-id-scoped-to-its-application-rejected, verdict mismatch.

AssertionError raised at check line 185 (the wait for a terminal state before asserting SUCCESS):
  "an ended job run not reached within 5s; last read {'applicationId': '0000000000000001', 'jobRunId': 'j000000000000001', 'name': 'scoped-pi', ... 'createdAt': 2026-12-20 12:00:37, 'updatedAt': 2026-12-20 12:00:43, 'state': 'QUEUED', 'stateDetails': 'Job run queued, waiting for capacity.', 'releaseLabel': 'emr-7.0.0', 'jobDriver': {'sparkSubmit': {'entryPoint': 'local:///usr/lib/spark/examples/jars/spark-examples.jar', 'entryPointArguments': ['2'], 'sparkSubmitParameters': '--class org.apache.spark.examples.SparkPi ...'}}, 'executionTimeoutMinutes': 720, 'mode': 'BATCH', 'attempt': 1, ...}"

Expected: the run leaves QUEUED and settles in a terminal JobRunState (SUCCESS for SparkPi), with startedAt/endedAt/totalExecutionDurationSeconds populated.
Actual: state stays 'QUEUED', no startedAt, no endedAt, no totalExecutionDurationSeconds, updatedAt frozen at the QUEUED transition.

The application id '0000000000000001', run id 'j000000000000001' and the wall-clock timestamps are this run's generated values and are not part of the requirement; the requirement is that QUEUED is left for a terminal state. The 5 s figure in the message is the check's remaining budget after the earlier phases, not an AWS latency requirement — the point is that no further transition ever occurs.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at its data listener.
2. iam CreateRole with an emr-serverless.amazonaws.com AssumeRole trust policy; keep the role ARN.
3. emr-serverless CreateApplication(type='SPARK', releaseLabel='emr-7.0.0', autoStartConfiguration={enabled:true}, autoStopConfiguration={enabled:true,idleTimeoutMinutes:1}, maximumCapacity={cpu:'8vCPU',memory:'32GB'}, clientToken=...); poll GetApplication until state == 'CREATED'.
4. StartJobRun(applicationId=<that application>, executionRoleArn=<the role>, name='scoped-pi', jobDriver={sparkSubmit:{entryPoint:'local:///usr/lib/spark/examples/jars/spark-examples.jar', entryPointArguments:['2'], sparkSubmitParameters:'--class org.apache.spark.examples.SparkPi --conf spark.dynamicAllocation.enabled=false --conf spark.executor.instances=1 --conf spark.driver.cores=1 --conf spark.driver.memory=2g --conf spark.executor.cores=1 --conf spark.executor.memory=2g'}}).
5. Poll GetJobRun(applicationId, jobRunId) every 2 s. Observe it reach 'QUEUED' within a few seconds and then never change: no SCHEDULED, no RUNNING, no SUCCESS/FAILED/CANCELLED, and updatedAt stops advancing. Expected: the run leaves QUEUED and ends in SUCCESS.
6. Or replay the behavioral check emr-serverless.job-run-id-scoped-to-its-application-rejected.
