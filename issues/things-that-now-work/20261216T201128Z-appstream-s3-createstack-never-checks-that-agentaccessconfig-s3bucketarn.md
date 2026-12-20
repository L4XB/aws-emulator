Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appstream__s3.stack-agent-bucket-refused-until-policy-grants-list-bucket
Issue-Key: appstream__s3.stack-agent-bucket-refused-until-policy-grants-list-bucket|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.appstream#PhotonAdminProxyService
Issue-Trace-Services: com.amazonaws.appstream#PhotonAdminProxyService com.amazonaws.s3#AmazonS3
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# appstream__s3: CreateStack never checks that AgentAccessConfig.S3BucketArn grants s3:ListBucket to the service, accepting (HTTP 200) a bucket AWS refuses with InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack with agent screenshot uploads enabled accepts an S3 bucket whose bucket policy does not let the AppStream/WorkSpaces Applications service list it.
AWS: Smithy (services/service-com-amazonaws-appstream-photonadminproxyservice/smithy-model/com-amazonaws-appstream-photonadminproxyservice.json): CreateStack.AgentAccessConfig -> AgentAccessConfig{S3BucketArn @pattern ^arn:aws(?:-cn|-iso-b|-iso|-us-gov)?:s3:::[a-z0-9][a-z0-9.\-]{1,61}[a-z0-9]$, documented "The Amazon Resource Name (ARN) of the Amazon S3 bucket where agent screenshots and Replay Session artifacts are stored. Required when ScreenshotsUploadEnabled or ReplaySessionEnabled is true."; ScreenshotsUploadEnabled -> BooleanObject}; CreateStack's modeled errors are ConcurrentModificationException, InvalidAccountStatusException, InvalidParameterCombinationException, InvalidRoleException, LimitExceededException, OperationNotPermittedException, ResourceAlreadyExistsException, ResourceNotFoundException(404) — InvalidParameterValueException is NOT modeled, so the error class is recorded behavior only. At create time AppStream probes the named bucket as the service principal (s3:ListBucket) and refuses when the bucket is not owned by the account or its policy does not grant the service that action: HTTP 400, code InvalidParameterValueException, message "Your AWS account does not own the S3 bucket '<bucket>' or the WorkSpaces Applications service does not have s3:ListBucket permission to access this bucket. For more details, please refer https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html" — everything outside the quoted bucket name is fixed text, and the only variable part is the bucket name taken from the request's AgentAccessConfig.S3BucketArn. The refusal creates nothing: DescribeStacks on the name then refuses HTTP 404 ResourceNotFoundException with "The stack <name> for account <account> does not exist." (fixed text; <name> from the request, <account> from the caller's identity). Once the bucket policy grants s3:ListBucket to Service appstream.amazonaws.com for aws:SourceAccount=<account>, the byte-identical CreateStack succeeds and the stack reads back S3BucketArn and ScreenshotsUploadEnabled=true.
Emulator: the first CreateStack returns HTTP 200 with the full Stack (replay detail: "expected the call to be refused, but it succeeded: {'Stack': {... 'AgentAccessConfig': {'Settings': [{'AgentAction': 'COMPUTER_VISION', 'Permission': 'ENABLED'}], 'S3BucketArn': 'arn:aws:s3:::<bucket>', 'ScreenshotsUploadEnabled': True, ...}}}"), so the bucket ARN is at most pattern-checked and never probed against S3: neither bucket ownership nor the bucket policy's grant to the service is evaluated, and the stack is created and left readable.
Why: a client is told a screenshot-upload stack is ready when the service cannot write to the evidence bucket at all; the misconfiguration only surfaces on real AWS (or at session time, as lost evidence). Negative tests, guardrails and bootstrap scripts that rely on the refusal to detect a missing bucket policy pass here while the policy is absent, and the stack AWS never created is left behind in DescribeStacks for the next reconcile.
Fix: CreateStack's AgentAccessConfig validation in services/service-com-amazonaws-appstream-photonadminproxyservice — when ScreenshotsUploadEnabled (or ReplaySessionEnabled) is true, probe the bucket named by S3BucketArn as the service principal (s3:ListBucket, account-owned) BEFORE any state is written, and refuse with HTTP 400 InvalidParameterValueException and AWS's sentence with the request's bucket name interpolated, leaving nothing readable via DescribeStacks. The same probe belongs on the UpdateStack path.
Traces: appstream__s3.stack-agent-bucket-refused-until-policy-grants-list-bucket.

Related but not covering: open issue 20261102T120557Z-appstream-ec2-7-net-new-appstream-root-causes.md records the same missing-validation pattern on CreateStack/UpdateStack for AccessEndpoints; it says nothing about AgentAccessConfig or the S3 bucket probe.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the booted emulator; per-service rate appstream__s3 1/2 (50%), 1 failed.

appstream__s3.stack-agent-bucket-refused-until-policy-grants-list-bucket [mismatch]:
  setup: s3 CreateBucket(<bucket>) (+ CreateBucketConfiguration.LocationConstraint outside us-east-1) and PutBucketTagging; NO bucket policy at all.
  call: appstream CreateStack(Name=<new>, AgentAccessConfig={Settings:[{AgentAction:'COMPUTER_VISION',Permission:'ENABLED'}], ScreenResolution:'W_1280xH_720', ScreenImageFormat:'JPEG', ScreenshotsUploadEnabled:true, S3BucketArn:'arn:aws:s3:::<bucket>'}, Tags={...})
  expected: HTTP 400 ('InvalidParameterValueException', "Your AWS account does not own the S3 bucket '<bucket>' or the WorkSpaces Applications service does not have s3:ListBucket permission to access this bucket. For more details, please refer https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html"), followed by DescribeStacks(Names=[<name>]) refusing ('ResourceNotFoundException', "The stack <name> for account <account> does not exist.")
  got:      HTTP 200 — AssertionError: expected the call to be refused, but it succeeded: {'Stack': {'Arn': 'arn:aws:appstream:<region>:<account>:stack/<name>', 'Name': '<name>', 'CreatedTime': <ts>, 'StackErrors': [], 'UserSettings': [...], 'ApplicationSettings': {'Enabled': False}, 'StreamingExperienceSettings': {'PreferredProtocol': 'TCP'}, 'AgentAccessConfig': {'Settings': [{'AgentAction': 'COMPUTER_VISION', 'Permission': 'ENABLED'}], 'S3BucketArn': 'arn:aws:s3:::<bucket>', 'ScreenshotsUploadEnabled': True, 'ScreenResolution': 'W_1280xH_720', 'ScreenImageFormat': 'JPEG'}}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  (the check then goes on to PutBucketPolicy granting s3:ListBucket to Service appstream.amazonaws.com with Condition aws:SourceAccount=<account> and expects the identical CreateStack to succeed — that positive leg was never reached because the first call already succeeded.)

Smithy evidence: AgentAccessConfig.S3BucketArn @pattern ^arn:aws(?:-cn|-iso-b|-iso|-us-gov)?:s3:::[a-z0-9][a-z0-9.\-]{1,61}[a-z0-9]$, doc "Required when ScreenshotsUploadEnabled or ReplaySessionEnabled is true"; AgentAccessConfig.Settings required @length min 1; ScreenResolution/ScreenImageFormat required enums. CreateStack's modeled error list does not include InvalidParameterValueException, so that code and its sentence are grounded in the recording.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and replay appstream__s3.stack-agent-bucket-refused-until-policy-grants-list-bucket.
3. s3 CreateBucket(Bucket=<bucket>) (with CreateBucketConfiguration.LocationConstraint=<region> outside us-east-1) and PutBucketTagging; do NOT put any bucket policy.
4. Call appstream CreateStack(Name=<new>, AgentAccessConfig={Settings:[{AgentAction:COMPUTER_VISION,Permission:ENABLED}], ScreenResolution:W_1280xH_720, ScreenImageFormat:JPEG, ScreenshotsUploadEnabled:true, S3BucketArn:arn:aws:s3:::<bucket>}).
5. Observe HTTP 200 with a fully created stack instead of HTTP 400 InvalidParameterValueException with the "Your AWS account does not own the S3 bucket '<bucket>' or the WorkSpaces Applications service does not have s3:ListBucket permission..." sentence.
6. Call DescribeStacks(Names=[<name>]): on AWS this refuses ResourceNotFoundException "The stack <name> for account <account> does not exist."; here the stack AWS never created is readable.
7. s3 PutBucketPolicy granting s3:ListBucket on arn:aws:s3:::<bucket> to Principal {Service: appstream.amazonaws.com} with Condition StringEquals aws:SourceAccount=<account>, then re-issue the identical CreateStack — on AWS this is the call that first succeeds, and DescribeStacks then reports S3BucketArn=arn:aws:s3:::<bucket> and ScreenshotsUploadEnabled=true.
