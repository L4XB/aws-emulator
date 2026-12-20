Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session
Issue-Key: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group|_wait_for#29|AssertionError|raise AssertionError(f"{what}: still {value!r} when the wait ran out")
Issue-Key: athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session|_until#30|AssertionError|raise AssertionError(f"{what}: last read {value!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kms#TrentService
Issue-Commit: 02e9ac9de86f6f7258f2cd04ce26f263e0827fc9

# athena__kms__logs: a running Spark session never delivers any driver output to its configured CloudWatch log group (no streams, no events)

> _Note: this issue was identified against the code base at commit `02e9ac9de86f6f7258f2cd04ce26f263e0827fc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
One root cause, grounded in two failing behavioral checks.

Cause 1 of 1: Athena Spark session log delivery to CloudWatch Logs never happens — the session reaches a running state and echoes its MonitoringConfiguration, but no log stream is ever created in the named log group and no log event is ever written.
  AWS: recorded behavior only (the Athena Smithy model only types MonitoringConfiguration.CloudWatchLoggingConfiguration with Enabled/LogGroup/LogStreamNamePrefix; it says nothing about delivery, which is documented at https://docs.aws.amazon.com/athena/latest/ug/notebooks-spark-logging-monitoring.html). When a session is started in a workgroup whose execution role may write to the group, Athena creates log streams in that group named '<LogStreamNamePrefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout' and '.../stderr' and writes the container's output there as JSON objects carrying the line under the 'log' key. The group's kmsKeyId is unchanged by delivery, and the stream names always embed the session id. Delivery is bound to the session at start time: UpdateWorkGroup moving the workgroup's default CloudWatch logging to a different group does NOT move a session already running — that session keeps writing to the group it started with (including lines written after the update) and writes nothing to the new group, while a session started after the update writes only to the new group.
  Emulator: the session settles IDLE/BUSY and GetSession reports the requested CloudWatchLoggingConfiguration, but describe_log_streams(logGroupName=<group>, logStreamNamePrefix=<prefix>) stays [] until the check's 420 s budget expires, and filter_log_events over the session prefix likewise returns []. Because nothing at all is delivered, the start-time binding of the second check can never be observed either: 'second session events in the updated group: last read []'.
  Why: a client that starts a Spark session with CloudWatch logging enabled and then tails the group for driver output — the documented way to monitor and debug a notebook/session — waits forever and sees an empty group; monitoring, log-based alarms and any CMK-encrypted-log-group audit built on that output never fire. The negative guarantee (a running session is not re-pointed by a workgroup update) is equally unobservable, so code relying on either side of it cannot be validated.
  Fix: the athena session runtime's log-delivery path — the component that, for a session whose MonitoringConfiguration enables CloudWatch logging, creates the SPARK_DRIVER stdout/stderr streams in the named group through logs:CreateLogStream and emits the container lines through logs:PutLogEvents, with the group bound at StartSession time rather than resolved per write. Note the open issue 20261220T100226Z-athena-s3-a-spark-session-never-leaves-creating.md reports sessions stuck in CREATING; that is a different cause — here the sessions DO reach a running state and it is the delivery that is missing — so it does not cover these checks.
  Traces: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group, athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session.

## Evidence
athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group — AssertionError: log streams under the session prefix: still [] when the wait ran out (after StartSession returned a valid s-<16 hex> id, the session settled in a running state, and GetSession echoed Enabled=True with the requested LogGroup).

athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session — AssertionError: second session events in the updated group: last read [] (GetWorkGroup reported the updated default log group and GetSession reported before/after groups for the two sessions correctly; only the delivered events are missing).

Expected in both: streams '<prefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout' and '.../stderr' in the configured group, each event a JSON object with a non-empty 'log' member; the group still reporting the customer key it was created with.
Actual: the configured log group holds no stream and no event for the session for the whole polling budget.

## Steps to Reproduce
1. kms.create_key with a policy admitting logs.<region>.amazonaws.com for GenerateDataKey*/Decrypt* on the log-group encryption context.
2. logs.create_log_group(logGroupName='/aws/athena/sessions/<name>', kmsKeyId=<key arn>).
3. iam.create_role trusted by athena.amazonaws.com with logs:CreateLogStream/PutLogEvents/DescribeLogStreams on that group.
4. athena.create_work_group with EngineVersion 'Apache Spark version 3.5', that ExecutionRole, EnforceWorkGroupConfiguration=False.
5. athena.start_session(WorkGroup=..., EngineConfiguration={}, MonitoringConfiguration={'CloudWatchLoggingConfiguration': {'Enabled': True, 'LogGroup': <group>, 'LogStreamNamePrefix': 'drv-'}}) and wait for IDLE/BUSY.
6. logs.describe_log_streams(logGroupName=<group>, logStreamNamePrefix='drv-') — observe []; filter_log_events over '<prefix>/workgroups/<wg>/sessions/<session>/SPARK_DRIVER/' — observe no events.
7. For the second check: start a session, athena.update_work_group moving MonitoringConfiguration to a second group, start another session, and observe that neither group ever receives any event.
