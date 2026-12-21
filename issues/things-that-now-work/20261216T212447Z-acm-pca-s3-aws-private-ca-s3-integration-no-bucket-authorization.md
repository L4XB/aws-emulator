Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__s3.audit-report-to-bucket-without-private-ca-grant-rejected acm-pca__s3.audit-report-for-ca-outside-bucket-source-arn-grant-rejected acm-pca__s3.audit-report-rejected-when-bucket-grant-names-another-ca-source-arn acm-pca__s3.crl-bucket-without-service-grant-rejected acm-pca__s3.crl-default-public-read-acl-on-blocked-bucket-rejected acm-pca__s3.update-ca-crl-bucket-moves-cdp-of-later-leaves-only acm-pca__s3.update-ca-crl-to-bucket-without-service-grant-rejected acm-pca__s3.update-ca-crl-omitted-object-acl-on-blocked-bucket-rejected acm-pca__s3.update-ca-enabling-crl-on-ungranted-bucket-rejected acm-pca__s3.partitioned-crl-at-leaf-cdp-key-lists-revoked-serial acm-pca__s3.partitioned-crl-at-leaf-cdp-lists-revoked-serial-under-matching-idp acm-pca__s3.update-partitioned-crl-to-complete-binds-later-leaves-to-ca-crl
Issue-Key: acm-pca__s3.audit-report-to-bucket-without-private-ca-grant-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Key: acm-pca__s3.audit-report-for-ca-outside-bucket-source-arn-grant-rejected|_refusal#17|AssertionError|raise AssertionError(f"the audit report was expected to be refused, it returned {answer!r}")
Issue-Key: acm-pca__s3.audit-report-rejected-when-bucket-grant-names-another-ca-source-arn|_report_refusal#25|AssertionError|raise AssertionError(f"the report was accepted and ended {ended['AuditReportStatus']!r}")
Issue-Key: acm-pca__s3.crl-bucket-without-service-grant-rejected|_refusal#6|AssertionError|raise AssertionError("CreateCertificateAuthority was accepted with a CRL bucket that grants "
Issue-Key: acm-pca__s3.crl-default-public-read-acl-on-blocked-bucket-rejected|run#12|AssertionError|assert _keys(s3, bucket) == [_PROBE_KEY], (
Issue-Key: acm-pca__s3.update-ca-crl-bucket-moves-cdp-of-later-leaves-only|run#21|AssertionError|assert _PRIVATE_PROBE in probes, (
Issue-Key: acm-pca__s3.update-ca-crl-to-bucket-without-service-grant-rejected|_refused#11|AssertionError|raise AssertionError(f"the update was accepted; it should have been refused: {answer!r}")
Issue-Key: acm-pca__s3.update-ca-crl-omitted-object-acl-on-blocked-bucket-rejected|_refused#14|AssertionError|raise AssertionError(f"the update was accepted; it should have been refused: {answer!r}")
Issue-Key: acm-pca__s3.update-ca-enabling-crl-on-ungranted-bucket-rejected|run#18|AssertionError|assert got == want, (
Issue-Key: acm-pca__s3.partitioned-crl-at-leaf-cdp-key-lists-revoked-serial|run#29|AssertionError|assert key.endswith(".crl") and key != f"crl/{ca_id}.crl", (
Issue-Key: acm-pca__s3.partitioned-crl-at-leaf-cdp-lists-revoked-serial-under-matching-idp|run#21|AssertionError|assert len(segments) == 3 and segments[:2] == ["crl", ca_id], (
Issue-Key: acm-pca__s3.update-partitioned-crl-to-complete-binds-later-leaves-to-ca-crl|run#15|AssertionError|assert (scheme, labels, len(segments), segments[:2]) == (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.s3#AmazonS3
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# AWS Private CA / S3 integration: no bucket authorization for audit reports or CRL configuration, no permission probes, no partitioned CRLs (6 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthorityAuditReport

