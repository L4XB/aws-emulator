Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected
Issue-Key: apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected|run#28|Timeout|time.sleep(2.0)
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# apigateway__firehose__s3: the API Gateway -> Firehose PutRecord integration check never completes — the emulator does not reach the recorded state inside the check's 60 s budget

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
One net-new root cause (Cause 1 of 1). Failing check: apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected.

Cause 1 of 1: the trajectory 'REST API AWS integration -> Firehose PutRecord -> S3 delivery' never converges against the emulator; the check consumed its entire 60 s budget without reaching the point it asserts on, so no answer was ever graded.

AWS:      recorded behavior only (the harness recorded this whole trajectory inside the same budget against AWS). The recording drives a REST API whose AWS integration calls Firehose PutRecord for the request body, then reads the delivered object out of the delivery stream's S3 destination, and separately expects a record carrying no Data to be refused. Firehose PutRecord's own refusal classes are modelled (com.amazonaws.firehose PutRecord -> InvalidArgumentException, ResourceNotFoundException, ServiceUnavailableException); the delivery leg is recorded behavior only.
Emulator: the check produced no assertion at all — the replay reports only 'Error: Check timed out after 60.0s'. Something on this path does not complete: either the gateway's AWS integration to Firehose does not answer, or the delivery stream never writes the record to its S3 destination, so the polling loop waiting for the delivered object never terminates.
Why:      a client that fronts a Firehose delivery stream with an API Gateway integration gets a request that never settles and a record that never lands in S3; because the check never reaches its assertions, the refusal of a data-less record is also ungraded.
Fix:      the API Gateway AWS-integration execution path for the firehose target and/or the Firehose delivery-stream handler that flushes buffered records to the S3 destination. A fixer should first establish WHERE the trajectory stalls (gateway integration response vs. S3 delivery) — the replay output carries no further diagnosis than the timeout.
Note:     this issue is grounded in a timeout, not in an observed wrong value: the divergence is that the emulator does not reach the recorded state within the budget AWS satisfied. It is filed rather than dropped so the non-convergence is not lost.
Traces:   apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected.

## Evidence
Check apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false).

Actual (emulator):
  Error: Check timed out after 60.0s
(no assertion was reached; this is the whole detail the replay reports for this check.)

Expected (AWS): the check completes inside its budget — the stage request is answered by the Firehose PutRecord integration, the posted body appears as an object under the delivery stream's S3 destination prefix, and a PutRecord whose Record carries no Data is refused. Stream names, bucket names, api ids and object keys are per-run values.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Create a Firehose delivery stream with an S3 destination, and a REST API whose method has an AWS integration targeting Firehose PutRecord for that stream.
3. Deploy a stage and POST a body through it, then poll the destination bucket for the delivered record.
4. Observe the check never finishes: it is killed at its 60 s budget with no response graded.
5. Expected: the integration answers, the record is delivered to S3 and read back, and a PutRecord with a Record lacking Data is refused.
6. Re-replay apigateway__firehose__s3.firehose-putrecord-integration-delivers-the-body-and-a-record-without-data-is-rejected to confirm the fix.
