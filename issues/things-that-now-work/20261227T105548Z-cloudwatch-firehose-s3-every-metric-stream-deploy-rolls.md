Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-delivers-put-metric-to-s3 cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-include-filter-update-echoed-in-place cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-unlisted-namespace-blocked-until-update
Issue-Key: cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-delivers-put-metric-to-s3|run#16|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-include-filter-update-echoed-in-place|run#14|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudwatch__firehose__s3.deploy-cloudwatch-3-metric-stream-cfn-unlisted-namespace-blocked-until-update|run#13|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch__firehose__s3: every metric-stream deploy rolls back — the template's AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: all three CloudFormation-deployed metric-stream scenarios end ROLLBACK_COMPLETE because the template's AWS::S3::Bucket resource (the Firehose delivery destination) ends CREATE_FAILED: the bucket handler's own S3 CreateBucket is refused 400 AuthorizationHeaderMalformed claiming the caller's region is wrong and us-east-1 is expected, and the rollback DeleteBucket of the bucket it had created is refused identically. Because the stack never reaches CREATE_COMPLETE, none of the three contracts is graded — PutMetricData delivery through the metric stream to S3, the in-place echo of an IncludeFilters update, and the blocked-until-update behaviour for an unlisted namespace.

AWS: CreateStack on Bucket -> role -> AWS::KinesisFirehose::DeliveryStream -> AWS::CloudWatch::MetricStream reaches CREATE_COMPLETE in the caller's own region; S3 CreateBucket in that region with a matching SigV4 credential scope succeeds (200). AWS answers 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'" only on a genuine credential-scope/bucket region mismatch — fixed sentence frame, the two region names its only variable parts (recorded behavior only for the exact wording; the 400/AuthorizationHeaderMalformed pair is the S3 REST contract). Smithy (cloudwatch): GetMetricStream -> {State, IncludeFilters, ExcludeFilters, FirehoseArn, RoleArn, CreationDate, LastUpdateDate}.

Emulator: the Bucket resource is CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region <caller region> is wrong; expecting <us-east-1> ... ; the bucket it created could not be deleted again: AuthorizationHeaderMalformed ..." (HandlerErrorCode: InvalidRequest)', and each stack ends ROLLBACK_COMPLETE.

Why: a Firehose-backed metric stream cannot be deployed at all outside us-east-1 — clients get a rolled-back stack and an authorization-header error about a region they never signed for, and no metric data is ever delivered to S3.

Fix: the AWS::S3::Bucket resource handler's internal S3 client signing region / S3's request-authorization region gate (accept the endpoint's own region for a bucket created in it, and sign the rollback delete with the same scope).

Note: the same refusal is already filed for other service headings (e.g. 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md, 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md); none of them carries these checks' replay keys.

Traces: the three failing checks below.

## Evidence
Expected (AWS): stack status CREATE_COMPLETE, the metric stream running, and the PutMetricData datapoint delivered as a gzipped/JSON object under the s3 prefix.
Actual (emulator): AssertionError: stack 'sim2real-xsvc-ms-...' ended 'ROLLBACK_COMPLETE'; failed resources: [('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ..." (HandlerErrorCode: InvalidRequest)')] — identical for all three checks.

## Steps to Reproduce
1. Against a non-us-east-1 endpoint region, CreateStack with a template containing AWS::S3::Bucket, an IAM role for Firehose, an AWS::KinesisFirehose::DeliveryStream with ExtendedS3DestinationConfiguration (BufferingHints 60 s / 1 MiB), and an AWS::CloudWatch::MetricStream with IncludeFilters.
2. Poll DescribeStacks: the stack ends ROLLBACK_COMPLETE.
3. DescribeStackEvents: the Bucket resource is CREATE_FAILED with the S3 AuthorizationHeaderMalformed 'expecting us-east-1' message.
4. (Never reached) PutMetricData into the streamed namespace and list the destination bucket; update IncludeFilters and re-read GetMetricStream.