## Description
Six net-new root causes in the acm-pca emulator's S3 integration, each grounded in failing behavioral checks. Each is numbered below with its own failing check ids; all six must be closed before this issue is submitted.

Cause 1 of 6: CreateCertificateAuthorityAuditReport performs no S3 bucket-policy authorization at all.
AWS:      Smithy: CreateCertificateAuthorityAuditReport declares InvalidArgsException/InvalidRequestException/InvalidStateException/RequestFailedException; the bucket-permission refusal itself is recorded behavior only. Recorded behavior: when the destination bucket grants the Private CA service principal nothing, or when its grant is conditioned on an aws:SourceArn naming a DIFFERENT certificate authority, the call is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.' (fixed text, no request-derived values), and nothing is written into the bucket. With a matching grant the identical call is accepted and the report ends SUCCESS.
Emulator: every call is accepted - HTTP 200 with an AuditReportId and S3Key - and the report ends SUCCESS, whatever the bucket policy says (including a policy whose aws:SourceArn names another CA, and a bucket with no statement for acm-pca.amazonaws.com).
Why:      A client cannot discover that its bucket policy or its aws:SourceArn scoping is wrong; the ValidationException branch it must handle is unreachable and reports appear to be produced into buckets Private CA may not write to.
Fix:      The destination-bucket authorization step of the CreateCertificateAuthorityAuditReport handler in the acm-pca service (evaluate the bucket policy for acm-pca.amazonaws.com, including aws:SourceAccount/aws:SourceArn conditions, before minting an AuditReportId).
Traces:   acm-pca__s3.audit-report-to-bucket-without-private-ca-grant-rejected, acm-pca__s3.audit-report-for-ca-outside-bucket-source-arn-grant-rejected, acm-pca__s3.audit-report-rejected-when-bucket-grant-names-another-ca-source-arn

Cause 2 of 6: CreateCertificateAuthority accepts a CRL configuration whose bucket grants the service nothing.
AWS:      Recorded behavior only (CreateCertificateAuthority models InvalidArgsException/InvalidPolicyException/InvalidTagException/LimitExceededException; the bucket-grant refusal uses an unmodeled ValidationException). Creating a CA with RevocationConfiguration.CrlConfiguration.Enabled=true pointing at a bucket with no statement for acm-pca.amazonaws.com is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketLocation' permissions for your S3 bucket. Check your S3 bucket permissions and try again." - fixed text; the service principal and permission names are part of that fixed text. No CA is created and nothing is written into the bucket.
Emulator: the CA is created (HTTP 200 with a CertificateAuthorityArn) and the CRL configuration is stored, with no bucket check.
Why:      A client that relies on create-time validation ships a CA whose CRLs can never be published, and never sees the ValidationException it must handle.
Fix:      The CRL-bucket validation of the CreateCertificateAuthority handler in the acm-pca service.
Traces:   acm-pca__s3.crl-bucket-without-service-grant-rejected

Cause 3 of 6: Private CA never writes its S3 permission-probe objects into a CRL bucket.
AWS:      Recorded behavior only: when a CRL configuration is accepted, Private CA proves its write access by writing a probe object into the bucket - 'acm-pca-permission-test-key-private' for S3ObjectAcl=BUCKET_OWNER_FULL_CONTROL (and 'acm-pca-permission-test-key' for the public-read form). After an accepted create or an accepted CRL-bucket move, the bucket holds that probe key.
Emulator: the bucket holds no probe object after an accepted CA create (listing returns []), and after moving a CA's CRL bucket the new bucket holds only the CRL object 'crl/<CA id>.crl' and no probe key.
Why:      A client that asserts Private CA's write access by looking for the probe object, or that reasons about which objects a CRL bucket must tolerate (lifecycle rules, Block Public Access, bucket-policy resource scoping), sees a bucket layout AWS never produces.
Fix:      The CRL-bucket publication path in the acm-pca service (the write-access probe performed when a CRL configuration is accepted on create and on update).
Traces:   acm-pca__s3.crl-default-public-read-acl-on-blocked-bucket-rejected, acm-pca__s3.update-ca-crl-bucket-moves-cdp-of-later-leaves-only

