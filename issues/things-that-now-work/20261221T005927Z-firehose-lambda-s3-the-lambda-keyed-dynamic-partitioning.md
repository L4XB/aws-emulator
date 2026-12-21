Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected
Issue-Key: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected|run#22|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# firehose__lambda__s3: the Lambda-keyed dynamic-partitioning scenario never completes, so the static-prefix refusal and the keyed delivery are never observed

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: an ExtendedS3 delivery stream that derives partition keys from a Lambda transform makes no progress, so the check is cut off at the harness cap.
  AWS: recorded behavior only (the Firehose model does not express prefix-expression validation or delivery timing). The recording shows two halves. Negative: CreateDeliveryStream (or UpdateDestination) with dynamic partitioning enabled and a Prefix that names no partition key — the static `by-lambda/all-tenants/` — is REFUSED, with the refusal's code and message read off the ClientError. Positive: the same stream with Prefix `by-lambda/tenant=!{partitionKeyFromLambda:tenant}/` and ErrorOutputPrefix `failed/!{firehose:error-output-type}/` accepts records whose Lambda transform returns `metadata.partitionKeys`, and the delivered objects land under the key the returned partition key expands to.
  Emulator: the check never completes — `Check timed out after 60.0s`. Neither the refusal of the static prefix nor the keyed delivery is ever reached, so the operation's behaviour on this input is entirely unobserved.
  Why: a client cannot learn that its static prefix is invalid (it gets no refusal at all within any usable time), and a client that relies on Lambda-derived partition keys never sees a delivered object under the expanded key, so downstream partition-aware readers find nothing.
  Fix: the Firehose delivery-stream handler and its delivery runtime — the dynamic-partitioning prefix validation must refuse a Prefix carrying no partition-key expression at create/update time with AWS's code and message, and the Lambda-transform delivery path must settle instead of hanging. The open issue 20261216T124749Z-firehose-lambda-s3-an-extendeds3-delivery-stream-with.md covers the three sibling transform-result checks and does not carry this check's replay key.
  Traces: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected

## Evidence
Check firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected
  expected: CreateDeliveryStream/UpdateDestination with dynamic partitioning on and Prefix 'by-lambda/all-tenants/' (no partition-key expression) is refused with a ClientError code and message; the same stream with Prefix 'by-lambda/tenant=!{partitionKeyFromLambda:tenant}/' delivers records under the expanded key.
  actual:   Error: Check timed out after 60.0s — neither the refusal nor any delivered object was observed.

## Steps to Reproduce
1. Create a bucket and a Lambda function that returns each record with result 'Ok' and metadata.partitionKeys taken from the record body.
2. CreateDeliveryStream of type ExtendedS3 with ProcessingConfiguration pointing at that function, DynamicPartitioningConfiguration enabled, Prefix 'by-lambda/all-tenants/' and ErrorOutputPrefix 'failed/!{firehose:error-output-type}/' — expect a refusal.
3. Repeat with Prefix 'by-lambda/tenant=!{partitionKeyFromLambda:tenant}/', PutRecord a document naming its own keys, and list the bucket for the expanded key.
4. The check makes no progress and is cut off at 60 s.
