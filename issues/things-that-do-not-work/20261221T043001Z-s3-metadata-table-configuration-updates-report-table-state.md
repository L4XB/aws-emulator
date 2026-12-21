Issue-Source: trace-sweep-divergence
Issue-Trace: s3-empty-token-annotation-role-and-encryption-root
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-empty-token-annotation-role-and-encryption-root s3-metadata-role-and-sse-forms s3-metadata-configuration-error-codes s3-metadata-encryption-key-forms
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Message
Issue-Related: 20261217T210340Z-s3-bucket-metadata-configuration-operations-answer-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# S3 metadata table configuration updates report table state instead of argument and existence errors

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBucketMetadataAnnotationTableConfiguration

## Description
Seven causes across the three UpdateBucketMetadata*TableConfiguration operations (Journal, Inventory, Annotation). The emulator decides these requests from its own journal-table lifecycle state instead of from the request's arguments and the configuration's existence, so it returns the wrong status and error code in both directions. All seven are service s3 and all live in the shared metadata-configuration handler; a fixer must close all seven.

Cause 1 of 7: an invalid role ARN is reported as a missing metadata configuration.
AWS: Smithy: UpdateBucketMetadataAnnotationTableConfiguration http PUT /{Bucket}?metadataAnnotationTable with AnnotationTableConfiguration (required, httpPayload); no operation-specific errors are modeled, so argument faults surface as the common 400. A role ARN that is not in IAM role-ARN form is refused with 400 Error.Code 'InvalidRequest' and the fixed message 'The specified Role ARN isn''t valid. Role ARNs must be in this format: "arn:<partition>:iam::<account-id>:role/<role-name>".' — that template is entirely fixed text, the angle-bracket tokens are part of S3's literal wording.
Emulator: answers 404 Error.Code 'MetadataConfigurationNotFound' / 'The metadata configuration was not found'.
Why: the client is told the configuration does not exist and may try to create it, when the real fault is the ARN in the request it just sent.
Fix: the metadata annotation-table handler's validation order — validate the request's role ARN before looking up the bucket's metadata configuration.
Traces: s3-empty-token-annotation-role-and-encryption-root#task#13 (+5 more, incl. s3-metadata-role-and-sse-forms#task#5..#8, #15).

Cause 2 of 7: UpdateBucketMetadataJournalTableConfiguration answers a journal-table status error where the configuration is absent.
AWS: when no metadata configuration exists for the bucket, S3 answers 404 Error.Code 'MetadataConfigurationNotFound' / 'The metadata configuration was not found' with Error.BucketName set to the bucket from the request URI.
Emulator: answers 400 'InvalidRequest' with its journal-table-status prose ("You can't perform this operation on a journal table that doesn't have an ACTIVE status...") and no Error.BucketName.
Why: a client cannot tell 'nothing is configured here' from 'configured but not ready yet' — the first requires creating a configuration, the second requires waiting.
Fix: the metadata journal-table handler, which must check configuration existence (404/MetadataConfigurationNotFound, with BucketName) before consulting table status.
Traces: s3-metadata-configuration-error-codes#task#22.

Cause 3 of 7: UpdateBucketMetadataInventoryTableConfiguration does the same.
AWS: same rule as cause 2 — absent configuration is 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found' + Error.BucketName.
Emulator: 400 'InvalidRequest' with "You can't perform this operation while the journal table is being created...", no BucketName.
Why: as cause 2; additionally the message blames the journal table for an inventory-table request.
Fix: the metadata inventory-table handler's existence check, ahead of the table-state check.
Traces: s3-metadata-configuration-error-codes#task#26, s3-metadata-configuration-error-codes#task#27.

Cause 4 of 7: UpdateBucketMetadataAnnotationTableConfiguration does the same.
AWS: same rule as cause 2.
Emulator: 400 'InvalidRequest' with the journal-table-being-created prose, no BucketName.
Why: as cause 2, for annotation-table updates.
Fix: the metadata annotation-table handler's existence check, ahead of the table-state check.
Traces: s3-metadata-configuration-error-codes#task#30, s3-metadata-configuration-error-codes#task#31.