Cause 4 of 6: UpdateCertificateAuthority accepts a CRL configuration pointing at an ungranted or Block-Public-Access-blocked bucket.
AWS:      Recorded behavior only (UpdateCertificateAuthority models InvalidArgsException/InvalidPolicyException/InvalidStateException; the refusals use an unmodeled ValidationException). Moving a CA's CRL to a bucket that grants the service nothing is refused with Error.Code 'ValidationException' and the fixed message "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketLocation' permissions for your S3 bucket. Check your S3 bucket permissions and try again."; omitting S3ObjectAcl (which defaults to PUBLIC_READ) for a bucket with Block Public Access enabled is refused with 'ValidationException' and the fixed message 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.' In both cases the stored CRL configuration is unchanged, the CA stays ACTIVE and nothing is written into the rejected bucket.
Emulator: both updates return HTTP 200 with an empty body and the new CRL configuration is stored.
Why:      A client can point a live CA at a bucket Private CA cannot write to and gets no error; the two distinct ValidationException messages (missing grant vs. BPA/ACL conflict) are never produced, so error handling keyed on them is untested.
Fix:      The CRL-bucket validation of the UpdateCertificateAuthority handler in the acm-pca service (bucket-policy grant check and the S3ObjectAcl-default-vs-Block-Public-Access check).
Traces:   acm-pca__s3.update-ca-crl-to-bucket-without-service-grant-rejected, acm-pca__s3.update-ca-crl-omitted-object-acl-on-blocked-bucket-rejected

Cause 5 of 6: UpdateCertificateAuthority refuses a revocation-configuration-only update on a PENDING_CERTIFICATE CA with InvalidStateException.
AWS:      Recorded behavior: for a CA in PENDING_CERTIFICATE, an UpdateCertificateAuthority that carries only RevocationConfiguration is processed - it is refused on the bucket grant, with Error.Code 'ValidationException' and the fixed message "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketLocation' permissions for your S3 bucket. Check your S3 bucket permissions and try again.", and once the bucket grants the service the identical update succeeds while the CA is still PENDING_CERTIFICATE. The status gate is therefore not applied to a revocation-configuration-only update.
Emulator: the call is refused with Error.Code 'InvalidStateException' and the message 'The certificate authority must be in the ACTIVE or DISABLED state to be updated' - a status gate AWS does not apply here, so the bucket validation is never reached.
Why:      A client that configures CRLs on a freshly created CA before activating it is blocked outright, and receives a state error where AWS reports a permission error, so it waits for a state change that is irrelevant.
Fix:      The status gate of the UpdateCertificateAuthority handler in the acm-pca service (restrict it to Status updates, not RevocationConfiguration-only updates).
Traces:   acm-pca__s3.update-ca-enabling-crl-on-ungranted-bucket-rejected

Cause 6 of 6: partitioned CRLs are not implemented - CDP/CRL keys use the complete-CRL layout.
AWS:      Smithy: CrlConfiguration.CrlType is an enum of COMPLETE|PARTITIONED, and CustomPath documents the partitioned object path '<CustomName>/<CustomPath>/<CrlPartition_GUID>.crl'. Recorded behavior: with CrlType=PARTITIONED, a certificate issued by the CA carries a CRL Distribution Point whose path has three segments - 'crl/<CA id>/<partition>.crl' - and the CRL object at that key lists the revoked serial under an Issuing Distribution Point extension matching the leaf's CDP URI; switching the configuration back to COMPLETE binds later leaves to the single 'crl/<CA id>.crl'.
Emulator: leaves issued under a PARTITIONED configuration carry the complete-CRL CDP 'crl/<CA id>.crl' (path '/crl/<CA id>.crl', two segments) - the partition subdirectory, the per-partition CRL object and its IDP extension are absent, and the COMPLETE/PARTITIONED switch has no observable effect.
Why:      A PKI client that validates that a fetched CRL's IDP URI matches the certificate's CDP URI (mandatory for partitioned CRLs, where AWS marks the IDP extension critical) cannot be exercised, and any client reasoning about partitioned CRL object layout reads the wrong keys.
Fix:      The CRL publication and CDP-extension construction in the acm-pca service (honour CrlConfiguration.CrlType=PARTITIONED: per-partition object key, critical IDP extension, and the CDP written into issued certificates).
Traces:   acm-pca__s3.partitioned-crl-at-leaf-cdp-key-lists-revoked-serial, acm-pca__s3.partitioned-crl-at-leaf-cdp-lists-revoked-serial-under-matching-idp, acm-pca__s3.update-partitioned-crl-to-complete-binds-later-leaves-to-ca-crl

