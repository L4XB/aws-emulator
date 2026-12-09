Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
Issue-Key: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered|_collect#31|Timeout|resp = sqs.receive_message(
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# pipes__sqs: a pipe with FilterCriteria never delivers the matching SQS message to its target, so the non-matching-filter negative reaches no verdict

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause, grounded in the failing check under the `pipes__sqs` heading. The check is cut off at the harness's 60 s ceiling, which is how a never-arriving delivery presents: it polls the target queue for the matching message until the budget runs out.

--- Cause 1 of 1: an EventBridge Pipe whose source is an SQS queue and which carries FilterCriteria delivers nothing ---
AWS: recorded behavior only (the filtering semantics and the record envelope are not described by the Pipes model). A running pipe with an SQS source, an SQS target and a FilterCriteria pattern delivers the message whose body MATCHES the pattern to the target, wrapped in the SQS record envelope Pipes puts on the target — the members attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, messageAttributes, messageId and receiptHandle — and withholds the NON-matching message, leaving it on the source queue. The negative (the non-matching message never reaching the target) is only meaningful once the matching one has been observed arriving, which is the calibration the check performs first.
Emulator: nothing arrives on the target at all. The check spends its entire budget waiting for the matching message, so no verdict is reached on the envelope, on the filter's positive leg, or on the withholding of the non-matching message.
Why: a pipe that never delivers silently drops every source message — the consumer is never invoked and there is no error for the producer to see. A client cannot distinguish "the filter excluded my event" from "the pipe is not running", so filter configuration cannot be validated against the emulator at all.
Fix: the Pipes data plane — a pipe in a running state must poll its SQS source, evaluate FilterCriteria against each message, and deliver the matching ones to the target wrapped in the SQS record envelope (attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, messageAttributes, messageId, receiptHandle), withholding non-matching ones. Related but distinct open issues name other pipe paths and do not cover this one: 20261207T233744Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r5.md (a CloudFormation-deployed pipe with template-declared FilterCriteria and a Lambda target) and 20261206T170621Z-lambda-pipes-sqs-the-under-permissioned-pipe-negative.md (the under-permissioned-pipe negative).
Traces: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): service heading `### pipes__sqs`; the check is not marked ALREADY FILED or OWNED.

  [mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
    Error: Check timed out after 60.0s
    The check creates an SQS source, an SQS target and a pipe with FilterCriteria, then polls the target for the MATCHING message (asserting the Pipes SQS record envelope keys attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, messageAttributes, messageId, receiptHandle) before asserting the non-matching message is withheld. It never gets past that first observation.

No status, error code or message is produced by the emulator here — the API calls that create the pipe succeed and the delivery simply never happens, so the failure is the absent delivery rather than a refusal. The timeout is the emulator's: the harness reached the cap on an SQS receive against a queue the emulator serves.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### pipes__sqs` section.
3. Re-replay pipes__sqs.pipe-filter-criteria-non-matching-not-delivered: create a source SQS queue and a target SQS queue, then CreatePipe with the source queue as Source, the target queue as Target and a SourceParameters FilterCriteria pattern that matches one body shape; wait for the pipe to report running.
4. Send a message whose body MATCHES the pattern. It must arrive on the target wrapped in the Pipes SQS record envelope, carrying attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, messageAttributes, messageId and receiptHandle.
5. Send a message whose body does NOT match. It must never reach the target, and the check must reach this verdict inside the 60 s harness budget instead of being cut off waiting on step 4.
