Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-bundle-readable-by-role-then-removed acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected
Issue-Key: acm__cloudformation__ec2__iam__s3|GetObject|NoSuchBucket
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 2034a89ce4b43c998c74047df9199249ea3f3520

# EC2 enclave-certificate association names an S3 bucket and object key that were never created, so the role can never read the certificate bundle

> _Note: this issue was identified against the code base at commit `2034a89ce4b43c998c74047df9199249ea3f3520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateEnclaveCertificateIamRole

## Description
One root cause; it must be closed before submitting.

Cause 1 of 1: AssociateEnclaveCertificateIamRole (reached directly and through the CloudFormation resource AWS::EC2::EnclaveCertificateIamRoleAssociation) reports a CertificateS3BucketName / CertificateS3ObjectKey pair, but neither the bucket nor the bundle object is ever created in S3, so every read of the association's bundle is refused.

AWS: ec2:AssociateEnclaveCertificateIamRole uploads the certificate, the certificate chain and the encrypted private key to an S3 bucket owned by the caller's account and returns where it put them. Smithy com-amazonaws-ec2-amazonec2: AssociateEnclaveCertificateIamRole(CertificateArn @required, RoleArn @required, DryRun) -> AssociateEnclaveCertificateIamRoleResult{CertificateS3BucketName, CertificateS3ObjectKey, EncryptionKmsKeyId}; CertificateS3BucketName is documented as "The name of the Amazon S3 bucket to which the certificate was uploaded" and CertificateS3ObjectKey as "The Amazon S3 object key where the certificate, certificate chain, and encrypted private key bundle are stored. The object key is formatted as follows: role_arn/certificate_arn". GetAssociatedEnclaveCertificateIamRoles echoes the same triple per associated role. Consequently a GetObject of that bucket/key by the associated role returns 200 with a JSON bundle whose "certificate" member is the PEM of the associated ACM certificate. The bucket name and object key are generated values and are NOT requirements; what is required is that the names the API reports resolve to a real bucket holding a real bundle object at role_arn/certificate_arn.

Emulator: the association succeeds and reports a well-formed bucket name (it satisfies the S3 bucket-name shape), a KMS key id and the object key role_arn/certificate_arn, and GetAssociatedEnclaveCertificateIamRoles lists the role with that triple — but the named bucket does not exist in S3 state and no bundle object was written. A GetObject by the associated role is refused with HTTP 404, error code NoSuchBucket, message "The specified bucket does not exist". (That status/code/message is S3's correct answer for a bucket that is absent — the fixed text "The specified bucket does not exist" with the BucketName of the request; the defect is that the bucket the EC2 API just named is absent, not S3's wording.)

Why: a client following the documented Nitro-enclave flow — associate a certificate with a role, grant that role s3:GetObject on CertificateS3BucketName/CertificateS3ObjectKey, then have the enclave's role fetch the bundle — can never obtain the certificate bundle. The whole association is cosmetic: the response and the Describe/Get read-back look right, so a client has no way to detect the failure until the data-plane read is refused, and a CloudFormation template that wires an IAM policy to the GetAtt bucket/key (the documented pattern) deploys green while being unusable.

Fix: the EC2 AssociateEnclaveCertificateIamRole handler and the state it keeps for enclave-certificate associations: the operation must materialise the bucket it reports and store the certificate/chain/encrypted-key bundle object at role_arn/certificate_arn (and remove it on DisassociateEnclaveCertificateIamRole), so the names returned by the operation and by GetAssociatedEnclaveCertificateIamRoles resolve in S3. Handler: services/service-com-amazonaws-ec2-amazonec2/src/ops/associate_enclave_certificate_iam_role.rs.

Note: the open issue 20261022T235108Z-ec2-the-whole-ec2-client-vpn-and-enclave-certificate.md covers an earlier blocker (ACM ImportCertificate answering 501) and does not cover this cause — in these two checks the certificate imports fine and the association returns a full result; the divergence is the missing S3 bucket/object behind it.

Traces: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-bundle-readable-by-role-then-removed (the stack deploys CREATE_COMPLETE, GetAtt Bucket/ObjectKey/KmsKeyId pass their shape assertions, then the assumed role's GetObject raises NoSuchBucket); acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected (the control stack deploys, EC2 lists its role, then the same GetObject of the control bundle raises NoSuchBucket, so the check never reaches its CertificateArnNotFound rejection assertion).

## Evidence
Both checks: expected the associated role's s3:GetObject(Bucket=CertificateS3BucketName, Key=CertificateS3ObjectKey) to answer HTTP 200 with a JSON bundle containing the imported certificate's PEM under "certificate".
Actual: botocore.errorfactory.NoSuchBucket: An error occurred (NoSuchBucket) when calling the GetObject operation: The specified bucket does not exist — i.e. the bucket EC2 named in AssociateEnclaveCertificateIamRoleResult.CertificateS3BucketName (and re-reported by GetAssociatedEnclaveCertificateIamRoles) is absent from S3, and no object exists at <role_arn>/<certificate_arn>.
The preceding assertions passed, which localises the defect: the association's Ref (certificate_arn|role_arn), the bucket-name shape, the KMS key id shape and the object key <role_arn>/<certificate_arn> were all accepted; only the S3 content behind them is missing.

## Steps to Reproduce
1. acm:ImportCertificate a self-signed PEM certificate + key; keep CertificateArn.
2. iam:CreateRole with a trust policy allowing the account root to sts:AssumeRole.
3. ec2:AssociateEnclaveCertificateIamRole(CertificateArn=<arn>, RoleArn=<role arn>) — note the returned CertificateS3BucketName, CertificateS3ObjectKey (expect <role arn>/<certificate arn>) and EncryptionKmsKeyId; ec2:GetAssociatedEnclaveCertificateIamRoles(CertificateArn=<arn>) reports the same triple.
4. Attach an inline policy to the role allowing s3:GetObject on arn:aws:s3:::<CertificateS3BucketName>/<CertificateS3ObjectKey>, sts:AssumeRole it, and s3:GetObject that bucket/key.
   Observed: 404 NoSuchBucket "The specified bucket does not exist". Expected: 200 with the bundle JSON whose "certificate" is the imported PEM.
The same is reachable through CloudFormation: deploy a stack with an AWS::EC2::EnclaveCertificateIamRoleAssociation plus an AWS::IAM::RolePolicy built from Fn::GetAtt [Assoc, CertificateS3BucketName] / [Assoc, CertificateS3ObjectKey], then read that object as the stack's role.
