Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream
Issue-Key: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group|_until#42|AssertionError|raise AssertionError(f"{what}: still {value!r} at the deadline")
Issue-Key: emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream|_poll#42|AssertionError|raise AssertionError(f"{label} never reached the expected state; last seen {seen!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# emr-containers: a submitted job run never leaves RUNNING, so no job reaches a terminal state and no driver stdout/stderr is delivered to its CloudWatch log group

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Cause 1 of 1: a job run admitted to a virtual cluster never settles.
AWS: a job run submitted with StartJobRun progresses through its lifecycle to a terminal state — COMPLETED for a successful SparkPi submission and FAILED for one whose driver throws (entryPointArguments that cannot be parsed yield a java.lang.NumberFormatException) — and, with a monitoringConfiguration.cloudWatchMonitoringConfiguration, the driver's stdout and stderr are delivered to <logGroupName> under the configured <logStreamNamePrefix> so the thrown exception is readable in the driver stderr stream.
Emulator: DescribeJobRun reports state 'RUNNING' with stateDetails 'Job run admitted to the virtual cluster.' for the whole polling budget for both the succeeding and the failing submission; no terminal state is ever reached and no driver log stream or event appears in the configured log group.
Why: a client that waits for a terminal job-run state (the documented way to learn a Spark job's outcome) waits forever, and nothing in CloudWatch Logs reveals the driver's output or its exception — the failure is indistinguishable from a job still starting.
Fix: the job-run state machine behind StartJobRun/DescribeJobRun and the CloudWatch monitoring delivery it drives.
Traces: emr-containers__logs.job-run-driver-stdout-delivered-to-own-log-group, emr-containers__logs.job-run-driver-exception-reaches-driver-stderr-stream.

## Evidence
"job run: still {'id': '00000000084vqbrtkkyn4v73q', ..., 'state': 'RUNNING', ..., 'configurationOverrides': {'monitoringConfiguration': {'cloudWatchMonitoringConfiguration': {'logGroupName': '/sim2real-xsvc/emrc-jobs-85bd2ae3859b', 'logStreamNamePrefix': 'sparkpi'}}}, ..., 'stateDetails': 'Job run admitted to the virtual cluster.'} at the deadline" (expected a terminal COMPLETED).
"job run never reached the expected state; last seen {'id': '00000000084vqbofkzyl72qkr', ..., 'state': 'RUNNING', ..., 'jobDriver': {'sparkSubmitJobDriver': {'entryPointArguments': ['not-a-slice-count'], ...}}, 'stateDetails': 'Job run admitted to the virtual cluster.'}" (expected FAILED with java.lang.NumberFormatException in the driver stderr stream).

## Steps to Reproduce
1. emr-containers:CreateVirtualCluster and create an execution role.
2. logs:CreateLogGroup for the monitoring destination.
3. StartJobRun with releaseLabel emr-6.15.0-latest, the SparkPi sparkSubmitJobDriver and configurationOverrides.monitoringConfiguration.cloudWatchMonitoringConfiguration naming that group and a logStreamNamePrefix — once with entryPointArguments ['10'] and once with ['not-a-slice-count'].
4. Poll DescribeJobRun — both stay 'RUNNING' with stateDetails 'Job run admitted to the virtual cluster.'; DescribeLogStreams on the group shows no driver stdout/stderr stream.
