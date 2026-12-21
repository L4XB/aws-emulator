Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__iot__s3.topic-rule-firehose-where-clause-unmatched-array-never-delivered
Issue-Key: firehose__iot__s3.topic-rule-firehose-where-clause-unmatched-array-never-delivered|run#27|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iot#AWSIotService com.amazonaws.iotdataplane#IotMoonrakerService com.amazonaws.s3#AmazonS3
Issue-Commit: e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1

# firehose__iot__s3: an IoT topic-rule firehose action delivers nothing — no record ever reaches the delivery stream's S3 destination, so the batchMode rule's matched array never lands (1 cause, 1 check)

> _Note: this issue was identified against the code base at commit `e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
One net-new root cause, grounded in the only failing check under the report heading `### firehose__iot__s3`, which the suite report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a matching, enabled topic rule whose action is `firehose` (batchMode true) never delivers any record to the named Kinesis Data Firehose delivery stream, so no object ever appears in the stream's S3 destination even for a message that satisfies the rule's WHERE clause.
AWS: Smithy com.amazonaws.iot#FirehoseAction — required roleArn and deliveryStreamName, optional separator (pattern ^([\n\t])|(\r\n)|(,)$, "A character separator that will be used to separate records written to the Firehose stream") and batchMode, documented as "Whether to deliver the Kinesis Data Firehose stream as a batch by using PutRecordBatch... When batchMode is true and the rule's SQL statement evaluates to an Array, each Array element forms one record in the PutRecordBatch request". For every message a matching, enabled rule accepts, IoT assumes roleArn and puts the evaluated records to the stream (PutRecord/PutRecordBatch); an ExtendedS3 destination with BufferingHints SizeInMBs 1 / IntervalInSeconds 0 then writes them as S3 objects whose bodies are the records joined by the configured separator. A message that fails the WHERE clause yields no record at all, and the same array delivered once its message matches lands in full.
Emulator: nothing is ever delivered. The check is killed by the harness: "Check timed out after 60.0s". Its first step after the stream reaches ACTIVE is a positive control that publishes a matching array and polls the destination bucket for up to 30 s, retried up to 8 times — all of its remaining budget is spent in that loop with the bucket staying empty, so the assertion "no matching array reached s3://<bucket>; the rule never delivered" is the state it is in when the budget ends. CreateDeliveryStream, DescribeDeliveryStream (ACTIVE) and the DeliveryStreamARN shape all succeed first, so the gap is the rule-to-stream delivery leg, not stream creation. Hypothesis (neither the model nor the recording states the mechanism): the firehose action is accepted by CreateTopicRule but executes no PutRecordBatch against the firehose service's state, or the stream's ExtendedS3 destination never flushes buffered records into the S3 bucket.
Why: a client that archives device telemetry through the documented IoT -> Firehose -> S3 path loses every record silently: the rule is created, the publish is accepted with no error, the stream reports ACTIVE, and the data simply never arrives. The negative guarantee the check exists to pin (elements of an array whose message fails the WHERE clause are never delivered) is also vacuous, because nothing is delivered whether the clause matches or not.
Fix: the iot service's topic-rule action dispatch — the firehose action executor must, on each accepted message, evaluate the SQL result (each array element becoming one record when batchMode is true), assume roleArn and write the records into the firehose service's delivery-stream state; and the firehose ExtendedS3 destination must flush buffered records into the configured S3 bucket per its BufferingHints, joined by the configured separator.
Traces: firehose__iot__s3.topic-rule-firehose-where-clause-unmatched-array-never-delivered.

## Evidence
Suite: 105/125 passed. Per-service: firehose__iot__s3 0/1 (0%), 1 failed.

[mismatch] firehose__iot__s3.topic-rule-firehose-where-clause-unmatched-array-never-delivered
  Error detail, verbatim: `Check timed out after 60.0s`

  Expected, in order: s3 CreateBucket + firehose CreateDeliveryStream(DirectPut, ExtendedS3DestinationConfiguration with BufferingHints SizeInMBs 1 / IntervalInSeconds 0) -> ACTIVE with DeliveryStreamARN arn:<partition>:firehose:<region>:<account>:deliverystream/<name>; iot CreateTopicRule with sql "SELECT VALUE readings FROM '<topic>' WHERE route = 'archive'" and a firehose action (batchMode true, separator "\n"); then
    1. a publish with route 'archive' lands: every element of the readings array appears as one newline-separated JSON record in an object under the bucket;
    2. a publish with route 'discard' delivers no element, while a matching publish sent just after it does land (the barrier);
    3. re-publishing the same array with route 'archive' lands it in full.
  Actual: step 1 never happens. The bucket stays empty through the positive-control loop (8 attempts, each polling list_objects_v2/get_object for 30 s) and the check is killed at its 60 s budget, so no status, object or record is ever produced for the firehose action. Stream creation, the ACTIVE transition and the ARN shape all succeeded before it.

Requirements vs per-run values: the delivery itself (one record per array element when batchMode is true, joined by the configured separator in the destination object), and the suppression of records for a message failing the WHERE clause, are requirements. The generated bucket/stream/rule/topic names, the tokens, and the observed latency are per-run values.

## Steps to Reproduce
1. Boot the emulator. s3 CreateBucket <bucket>; create an IAM role firehose.amazonaws.com can assume with s3:PutObject etc. on that bucket.
2. firehose CreateDeliveryStream(DeliveryStreamName=<stream>, DeliveryStreamType=DirectPut, ExtendedS3DestinationConfiguration={RoleARN:<role>, BucketARN:arn:aws:s3:::<bucket>, BufferingHints:{SizeInMBs:1, IntervalInSeconds:0}}); wait for DescribeDeliveryStream -> ACTIVE.
3. Create an IAM role iot.amazonaws.com can assume with firehose:PutRecordBatch on the stream ARN.
4. iot CreateTopicRule(ruleName=<rule>, topicRulePayload={sql:"SELECT VALUE readings FROM '<topic>' WHERE route = 'archive'", awsIotSqlVersion:"2016-03-23", ruleDisabled:false, actions:[{firehose:{roleArn:<role>, deliveryStreamName:<stream>, batchMode:true, separator:"\n"}}]}).
5. iot-data Publish to <topic> with payload {"route":"archive","readings":[{"token":"t","seq":0},{"token":"t","seq":1}]}.
6. s3 ListObjectsV2(Bucket=<bucket>) repeatedly for 30 s: observe the bucket stays empty — no object, no record — instead of one object whose body holds the array's elements as newline-separated JSON.
7. Re-replay firehose__iot__s3.topic-rule-firehose-where-clause-unmatched-array-never-delivered.
