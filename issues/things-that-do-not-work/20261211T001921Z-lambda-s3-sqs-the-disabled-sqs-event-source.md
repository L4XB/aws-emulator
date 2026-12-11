Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# lambda__s3__sqs: the disabled-SQS-event-source-mapping contract reaches no verdict — the check is killed at the 60 s replay bound before the mapping's own delivery calibration completes

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: the contract that an event source mapping moved to Enabled=False delivers nothing while disabled, keeps the message on the queue, and delivers it once re-enabled is never graded — the check is cut at the replay bound with the single diagnostic "Error: Check timed out after 60.0s", before the enabled-path calibration delivery it measures everything else against is observed. Failing check: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

AWS: Smithy: lambda UpdateEventSourceMapping takes Enabled and answers EventSourceMappingConfiguration carrying State and StateTransitionReason; CreateEventSourceMapping over an SQS EventSourceArn attaches a poller that calls sqs:ReceiveMessage and invokes the function with the aws:sqs event. On AWS the enabled mapping delivers a queued message to the function within seconds, the mapping then reports State "Disabled" and its pollers stop, a message sent while disabled stays on the queue (ApproximateNumberOfMessages >= 1) and is never handed to the function, and re-enabling the same mapping delivers exactly that still-queued message. Recorded behavior only for the delivery latency itself.

Emulator: no part of the trajectory is observable within the budget. The only output is "Error: Check timed out after 60.0s"; no AWS call is refused (no error code, no non-2xx), so the control plane accepts CreateEventSourceMapping and UpdateEventSourceMapping while the check never reaches its first assertion. Hypothesis: the enabled mapping's first delivery to the sink (the calibration message written to the report prefix in S3) never lands, which is the same absence already filed for sibling headings; if it does land, the subsequent idle/absence window still produces no verdict within the bound.

Why: a client wiring an SQS-triggered function and toggling Enabled cannot tell a mapping that stopped polling from one that never polled; both the negative guarantee (no invocation while disabled, message retained) and the recovery guarantee (re-enabling drains the backlog) are unverifiable, which is silent data loss rather than a reported failure.

Fix: the lambda event-source-mapping poller for SQS sources and its Enabled/Disabled lifecycle — delivery on an Enabled queue mapping, stopping the poller when Enabled=False (with State/StateTransitionReason reflecting it), leaving unconsumed messages on the queue, and resuming delivery of the backlog on re-enable. Open issues carry this same check and the same family under OTHER headings and therefore do not cover this one: 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md (lambda__pipes__sqs), 20261130T074948Z-lambda-sqs-stepfunctions-an-enabled-sqs-event-source--r2.md and 20261210T203131Z-lambda-sqs-an-sqs-event-source-mapping-with--r2.md (lambda__sqs). This cause is filed so this run's replay key is carried by an open issue under this heading.

Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative (verdict mismatch, killed at the 60 s bound with no assertion reached).

## Evidence
Expected (AWS): with an enabled mapping (BatchSize=1) from an SQS queue to a function that writes one report object per batch into s3://<bucket>/reports/, a sent message produces a report naming its body within seconds; UpdateEventSourceMapping(Enabled=False) then reports State "Disabled"; a message sent after the pollers go idle produces no report for a window sized from the measured latency and leaves ApproximateNumberOfMessages >= 1; UpdateEventSourceMapping(Enabled=True) then delivers that same message.

Actual: verdict mismatch with the single detail "Error: Check timed out after 60.0s" — no report object matching the calibration body is observed, no refusal or non-2xx is reported anywhere, and none of the four assertions above is ever evaluated.

## Steps to Reproduce
1. Create an S3 bucket, an SQS queue and a Lambda whose handler writes {"records": [{"body": ...}]} to s3://<bucket>/reports/<id>.json, on a role allowed sqs:ReceiveMessage/DeleteMessage and s3:PutObject.
2. lambda CreateEventSourceMapping(EventSourceArn=<queue arn>, FunctionName=<fn>, BatchSize=1, Enabled=True) and wait for State "Enabled".
3. SendMessage a calibration body and poll s3://<bucket>/reports/ for a report naming it: no report arrives, and the check is killed at the 60 s bound here.
4. The rest of the contract — UpdateEventSourceMapping(Enabled=False) reporting "Disabled", no invocation for a message sent while disabled, ApproximateNumberOfMessages >= 1, and delivery of that message after UpdateEventSourceMapping(Enabled=True) — is therefore never graded.
