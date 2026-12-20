Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys
Issue-Key: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys|_run_cli#14|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService com.amazonaws.redshiftdata#RedshiftData com.amazonaws.s3#AmazonS3
Issue-Commit: e4a74189e85fc491e71f56e9214a391e6bd102cc

# cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3: the 25-stack CDK compute/data estate cannot deploy — a Custom::CDKBucketDeployment custom resource never delivers a response to its CloudFormation callback

> _Note: this issue was identified against the code base at commit `e4a74189e85fc491e71f56e9214a391e6bd102cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a CloudFormation custom resource backed by a Lambda provider (the CDK `s3deploy.BucketDeployment` construct's `Custom::CDKBucketDeployment`) never delivers a response to its pre-signed CloudFormation callback URL, so the resource never settles, the stack is failed and rolled back, and `cdk deploy --all` exits 1.
Failing check ids: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys.
AWS: recorded behavior only — the custom-resource callback protocol is not described by any Smithy model (smithy_query on CloudFormation exposes CreateStack/CreateChangeSet/ExecuteChangeSet/DescribeStacks only; the ResponseURL contract is an out-of-band HTTP PUT). Recorded AWS behavior: CloudFormation invokes the custom resource's ServiceToken Lambda asynchronously with a Create event carrying a ResponseURL, the provider PUTs a `{"Status":"SUCCESS", ...}` document to that URL, and CloudFormation settles the resource and continues the stack. A `cdk deploy --all` of an app containing a BucketDeployment therefore exits 0 with every stack CREATE_COMPLETE.
Emulator: the SyncBuckets stack fails, reporting for the resource `<stack>/BucketDeployment/CustomResource/Default (Custom::CDKBucketDeployment BucketDeploymentCustomResource...)` the reason — fixed text: "CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<requestId>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version."; the only variable part is the request id, and it is reported twice (once per custom-resource invocation). The stack rolls back and the CLI exits 1 with "DeploymentError: Resource updates failed". Stack-name suffixes, request ids and logical ids in the recorded output are per-run values, not requirements; the requirement is that a custom resource whose provider is invoked settles on the provider's response instead of timing out with no response.
Why: any CloudFormation or CDK application that relies on a custom resource — BucketDeployment, AwsCustomResource, custom_resources.Provider, or any cfn-response handler — cannot be deployed at all. Everything downstream of the deploy in this check (the 25 stacks reaching CREATE_COMPLETE, the seeded tables/stream/warehouse/buckets serving, the cluster and network read-backs, and the whole `cdk destroy --all` phase) is never reached, so a client cannot provision the estate.
Related open issues describe the same family for OTHER service headings and do not cover this check: 20261217T073802Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-reopens-... (two-region storage estate), 20261127T225047Z-cloudformation-lambda-s3-3-net-new-causes-cdk..., 20261117T115047Z-cloudformation-ecr-iam-logs-s3-ssm-sts-2..., 20261108T043811Z-cloudformation-s3-a-lambda-backed-cloudformation-custom-resource-never-completes.md.
Fix: the CloudFormation custom-resource provider path — the asynchronous invoke of the ServiceToken Lambda, the ResponseURL endpoint that must accept the provider's PUT, and the resource's completion/settlement from that response (including the Lambda runtime the bundled CDK provider handler executes on).
Traces: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys.

## Evidence
Behavioral suite replay, service heading cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3: 0/1 (0%), 1 failed.

Expected (AWS): `cdk deploy --all` exits 0; every one of the 25 stacks is CREATE_COMPLETE; the Custom::CDKBucketDeployment resource reaches CREATE_COMPLETE after its provider PUTs SUCCESS to the ResponseURL.

Actual (emulator): AssertionError in the check's `_run_cli`: "`cdk deploy --all` exited 1, expected 0". Output tail:
  `❌  sim2real-cad-<id>-SyncBuckets failed to deploy`
  `‣ DeploymentError: Resource updates failed:`
  `sim2real-cad-<id>-SyncBuckets/BucketDeployment/CustomResource/Default  (Custom::CDKBucketDeployment BucketDeploymentCustomResourceCB7E2133)`
  `CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<requestId>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.` (emitted twice, one per invocation)
The remainder of the output is CDK construct annotations (crossStackReferencesDefaultStrong on the Warehouse stack), which are warnings, not failures. In the quoted reason the sentences are AWS's fixed text; `<requestId>` and the `sim2real-cad-<id>` stack-name suffix are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Bootstrap the CDK toolkit and synthesize the 25-stack compute/data estate app (it contains an s3deploy.BucketDeployment in its SyncBuckets stack).
3. Run `cdk deploy --all --require-approval never --concurrency 10`.
4. Observe the SyncBuckets stack fail on its Custom::CDKBucketDeployment resource with "CloudFormation did not receive a response from your Custom Resource", roll back, and the CLI exit 1.
5. Expected: the provider Lambda is invoked, PUTs its SUCCESS document to the ResponseURL, the resource reaches CREATE_COMPLETE, and `cdk deploy --all` exits 0 with all 25 stacks CREATE_COMPLETE.
6. Or replay the check id in trace_ids.
