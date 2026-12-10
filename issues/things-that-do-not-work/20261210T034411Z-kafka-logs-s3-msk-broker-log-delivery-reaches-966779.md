Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
Issue-Key: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty|_poll#1|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kafka#Kafka com.amazonaws.s3#AmazonS3
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# kafka__logs__s3: MSK broker-log delivery reaches no verdict again — the provisioned-cluster bring-up consumes the whole per-check budget before either LoggingInfo destination is read

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: a provisioned MSK cluster created with LoggingInfo.BrokerLogs naming a CloudWatch Logs group and an S3 bucket+prefix (Firehose explicitly disabled) never gets far enough for any of its four graded contracts to be observed — the whole per-check budget is spent in bring-up and the replay ends on a bare timeout.

AWS: the configuration surface is modeled. Smithy (com-amazonaws-kafka-kafka): CreateCluster POST /v1/clusters takes required brokerNodeGroupInfo, clusterName (@length 1..64), kafkaVersion (@length 1..128), numberOfBrokerNodes (@range 1..15) plus optional loggingInfo (LoggingInfo), encryptionInfo, clientAuthentication and tags, and answers 200 with clusterArn/clusterName/state (ClusterState enum); DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} answers 200 with clusterInfo (Cluster), which carries Provisioned.LoggingInfo.BrokerLogs back verbatim; GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers answers 200 with bootstrapBrokerString for a PLAINTEXT listener. The DELIVERY behaviour itself is recorded behavior only (MSK broker-log vended-log delivery, docs msk/latest/developerguide/msk-logging.html): the recording shows the cluster going CREATING -> ACTIVE, GetBootstrapBrokers publishing a PLAINTEXT bootstrap string whose hosts accept TCP on 9092 from inside the cluster's own VPC and then answer a hand-framed ApiVersions request with error_code 0 advertising api keys 0/3/19/32, and — once a topic has been created and records produced — Apache Kafka broker log lines (a log4j level token AND an org.apache.kafka/kafka. logger name) appearing both via logs FilterLogEvents on the WIRED log group and as non-empty gzip objects under the configured S3 prefix, while a second log group of exactly the same age that LoggingInfo does not name stays empty.
Emulator: the check reaches no verdict at all. The suite's only detail is `Error: Check timed out after 60.0s`. None of the check's own bounded waits had completed (cluster ACTIVE, bootstrap publication up to 300 s, TCP/Kafka data-plane acceptance up to 900 s, first wired log event up to 900 s), so the DescribeClusterV2 BrokerLogs echo, the CloudWatch Logs delivery, the S3 object delivery and the unwired-group-stays-empty contract are all unmeasured. Hypothesis: the CreateCluster -> ACTIVE -> GetBootstrapBrokers -> serving-PLAINTEXT-broker bring-up chain does not settle inside a client-sized budget, the same shape as the already-open kafka bring-up issues; the replay cannot say which link stalls.
Why: a client that wires MSK broker logs to CloudWatch Logs and S3 gets neither the LoggingInfo echo it reads back nor a single log line, and cannot distinguish 'not delivered yet' from 'never delivered' — every MSK observability/audit workflow stalls silently instead of failing, and any poll written against ACTIVE plus a serving bootstrap endpoint hangs.
Fix: the kafka provisioned-cluster lifecycle (the CreateCluster handler and the cluster state it advances to ACTIVE, and GetBootstrapBrokers' endpoint-readiness) together with the broker-log delivery behind LoggingInfo.BrokerLogs, which must publish Apache-Kafka-formatted lines into the wired CloudWatch Logs group and non-empty gzip objects under the S3 prefix while leaving an unwired group empty.
Traces: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty. Open issues that describe the same cause but which this replay does NOT report as owning the check's current replay key, named here so they can be de-duplicated rather than re-discovered: 20261202T023459Z-kafka-logs-s3-msk-broker-log-delivery-still-bd4f88.md, 20261201T135845Z-kafka-logs-s3-msk-broker-log-delivery-reaches.md, 20261120T141649Z-kafka-logs-s3-the-msk-broker-log-delivery-3d9d0a.md and 20261118T131546Z-kafka-logs-s3-the-msk-broker-log-delivery--r2.md. No status/error-code divergence is asserted here: the emulator never produced a response to compare, so only the stall is reported.

## Evidence
Replay output (simparity-behavioral-aws-v1), section `### kafka__logs__s3` — 0/1 (0%), 1 failed:

  #### [mismatch] kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
  Error: Check timed out after 60.0s

Expected (AWS): after CreateCluster with LoggingInfo.BrokerLogs = {CloudWatchLogs:{Enabled:true,LogGroup:<wired-group>}, S3:{Enabled:true,Bucket:<bucket>,Prefix:<prefix>}, Firehose:{Enabled:false}} —
  1. DescribeClusterV2 echoes Provisioned.LoggingInfo.BrokerLogs with CloudWatchLogs.LogGroup == <wired-group>, CloudWatchLogs.Enabled == true, S3.Bucket == <bucket>, S3.Prefix == <prefix>, Firehose.Enabled == false, and State == ACTIVE;
  2. GetBootstrapBrokers publishes a non-empty BootstrapBrokerString whose every entry is <well-formed-host>:<port>;
  3. that endpoint accepts TCP on 9092 from inside the cluster's VPC and answers a hand-framed ApiVersions with error_code 0, advertising api keys 0, 3, 19 and 32;
  4. logs FilterLogEvents on <wired-group> returns events containing an Apache Kafka broker log line, non-empty gzip objects appear under s3://<bucket>/<prefix>, and <unwired-group> holds no events.

Actual (emulator): none of 1-4 is ever reached. The run is killed by the harness ceiling with no response recorded for any of the graded calls, so there is no status, error code or message to quote — the divergence is that the sequence never terminates. (Cluster name, bucket name, log-group names, broker hosts, ports and the measured latency are per-run values and are not part of the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout; kafka, logs and s3 are all bootstrapped and serving.
2. Stand up the in-VPC executor: a VPC with two subnets in distinct AZs, a self-referencing security group admitting tcp/9092 among its own members, and a Lambda function with VpcConfig on those subnets; confirm the function really executes inside the VPC.
3. logs CreateLogGroup twice (one 'wired', one left out of LoggingInfo); s3 CreateBucket for the log destination.
4. kafka CreateCluster: provisioned, NumberOfBrokerNodes=2 (one per client subnet), InstanceType kafka.t3.small, KafkaVersion 3.9.x, EncryptionInfo.EncryptionInTransit.ClientBroker=PLAINTEXT, ClientAuthentication.Unauthenticated.Enabled=true, and LoggingInfo.BrokerLogs = {CloudWatchLogs:{Enabled:true,LogGroup:<wired>}, S3:{Enabled:true,Bucket:<bucket>,Prefix:<prefix>}, Firehose:{Enabled:false}}.
5. Poll DescribeClusterV2 until State is terminal and assert the BrokerLogs echo; then GetBootstrapBrokers and poll for a non-empty BootstrapBrokerString.
6. From the in-VPC Lambda, connect to each bootstrap endpoint on 9092 and send a hand-framed ApiVersions request; then CreateTopics and produce 20 records.
7. Read logs FilterLogEvents on <wired> for a Kafka broker log line, list s3://<bucket>/<prefix> for a non-empty object and decode it, and confirm <unwired> holds no events.
8. Observe that steps 5-7 are never reached: the run is terminated by the harness budget with bring-up still pending.
9. Equivalently: re-replay check kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty.
