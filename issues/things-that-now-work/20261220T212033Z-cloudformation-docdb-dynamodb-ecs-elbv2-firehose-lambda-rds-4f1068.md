Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys
Issue-Key: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys|_assert_delivery_stream_lands_in_bucket#23|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 67584d23ccbaf776d4479880791ef9cc09c98009

# cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds: a record put to the nine-stack estate's ExtendedS3 delivery stream never lands in its destination bucket

> _Note: this issue was identified against the code base at commit `67584d23ccbaf776d4479880791ef9cc09c98009`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
Cause 1 of 1: PutRecord against the estate's Firehose delivery stream (S3/ExtendedS3 destination, GZIP compression) is accepted, but the record is never delivered — not one object appears in the destination bucket for the whole delivery budget. Failing check: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys.

AWS: Smithy (com.amazonaws.firehose#Firehose) models PutRecord(DeliveryStreamName @length 1..64 @pattern ^[a-zA-Z0-9_.-]+$, Record) -> PutRecordOutput{RecordId (required), Encrypted}; the modeled refusals are InvalidArgumentException / ResourceNotFoundException / InvalidSourceException / InvalidKMSResourceException (400) and ServiceUnavailableException (503). The delivery itself is not modeled — recorded behavior only: against AWS, an ACTIVE delivery stream whose destination is the stack's S3 bucket with GZIP compression writes the buffered record out as a GZIP-compressed object under the destination bucket once a buffering hint elapses (the stream's buffering interval, 60 s in this estate), and the recording found the marker payload inside a newly listed object within the poll window. DescribeDeliveryStream reported DeliveryStreamStatus=ACTIVE and GetMetricStream's FirehoseArn ended in :deliverystream/<stream>, so the destination wiring was in place when the record was put.

Emulator: PutRecord returns without error, and then nothing is ever delivered. The check lists the destination bucket repeatedly for the entire budget and reads zero new objects: "no GZIP object in '<bucket>' carried the record '<marker>' put to '<stream>' (0 new objects read)". The absence is total — no object at all is created, so this is not a compression, prefix or content-type difference.

Why: a client that puts records to a delivery stream and then reads them from the destination bucket (the normal Firehose contract — the data plane is the delivery, not the PutRecord ack) gets a successful RecordId and no data, forever. Every downstream consumer of the bucket (Athena over delivered objects, metric-stream consumers, log archives) sees an empty prefix and cannot distinguish "not yet buffered" from "never delivered".

Why this is net-new: the open issues on this estate (20261201T122944Z-cloudformation-docdb-... IAM managed policy, 20261215T045734Z-cloudformation-docdb-... Custom::S3AutoDeleteObjects, 20261213T070725Z-cloudformation-docdb-... RDS secret connection details) are all deploy-time causes; the estate now deploys far enough to reach the delivery assertion, which is a distinct data-plane cause. The existing firehose delivery issues name different configurations (Lambda ProcessingConfiguration, HttpEndpointDestination, IoT topic-rule action), not a plain CDK-deployed ExtendedS3 destination.

Fix: the Firehose delivery/buffer-flush path for an S3 (ExtendedS3) destination — the component that takes records accepted by PutRecord/PutRecordBatch and writes the buffered, compressed object into the configured destination bucket and prefix.

Traces: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys (check line 113 -> _assert_delivery_stream_lands_in_bucket, line 388).

## Evidence
Expected: after PutRecord(DeliveryStreamName=<estate stream>, Record={Data: '{"marker":"<marker>"}\n'}) on an ACTIVE delivery stream with an S3 destination and GZIP compression, at least one NEW object appears under the destination bucket within the buffering interval, and gzip.decompress(GetObject(body)) contains the marker. Variable parts: the stream name, bucket name and marker come from the stack outputs and the run; the fixed requirement is that a put record is delivered as a GZIP object in the destination bucket.
Actual: AssertionError: no GZIP object in 'sim2real-est-<id>-firehose-dest-<account>' carried the record 'record-<id>' put to 'sim2real-est-<id>-delivery' (0 new objects read). PutRecord itself returned 200 with a RecordId; zero objects were created in the destination bucket for the entire poll budget.

## Steps to Reproduce
1. Deploy the nine-stack CDK estate (its Monitoring stack creates a Firehose delivery stream with an S3 destination, GZIP compression, and a CloudWatch metric stream pointed at it).
2. DescribeDeliveryStream(<stream>) -> DeliveryStreamStatus=ACTIVE; GetMetricStream(<name>).FirehoseArn ends with :deliverystream/<stream>.
3. ListObjectsV2 on the destination bucket and record the existing key set.
4. PutRecord(DeliveryStreamName=<stream>, Record={"Data": b'{"marker":"record-xxxx"}\n'}) — succeeds, returns a RecordId.
5. Poll ListObjectsV2 on the destination bucket: no new object is ever created, so no GZIP object ever carries the marker.
