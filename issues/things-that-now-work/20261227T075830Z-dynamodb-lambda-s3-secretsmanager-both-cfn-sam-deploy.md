Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations dynamodb__lambda__s3__secretsmanager.deploy-sam-lambda-secret-s3-dynamodb-full-stack
Issue-Key: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: dynamodb__lambda__s3__secretsmanager.deploy-sam-lambda-secret-s3-dynamodb-full-stack|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# dynamodb__lambda__s3__secretsmanager: both CFN/SAM deploy scenarios roll back — a stack carrying an AWS::S3::Bucket never reaches CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite's `### dynamodb__lambda__s3__secretsmanager` heading, grounded in the two failing checks in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: any stack in this heading that declares an AWS::S3::Bucket settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, in both the plain-CloudFormation and the SAM-transform form.
AWS: CreateStack provisions the bucket together with the IAM role, Lambda function, secret and table, and DescribeStacks reports StackStatus 'CREATE_COMPLETE'; for the SAM form the transform expands first and the expanded set then creates in dependency order. Smithy (cloudformation): CreateStack -> StackId; DescribeStacks -> Stack$StackStatus (enum StackStatus, CREATE_COMPLETE). AWS::S3::Bucket's properties are CloudFormation resource properties, not Smithy members, so the provisioning itself is recorded behavior only.
Emulator: both stacks settle at 'ROLLBACK_COMPLETE'. The same emulator build quotes the AWS::S3::Bucket handler's own reason verbatim under a sibling heading — 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)' — the handler's S3 calls are refused by a credential-scope Region gate expecting us-east-1. AWS serves AuthorizationHeaderMalformed (HTTP 400) only when the signed Region differs from the addressed bucket's Region; the two Region names are values and the rest of that sentence is fixed text. Both checks assert only the terminal StackStatus, so re-read DescribeStackEvents' ResourceStatusReason for the bucket row to confirm.
Why: neither scenario reaches the behaviour it grades — an IAM role trusting batchoperations.s3.amazonaws.com being assumed by S3 Batch Operations to tag objects through a Lambda, and a SAM stack whose bucket notification drives a function that writes a secret's value and the bucket name into a table. Both are blocked at resource creation.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region it resolves/signs for when calling S3, or equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint.
Traces (check ids): dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations, dynamodb__lambda__s3__secretsmanager.deploy-sam-lambda-secret-s3-dynamodb-full-stack.

No open issue covers this heading's failures: 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is the no-Properties bucket cause and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md is the Service Catalog template fetch; neither carries these replay keys.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); the `### dynamodb__lambda__s3__secretsmanager` heading scored 32/34 with these two failures.

1. deploy-cfn-role-trusts-s3-service-for-batch-operations [mismatch]: AssertionError: Stack sim2real-xsvc-stk-75af55340cae ended in ROLLBACK_COMPLETE (from _deploy_cfn). Expected: CREATE_COMPLETE, then S3 Batch Operations assuming the stack's role and the Lambda applying object tags.
2. deploy-sam-lambda-secret-s3-dynamodb-full-stack [mismatch]: AssertionError: Stack sim2real-xsvc-stk-badb07d169d0 ended in ROLLBACK_COMPLETE (from _deploy_cfn). Expected: CREATE_COMPLETE, then an upload invoking the function through the bucket notification and the secret's value plus the bucket name landing in the table.

Stack names are per-run values. Corroborating handler reason from the same build (cloudformation__dynamodb__lambda heading): 'Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the two check ids in trace_ids.
2. For each, CreateStack with the check's template and poll DescribeStacks until terminal: AWS reaches CREATE_COMPLETE, the emulator settles at ROLLBACK_COMPLETE.
3. DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row for the AWS::S3::Bucket logical id; its ResourceStatusReason is the S3 refusal the handler relayed.
4. Minimal repro: CreateStack with {"Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} in a non-us-east-1 Region — it must reach CREATE_COMPLETE and the bucket must answer HeadBucket signed for that Region.
