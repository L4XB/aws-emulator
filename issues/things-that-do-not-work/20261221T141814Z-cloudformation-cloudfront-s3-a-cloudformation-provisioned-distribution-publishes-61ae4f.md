Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found
Issue-Key: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found|run#27|PublishedUrlRejected|direct = f"{ctx.endpoint_url(out['BucketDomainName']).rstrip('/')}/{_FIRST_KEY}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 1c46abe8b5e7665246ff62945c7dfa98bd88c037

# cloudformation__cloudfront__s3: a CloudFormation-provisioned distribution publishes its DomainName as the S3 origin's <bucket>.s3.<region>.amazonaws.com host, which the emulator does not serve

> _Note: this issue was identified against the code base at commit `1c46abe8b5e7665246ff62945c7dfa98bd88c037`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistribution

## Description
Cause 1 of 1: the edge address an AWS::CloudFront::Distribution publishes is the S3 origin's AWS-owned bucket host, not an address the emulator is reached on.

Failing check id: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found

AWS: Smithy (cloudfront) Distribution.DomainName is documented as "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net." — i.e. a host of the distribution itself, minted by the service, one per distribution, and distinct from every origin's DomainName. AWS::CloudFront::Distribution's Fn::GetAtt DomainName returns that same value, and GetDistribution's Distribution.DomainName must agree with it. A viewer GET of https://<that domain>/ is answered by the distribution with the bytes of the object named by DefaultRootObject, fetched from the configured origin. The origin's own host — for an S3 origin, Fn::GetAtt Bucket.RegionalDomainName, of the form <bucket>.s3.<region>.amazonaws.com — is a *different* host: when the bucket policy grants only the distribution's origin access control, an unsigned GET straight at that origin host is refused 403 with error code AccessDenied, which is precisely what the check asserts separately. The two hosts are therefore never the same value in AWS.

Emulator: the stack's DomainName output (Fn::GetAtt Distribution.DomainName) is the S3 origin's bucket host. Replay was handed `https://<bucket>.s3.<region>.amazonaws.com` where it expected the distribution's edge address, and refused it with: "endpoint_url was given https://sim2real-cfncfd-stack-7038dd1df1e9-bucket-a8b193864a98.s3.us-west-2.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42677/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". In that sentence only the fixed text is a requirement; the bucket name, the region, the loopback address and the port 42677 are per-run values of this environment and are not part of it. The refusal is reached only after the check has already asserted that CloudFront's own GetDistribution reports Distribution.DomainName equal to that same stack output and that the one origin's DomainName is the bucket's regional domain name, so the emulator is publishing one and the same AWS-owned S3 host as both the origin address and the distribution's edge address.

Why: a client that follows the documented contract — read DomainName from the stack output or from GetDistribution, then fetch https://<DomainName>/ — is sent to an address outside the emulator entirely. It either leaves the emulator for real AWS or fails to resolve, so nothing served through the distribution (DefaultRootObject, cache behaviour, the OAC-gated origin fetch, the post-update change of root object, and the not-found after the stack is deleted) can be observed. It also collapses the distinction AWS draws between the edge host (which answers 200 for the root object) and the origin host (which answers 403 AccessDenied unsigned), so a client cannot tell the two apart at all.

Fix: the AWS::CloudFront::Distribution resource provider's DomainName attribute resolution, and the CloudFront distribution create/read path that mints and serializes Distribution.DomainName, must publish a host the emulator actually serves for that distribution (its own host and port, or a per-distribution listener), consistently in Fn::GetAtt, the stack Output and GetDistribution — never a copy of an origin's DomainName. The edge listener for that address must then serve the distribution's behaviour over the configured origin.

Related, not covering this: open issue 20261125T173623Z-cloudformation-cloudfront-s3-a-cloudformation-provisioned-distribution-publishes.md reports the same attribute published as an unserved <id>.cloudfront.net host, and 20261214T004411Z-cloudfront-malformed-resource-id-paths-answer-invalidaction-with.md reports CopyDistribution publishing a host:port DomainName; neither describes DomainName being the S3 origin's bucket host, which is what this replay shows.

Traces: cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found (replay refusal raised from context.py endpoint_route -> _published_target; the check reads the value from the stack Output built by {"Fn::GetAtt": ["Distribution", "DomainName"]}).

## Evidence
Expected (AWS): Fn::GetAtt Distribution.DomainName and GetDistribution's Distribution.DomainName are the distribution's own CloudFront domain (modelled example d111111abcdef8.cloudfront.net; for an emulator, an address the emulator serves), distinct from the origin's DomainName. A GET of https://<DomainName>/ returns the DefaultRootObject's body with status 200; an unsigned GET of https://<bucket>.s3.<region>.amazonaws.com/<key> is refused 403 AccessDenied because the bucket grants only the distribution's OAC.

Actual (emulator): DomainName is the origin's bucket host. The replay refused the published address with:
simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-cfncfd-stack-7038dd1df1e9-bucket-a8b193864a98.s3.us-west-2.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42677/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
The check reaches that line only after asserting GetDistribution reports the same value as Distribution.DomainName, so the divergence is in the published value, not in the check's use of it. Bucket name, region, loopback address and port are per-run values.

## Steps to Reproduce
1. Create a stack containing an AWS::S3::Bucket, an AWS::CloudFront::OriginAccessControl, a bucket policy granting only that distribution, and an AWS::CloudFront::Distribution whose single origin has DomainName: {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]}, OriginAccessControlId: {"Fn::GetAtt": ["Oac", "Id"]}, DefaultRootObject set, and Outputs DomainName: {"Fn::GetAtt": ["Distribution", "DomainName"]} and BucketDomainName: {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]}.
2. Wait for CREATE_COMPLETE and read the stack Outputs.
3. Compare the DomainName output with the BucketDomainName output: they are the same host, and DomainName is <bucket>.s3.<region>.amazonaws.com instead of a host the emulator serves.
4. Call cloudfront GetDistribution with the distribution's physical id and read Distribution.DomainName: it reports the same bucket host.
5. Attempt an HTTP GET of https://<DomainName>/ : the address is not one the emulator serves, so the distribution's root object is never served and every subsequent edge assertion (in-place update to a new DefaultRootObject, then not-found after stack delete) is unreachable.
6. Re-replay the behavioral check cloudformation__cloudfront__s3.cfn-cloudfront-distribution-in-place-update-serves-new-root-object-then-not-found to confirm.
