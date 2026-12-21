Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__pipes__sqs.log-group-target-writes-the-rendered-template-or-the-whole-record-as-the-message
Issue-Key: logs__pipes__sqs.log-group-target-writes-the-rendered-template-or-the-whole-record-as-the-message|_wait_for#31|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# logs__pipes__sqs: a pipe with a CloudWatch Logs target writes no log event

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe (CloudWatchLogsLogGroup target)

## Description
Cause 1 of 1: a running pipe whose target is a log group never writes the event payload as a log message.

AWS: recorded behaviour only (Pipes target documentation). A pipe into a log group writes the event payload as the log message — the rendered InputTemplate when TargetParameters.InputTemplate is set, otherwise the whole SQS record (an envelope carrying eventSource 'aws:sqs' and eventSourceARN of the source queue) — into the stream configured by CloudWatchLogsParameters.LogStreamName.

Emulator: the check waited for the pipe to run and the log events to appear and was killed at its 60s budget (`Check timed out after 60.0s`): no log event was written for either the templated or the untemplated pipe.

Why: a client using a pipe to land events in CloudWatch Logs (the standard cheap audit path) gets a pipe that reports RUNNING and consumes nothing observable — the log group stays empty and the InputTemplate rendering cannot be verified.

Fix: the Pipes target executor for CloudWatchLogsLogGroup targets — put the rendered template (or the whole record envelope) as a log event into the configured stream.

Traces: logs__pipes__sqs.log-group-target-writes-the-rendered-template-or-the-whole-record-as-the-message.

## Evidence
Expected: GetLogEvents on the configured stream returns the rendered InputTemplate for the templated pipe and the full SQS record envelope (eventSource 'aws:sqs', eventSourceARN of the source queue) for the untemplated one.
Actual: no log events — 'Check timed out after 60.0s'.

## Steps to Reproduce
1. Create a queue, a log group with a stream, a pipe role, and two pipes from the queue into the log group — one with TargetParameters.InputTemplate, one without.
2. Send a record to the source queue and poll logs:GetLogEvents for the stream: no event appears.