## Evidence
Cause 1: expected ('ValidationException', 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.'); got HTTP 200 with {'AuditReportId': '<uuid>', 'S3Key': 'audit-report/<ca id>/<report id>.csv'} and, where the report was awaited, AuditReportStatus 'SUCCESS'.
Cause 2: expected ('ValidationException', "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketLocation' permissions for your S3 bucket. Check your S3 bucket permissions and try again."); got a created CA (AssertionError: CreateCertificateAuthority was accepted with a CRL bucket that grants the service nothing).
Cause 3: expected the bucket to hold ['acm-pca-permission-test-key-private'] after an accepted create, got []; after a CRL-bucket move expected the probe key in the new bucket, got ['crl/<CA id>.crl'].
Cause 4: expected ('ValidationException', "...requires 's3:GetBucketLocation' permissions...") and ('ValidationException', 'Permission error with your S3 bucket. ...'); got {'ResponseMetadata': {'HTTPStatusCode': 200, ...}} with an empty body for both updates.
Cause 5: expected ('ValidationException', "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketLocation' permissions for your S3 bucket. Check your S3 bucket permissions and try again."); got ('InvalidStateException', 'The certificate authority must be in the ACTIVE or DISABLED state to be updated').
Cause 6: expected a leaf CDP path of 'crl/<CA id>/<partition>.crl' (3 segments); got '/crl/<CA id>.crl' and the CRL key 'crl/<CA id>.crl' (AssertionError: a partitioned CA's leaf names CRL key 'crl/<CA id>.crl', not a partition of its own; and: a partitioned leaf's CDP is http://<bucket host>/crl/<CA id>/<partition>.crl, got ['http://<bucket>.s3.<region>.amazonaws.com/crl/<CA id>.crl']).

## Steps to Reproduce
1. Cause 1: create a bucket with no acm-pca.amazonaws.com statement (or one conditioned on aws:SourceArn naming another CA), activate a CA, issue a certificate, then CreateCertificateAuthorityAuditReport into that bucket.
2. Cause 2: CreateCertificateAuthority with RevocationConfiguration.CrlConfiguration{Enabled:true, S3BucketName:<ungranted bucket>, S3ObjectAcl:BUCKET_OWNER_FULL_CONTROL}.
3. Cause 3: create a CA with an accepted CRL configuration, then ListObjectsV2 on the bucket and look for 'acm-pca-permission-test-key-private'; repeat after UpdateCertificateAuthority moves the CRL to a second granted bucket.
4. Cause 4: on an ACTIVE CA with a working CRL bucket, UpdateCertificateAuthority with RevocationConfiguration naming (a) an ungranted bucket and (b) a Block-Public-Access bucket with S3ObjectAcl omitted.
5. Cause 5: create a CA without revocation, wait for PENDING_CERTIFICATE, then UpdateCertificateAuthority with RevocationConfiguration only, naming an ungranted bucket.
6. Cause 6: configure CrlConfiguration with CrlType=PARTITIONED on an ACTIVE CA, issue and revoke a leaf, and read the leaf's CRL Distribution Point and the object at that key; then switch CrlType to COMPLETE and issue another leaf.
Replay: the check ids in trace_ids.
