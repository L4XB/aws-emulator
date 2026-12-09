Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__s3.deploy-disabled-distribution-domain-name-and-id-outputs-equal-getdistribution cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected
Issue-Key: cloudformation__cloudfront__s3.deploy-disabled-distribution-domain-name-and-id-outputs-equal-getdistribution|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected|run#14|AssertionError|assert dist_rows == [("Distribution", "CREATE_FAILED"), ("Distribution", "DELETE_COMPLETE")], (
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# cloudformation__cloudfront__s3: 2 net-new causes — a stack with a disabled AWS::CloudFront::Distribution rolls back on CREATE_FAILED, and rollback of a resource that failed before creation emits no DELETE_COMPLETE event

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes, bundled because they share the service heading cloudformation__cloudfront__s3. A fixer must close both before submitting.

Cause 1 of 2: a stack declaring an AWS::CloudFront::Distribution with DistributionConfig.Enabled=false and an S3 origin cannot be created — the Distribution resource ends CREATE_FAILED and the stack rolls back. Failing check: cloudformation__cloudfront__s3.deploy-disabled-distribution-domain-name-and-id-outputs-equal-getdistribution.
AWS:      recorded behavior only (CloudFormation resource types are not Smithy shapes; the wire operations are CreateStack, DescribeStackEvents and DescribeStacks). On AWS the stack reaches CREATE_COMPLETE: a distribution created with Enabled=false is a legal distribution, and its Fn::GetAtt DomainName and Id become stack outputs that equal what CloudFront GetDistribution returns for it, with DistributionConfig.Enabled=false and the Comment the template set. The template that is refused here is a minimal one: a private AWS::S3::Bucket, and a Distribution whose single origin has S3OriginConfig with an empty OriginAccessIdentity and DomainName = Fn::GetAtt [Bucket, RegionalDomainName], PriceClass PriceClass_100 and a DefaultCacheBehavior naming that origin.
Emulator: the stack ends ROLLBACK_COMPLETE; the decisive event rows are [('Bucket','CREATE_COMPLETE'), ('Distribution','CREATE_FAILED'), ('Distribution','DELETE_COMPLETE'), ('Bucket','DELETE_COMPLETE'), ('<stack>','ROLLBACK_COMPLETE')]. The bucket is created fine, so the failure is in the AWS::CloudFront::Distribution resource itself. The replay output does not carry the ResourceStatusReason, so the precise refusal inside the resource handler must be read from DescribeStackEvents when reproducing.
Why:      no CloudFormation-managed CloudFront distribution of this ordinary shape can be deployed; every stack that contains one is rolled back, and the stack outputs built from the distribution's DomainName/Id attributes never exist.
Fix:      the CloudFormation resource handler for AWS::CloudFront::Distribution (its create path, including the DistributionConfig it passes to CloudFront CreateDistribution and the resolution of an origin DomainName that comes from Fn::GetAtt on a bucket) and the attributes it must expose for Fn::GetAtt DomainName and Id.
Related, NOT covering: open issue 20261118T131652Z-cloudformation-cloudfront-s3-an-aws-s3-bucket-s.md is about the HOST published by Fn::GetAtt [Bucket, RegionalDomainName] not being served; here the stack never reaches CREATE_COMPLETE at all, and the replay did not report this check as OWNED.

Cause 2 of 2: when a resource's CREATE fails before the underlying resource was ever created, the rollback emits no DELETE_COMPLETE event for it. Failing check: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected.
AWS:      recorded behavior only (stack events are read with DescribeStackEvents). On AWS, a stack whose Distribution origin reads Fn::GetAtt [Bucket, 'RegionalDomain'] — an attribute AWS::S3::Bucket does not declare — ends ROLLBACK_COMPLETE, and the Distribution's decisive event rows are exactly [('Distribution','CREATE_FAILED'), ('Distribution','DELETE_COMPLETE')]: the rollback reports the failed resource as deleted even though nothing was ever created for it. The Bucket's rows are ('Bucket','CREATE_COMPLETE') then ('Bucket','DELETE_COMPLETE'), and no distribution carrying the stack's Comment exists afterwards.
Emulator: the stack correctly ends ROLLBACK_COMPLETE and the Bucket rows are right, but the Distribution rows are only [('Distribution','CREATE_FAILED')] — the DELETE_COMPLETE row for the failed resource is missing. (The sibling check in Cause 1 shows the emulator DOES emit that row when the resource handler itself failed, so the omission is specific to a failure raised before the resource was attempted.)
Why:      a client that watches DescribeStackEvents to decide when every resource of a rolled-back stack has been cleaned up never sees the terminal row for the resource that failed, so rollback looks incomplete and event-driven deployment tooling waits for or reports on a resource that will never report again.
Fix:      the CloudFormation rollback/event-emission path: a resource whose CREATE failed must still get a DELETE_COMPLETE resource event during ROLLBACK, including when the failure came from template/attribute resolution rather than from the resource handler.

