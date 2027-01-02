Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found cloudformation__cloudfront__s3.deploy-cloudfront-truststore-invalid-ca-bundle-rejected cloudformation__cloudfront__s3.deploy-cloudfront-truststore-round-trip-and-delete cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected cloudformation__cloudfront__s3.deploy-distribution-with-oac-response-headers-policy-and-viewer-function-serves-bucket-object
Issue-Key: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found|_expect#15|AssertionError|raise AssertionError(
Issue-Key: cloudformation__cloudfront__s3.deploy-cloudfront-truststore-invalid-ca-bundle-rejected|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"bucket stack ended {status!r}"
Issue-Key: cloudformation__cloudfront__s3.deploy-cloudfront-truststore-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", f"bucket stack ended {status!r}"
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected|run#12|AssertionError|assert is_subsequence([("Bucket", "CREATE_COMPLETE"), ("Bucket", "DELETE_COMPLETE")], rows), (
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-with-oac-response-headers-policy-and-viewer-function-serves-bucket-object|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__cloudfront__s3: every stack carrying an AWS::S3::Bucket ends ROLLBACK_COMPLETE — the bucket's create is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ("expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: every CreateStack in this group whose template declares an AWS::S3::Bucket fails that resource (ResourceStatus CREATE_FAILED) and rolls the stack back, so no CloudFront distribution, truststore, OAC or response-headers-policy deployed beside it is ever reachable. Failing check ids: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found, cloudformation__cloudfront__s3.deploy-cloudfront-truststore-invalid-ca-bundle-rejected, cloudformation__cloudfront__s3.deploy-cloudfront-truststore-round-trip-and-delete, cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected, cloudformation__cloudfront__s3.deploy-distribution-with-oac-response-headers-policy-and-viewer-function-serves-bucket-object.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own Region (CreateBucketConfiguration.LocationConstraint = that Region outside us-east-1); the resource reaches CREATE_COMPLETE, Ref resolves to the bucket name and Fn::GetAtt resolves DomainName/RegionalDomainName, and the stack reaches StackStatus CREATE_COMPLETE. Where the template is deliberately invalid — a distribution origin built from a bucket ATTRIBUTE the bucket does not declare — the bucket itself still reaches CREATE_COMPLETE and is only removed again by the rollback, so its decisive rows are ['CREATE_COMPLETE', 'DELETE_COMPLETE']. Smithy (com.amazonaws.cloudformation): ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED/DELETE_COMPLETE; Smithy (com.amazonaws.s3#CreateBucket) models only BucketAlreadyExists and BucketAlreadyOwnedByYou — AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose Region does not match the addressed endpoint and is never a correct answer to a CreateBucket addressed to and signed for the caller's own Region. Recorded behavior: the same checks' direct s3 calls, signed for the request Region, ARE accepted by this emulator.

Emulator: the bucket resource ends CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two Region names are values (the Region signed for and the Region the emulator expects — us-west-2 and us-east-1 in this run) and ids, token, attempt count and generated names are per-run values. The invalid-attribute check consequently sees the bucket's rows as [('Bucket','CREATE_FAILED'), ('Bucket','DELETE_COMPLETE')] instead of created-then-removed, so even the negative case fails for the wrong reason. Hypothesis (stated by neither the model nor the recording): CloudFormation's in-process S3 client signs for the stack's Region while the S3 front-end's credential-scope gate fixes the expected Region at us-east-1 for internally originated calls.

Why: nothing in this group can be deployed outside us-east-1 — not the in-place root-object update, not the mTLS truststore round-trip, not its invalid-CA-bundle refusal, and not the OAC + response-headers-policy + viewer-function serving path. The client gets ROLLBACK_COMPLETE with every resource torn down, and the negative checks report a failure attributed to the bucket rather than to the property error under test, which points a reader at the wrong remedy.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the Region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a regional bucket. Open issues reporting the same Region gate behind other front doors, which do NOT carry these replay keys: 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T082950Z-cloudformation-s3-sts-the-aws-s3-bucketpolicy-lifecycle.md. The three already-owned failures under this heading (20261209T095855Z..., 20261217T035410Z...) are separate causes.

Traces: the five failing check ids above.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: service heading `cloudformation__cloudfront__s3` scored 0/8 (0%), 8 failed; the five failures here are the ones not already owned by an open issue.

Expected (AWS): the bucket resource CREATE_COMPLETE and StackStatus CREATE_COMPLETE (or, for the invalid-attribute negative, the bucket rows ['CREATE_COMPLETE', 'DELETE_COMPLETE'] with the DISTRIBUTION carrying the failure).

Actual (emulator):
- cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found: AssertionError: stack ended 'ROLLBACK_COMPLETE' (None), expected 'CREATE_COMPLETE'; failed events: [('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)')]
- deploy-cloudfront-truststore-invalid-ca-bundle-rejected: AssertionError: bucket stack ended 'ROLLBACK_COMPLETE'
- deploy-cloudfront-truststore-round-trip-and-delete: AssertionError: bucket stack ended 'ROLLBACK_COMPLETE'
- deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected: AssertionError: Bucket rows [('Bucket', 'CREATE_FAILED'), ('Bucket', 'DELETE_COMPLETE')], expected it created then removed
- deploy-distribution-with-oac-response-headers-policy-and-viewer-function-serves-bucket-object: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Origin', 'CREATE_FAILED'), ('Caching', 'CREATE_COMPLETE'), ('Gate', 'CREATE_COMPLETE'), ('Headers', 'CREATE_COMPLETE'), ('Oac', 'CREATE_COMPLETE'), ('Origin', 'DELETE_COMPLETE'), ... ('<stack>', 'ROLLBACK_COMPLETE')] — every CloudFront resource created cleanly; only the bucket failed.

The Region pair, request ids, tokens and generated names are this run's values; the requirement is that CreateBucket succeeds for a bucket in the request's Region.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 Region and replay simparity-behavioral-aws-v1, re-running the five check ids in trace_ids.
2. Or directly: CreateStack with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}} alone, or beside an AWS::CloudFront::OriginAccessControl / ResponseHeadersPolicy / Function / Distribution.
3. Poll DescribeStacks until terminal and read DescribeStackEvents: observe the bucket logical id CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'" and the stack ROLLBACK_COMPLETE, while every CloudFront resource in the same stack reaches CREATE_COMPLETE.
4. Requirement: the bucket resource and the stack reach CREATE_COMPLETE; a template whose distribution origin names a bucket attribute the bucket does not declare must fail on the DISTRIBUTION with the bucket rows reading CREATE_COMPLETE then DELETE_COMPLETE.