Cause 5 of 7: a malformed KMS key ARN on an inventory-table update is answered with journal-table state.
AWS: an encryption configuration whose KMS key ARN is not well formed is refused with 400 and the fixed message "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and then try again." (no variable parts).
Emulator: answers 400 but with the journal-table-being-created message, so the status matches while the diagnosis does not.
Why: the client is told to wait for a table that has nothing to do with the failure, and never learns its KMS ARN is malformed.
Fix: the metadata inventory-table handler's validation of the encryption configuration's KMS ARN, before the table-state gate.
Traces: s3-metadata-encryption-key-forms#task#12, s3-metadata-encryption-key-forms#task#14.

Cause 6 of 7: an access-denied annotation-table update is answered as a missing configuration.
AWS: a caller not permitted to update the configuration gets 403 Error.Code 'AccessDenied' / 'Access Denied' (both fixed).
Emulator: answers 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found'.
Why: an authorization failure is masked as a missing resource, so a client retries or creates state instead of fixing permissions — and a security-relevant denial is invisible in its logs.
Fix: the metadata annotation-table handler's authorization check, which must run and surface 403 AccessDenied before configuration lookup.
Traces: s3-metadata-role-and-sse-forms#task#4.

Cause 7 of 7: a conflicting sseAlgorithm/KmsKeyArn pair is answered as a missing configuration.
AWS: when sseAlgorithm is 'AES256' and KmsKeyArn is also supplied, S3 refuses with 400 'InvalidRequest' and the fixed message 'When sseAlgorithm is set to "AES256", you can''t specify a value for KmsKeyArn. Either set sseAlgorithm to "aws:kms", or remove the KmsKeyArn value, and then try again.'
Emulator: answers 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found'.
Why: the mutually-exclusive-member rule is never reported, so a client keeps sending a request that can never succeed while being told the resource is absent.
Fix: the metadata inventory-table handler's validation of the encryption configuration member combination, before configuration lookup.
Traces: s3-metadata-role-and-sse-forms#task#13, s3-metadata-role-and-sse-forms#task#16.

## Evidence
Cause 1 - expected 400 'InvalidRequest' / 'The specified Role ARN isn''t valid. Role ARNs must be in this format: "arn:<partition>:iam::<account-id>:role/<role-name>".'; got 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found'.
Cause 2 - expected 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found' + Error.BucketName; got 400 'InvalidRequest' / "You can't perform this operation on a journal table that doesn't have an ACTIVE status...", no BucketName.
Cause 3 - expected 404 'MetadataConfigurationNotFound' + BucketName; got 400 'InvalidRequest' / "You can't perform this operation while the journal table is being created...".
Cause 4 - expected 404 'MetadataConfigurationNotFound' + BucketName; got 400 'InvalidRequest' / journal-table-being-created message.
Cause 5 - expected Error.Message "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and then try again."; got the journal-table-being-created message.
Cause 6 - expected 403 'AccessDenied' / 'Access Denied'; got 404 'MetadataConfigurationNotFound' / 'The metadata configuration was not found'.
Cause 7 - expected 400 'InvalidRequest' / 'When sseAlgorithm is set to "AES256", you can''t specify a value for KmsKeyArn...'; got 404 'MetadataConfigurationNotFound'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture s3-empty-token-annotation-role-and-encryption-root step task#13 - PUT /{Bucket}?metadataAnnotationTable with a role ARN not in IAM role form.
3. Cause 2: fixture s3-metadata-configuration-error-codes step task#22 - PUT /{Bucket}?metadataJournalTable on a bucket with no metadata configuration.
4. Cause 3: same fixture step task#26 - PUT /{Bucket}?metadataInventoryTable in the same situation.
5. Cause 4: same fixture step task#30 - PUT /{Bucket}?metadataAnnotationTable in the same situation.
6. Cause 5: fixture s3-metadata-encryption-key-forms step task#12 - inventory-table update with a malformed KMS key ARN.
7. Cause 6: fixture s3-metadata-role-and-sse-forms step task#4 - annotation-table update the caller is not permitted to make.
8. Cause 7: fixture s3-metadata-role-and-sse-forms step task#13 - inventory-table update with sseAlgorithm AES256 and a KmsKeyArn.
