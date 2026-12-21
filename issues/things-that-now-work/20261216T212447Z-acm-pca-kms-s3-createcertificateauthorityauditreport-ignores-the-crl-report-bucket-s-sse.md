Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__kms__s3.audit-report-rejected-until-bucket-customer-key-policy-grants-private-ca acm-pca__kms__s3.audit-report-rejected-when-key-grant-scopes-object-arns-under-bucket-key
Issue-Key: acm-pca__kms__s3.audit-report-rejected-until-bucket-customer-key-policy-grants-private-ca|_report_refusal#30|AssertionError|raise AssertionError(f"the report was accepted and ended {ended['AuditReportStatus']!r}")
Issue-Key: acm-pca__kms__s3.audit-report-rejected-when-key-grant-scopes-object-arns-under-bucket-key|_report_refusal#23|AssertionError|raise AssertionError(f"the report was accepted and ended {ended['AuditReportStatus']!r}")
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# CreateCertificateAuthorityAuditReport ignores the CRL/report bucket's SSE-KMS customer key policy

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthorityAuditReport

## Description
Cause 1 of 1: an audit report into a bucket encrypted with a customer-managed KMS key is accepted and completes SUCCESS even when the key policy does not let the Private CA service principal use the key.
AWS:      Smithy: CreateCertificateAuthorityAuditReport declares InvalidArgsException, InvalidRequestException, InvalidStateException, RequestFailedException and ResourceNotFoundException. Recorded behavior: when the destination bucket's default encryption uses a customer-managed CMK whose key policy grants acm-pca.amazonaws.com nothing - or grants kms:GenerateDataKey/kms:Decrypt only under a kms:EncryptionContext:aws:s3:arn condition that does not cover the report object ARNs under that bucket - the call is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.' That message is fixed text for this error class, with no request- or state-derived values. Once the key policy grants the service principal kms:GenerateDataKey and kms:Decrypt for the report object ARNs, the identical call is accepted and the report reaches SUCCESS.
Emulator: the call is accepted (HTTP 200 with AuditReportId/S3Key) and DescribeCertificateAuthorityAuditReport reports AuditReportStatus 'SUCCESS' in both ungranted configurations. The emulator evaluates neither the bucket's encryption settings nor the CMK's key policy/encryption-context condition.
Why:      A client that models the audit-report prerequisites (bucket policy + CMK grant to acm-pca.amazonaws.com with the right encryption context) gets no signal that its key policy is wrong: the ValidationException path it must handle is unreachable, and an unrunnable report appears to have been produced.
Fix:      The destination-bucket authorization step of the CreateCertificateAuthorityAuditReport handler in the acm-pca service - it must resolve the bucket's default encryption, evaluate the CMK key policy for acm-pca.amazonaws.com (including the kms:EncryptionContext:aws:s3:arn condition) and refuse with the ValidationException above before minting an AuditReportId.
Traces:   acm-pca__kms__s3.audit-report-rejected-until-bucket-customer-key-policy-grants-private-ca, acm-pca__kms__s3.audit-report-rejected-when-key-grant-scopes-object-arns-under-bucket-key

## Evidence
Expected: ('ValidationException', 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.') and no report object in the bucket.
Actual: CreateCertificateAuthorityAuditReport returned HTTP 200 with an AuditReportId and S3Key, and the report ended AuditReportStatus 'SUCCESS' (AssertionError: the report was accepted and ended 'SUCCESS') in both checks.

## Steps to Reproduce
1. Create a KMS customer-managed key and an S3 bucket whose default encryption uses it; grant the bucket policy to acm-pca.amazonaws.com but leave the KEY policy without a grant to acm-pca.amazonaws.com (check 1), or grant kms:GenerateDataKey/kms:Decrypt under a kms:EncryptionContext:aws:s3:arn condition that does not cover audit-report/* object ARNs (check 2).
2. Create and activate a ROOT CA, issue a certificate from it.
3. Call CreateCertificateAuthorityAuditReport(CertificateAuthorityArn=<ca>, S3BucketName=<bucket>, AuditReportResponseFormat='JSON') - expect the ValidationException above; the emulator accepts it and the report ends SUCCESS.
4. Add the PrivateCaReportEncryption statement to the key policy; the identical call then succeeds.
Replay: the check ids in trace_ids.