Traces:   cloudformation__cloudfront__s3.deploy-disabled-distribution-domain-name-and-id-outputs-equal-getdistribution (Cause 1), cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected (Cause 2).

## Evidence
Both checks, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — CloudFormation served the stack calls).

Cause 1, actual (emulator):
  File "check_cloudformation__cloudfront__s3_deploy_disabled_distribution_domain_name_and_id_outputs_equal_getdistribution.py", line 231, in run
    assert status == "CREATE_COMPLETE", ...
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_COMPLETE'), ('Distribution', 'CREATE_FAILED'), ('Distribution', 'DELETE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('sim2real-cfndist-<id>', 'ROLLBACK_COMPLETE')]
  Template (abridged): Bucket = AWS::S3::Bucket with BucketName and a fully-blocking PublicAccessBlockConfiguration; Distribution = AWS::CloudFront::Distribution with DistributionConfig {Enabled: false, Comment: <stack name>, PriceClass: 'PriceClass_100', Origins: [{Id: 'own-bucket', DomainName: {Fn::GetAtt: ['Bucket','RegionalDomainName']}, S3OriginConfig: {OriginAccessIdentity: ''}}], DefaultCacheBehavior: {TargetOriginId: 'own-bucket', ViewerProtocolPolicy: 'redirect-to-https', ForwardedValues: {QueryString: false}}}; Outputs DomainName/Id = Fn::GetAtt on the Distribution, OriginDomain = Fn::GetAtt [Bucket,'RegionalDomainName'].
  Expected (AWS): status CREATE_COMPLETE; the output Id appears in ListDistributions; GetDistribution(Id) returns the same Id and DomainName as the outputs, with DistributionConfig Enabled=false and Comment equal to the stack name, and Origins == [('own-bucket', <the bucket's RegionalDomainName>)]. Stack/bucket names and the distribution id are per-run values.

Cause 2, actual (emulator):
  File "check_cloudformation__cloudfront__s3_deploy_distribution_origin_from_a_bucket_attribute_the_bucket_does_not_declare_rejected.py", line 246, in run
    assert dist_rows == [("Distribution", "CREATE_FAILED"), ("Distribution", "DELETE_COMPLETE")], ...
  AssertionError: Distribution rows [('Distribution', 'CREATE_FAILED')], expected it to fail before it was ever created
  The stack status (ROLLBACK_COMPLETE) and the Bucket rows (CREATE_COMPLETE then DELETE_COMPLETE) already matched; only the Distribution's DELETE_COMPLETE event is missing. The template is the same shape as Cause 1's with the origin DomainName read as Fn::GetAtt [Bucket, 'RegionalDomain'] (an attribute that does not exist), and the twin stack reading 'RegionalDomainName' is expected to deploy.
  Expected (AWS): the Distribution's decisive rows are exactly CREATE_FAILED followed by DELETE_COMPLETE.

## Steps to Reproduce
Cause 1:
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. CreateStack with a template containing a private AWS::S3::Bucket and an AWS::CloudFront::Distribution whose DistributionConfig has Enabled=false, PriceClass 'PriceClass_100', one origin with S3OriginConfig {OriginAccessIdentity: ''} and DomainName = Fn::GetAtt [Bucket,'RegionalDomainName'], and a DefaultCacheBehavior naming that origin; export Fn::GetAtt Distribution.DomainName and .Id as outputs.
3. Wait for a terminal stack status and read DescribeStackEvents.
4. Observe ROLLBACK_COMPLETE with ('Distribution','CREATE_FAILED'); read that event's ResourceStatusReason to see why the resource handler refused.
5. Expected: CREATE_COMPLETE, and the outputs equal CloudFront GetDistribution's Id/DomainName with Enabled=false.
Cause 2:
6. CreateStack with the same template but the origin DomainName read as Fn::GetAtt [Bucket,'RegionalDomain'] (an attribute AWS::S3::Bucket does not declare).
7. Wait for the terminal status (ROLLBACK_COMPLETE) and list the Distribution's resource events.
8. Observe only ('Distribution','CREATE_FAILED'); expected ('Distribution','CREATE_FAILED') followed by ('Distribution','DELETE_COMPLETE').
9. Re-replay both listed checks to confirm the fix.
