Issue-Source: trace-sweep-divergence
Issue-Trace: s3-default-encryption-rule-elements
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-default-encryption-rule-elements s3-empty-token-annotation-role-and-encryption-root s3-object-encryption-update s3-object-encryption-update-2 s3-update-object-encryption-flags-order-and-missing-objects s3-update-object-encryption-key-arns-and-documents s3-update-object-encryption-sse-s3 s3-lifecycle-mixed-date-and-days s3-replication-and-queue-notification-configuration-refusals s3-replication-documents-refused-element-order s3-replication-schema-and-semantics s3-replication-schema-and-semantics-2 s3-replication-schema-errors-with-a-missing-destination s3-restore-and-torrent-refusals-on-standard-and-absent-objects s3-restore-request-elements-on-a-standard-object s3-metadata-configuration-error-codes s3-metadata-configurations-2 s3-metadata-configurations-3 s3-metadata-configurations-4 s3-directory-bucket-zones-1
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketEncryption|2xx->4xx|$
Issue-Key: s3|PutBucketEncryption|2xx->4xx|status
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Key
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Message
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Code
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Message
Issue-Key: s3|RestoreObject|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.BucketName
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-bucket-scoped-reads-answer-the-wrong-not.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 schema validation preempts the semantic refusal AWS returns

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
10 causes. The emulator's XML schema check is both too eager and too broad: it fires on documents AWS accepts, and when a document is well-formed but semantically wrong it still answers MalformedXML instead of the element-specific refusal AWS returns. Related open issue '20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md' covers the clusters that carry its replay key; the ten below do not and are net-new.

Cause 1 of 10 (PutBucketEncryption, valid document refused). AWS: recorded behavior only — 200 with an empty body. Emulator: 400 Code 'MalformedXML', Message 'The XML you provided was not well-formed or did not validate against our published schema'. Why: a valid default-encryption configuration cannot be set at all. Fix: PutBucketEncryption's schema check — it rejects an element form AWS accepts. Traces: s3-default-encryption-rule-elements#task#6.

Cause 2 of 10 (UpdateObjectEncryption, SSE-S3 target). AWS: 400 Code 'InvalidRequest', Message "Target encryption type 'SSE-S3' is not supported." — the sentence is fixed except for the quoted encryption-type name, which comes from the request document. Smithy: UpdateObjectEncryption models InvalidRequest (400), NoSuchKey (404) and AccessDenied (403). Emulator: 400 MalformedXML. Fix: UpdateObjectEncryption's ObjectEncryption validator, which must distinguish an unsupported target from a schema violation. Traces: s3-empty-token-annotation-role-and-encryption-root#task#17.

Cause 3 of 10 (UpdateObjectEncryption on a missing key). AWS: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' with Error.Key set to the requested key (Smithy models NoSuchKey at httpError 404 for this operation). Emulator: 400 MalformedXML and no Key member. Why: the client cannot distinguish 'object absent' from 'document rejected'. Fix: run the object lookup before the document schema check. Traces: s3-empty-token-annotation-role-and-encryption-root#task#20.

Cause 4 of 10 (PutBucketLifecycleConfiguration, transition Days ordering). AWS: recorded behavior only — 400 InvalidArgument, Message "'Days' in the 'Transition' action for StorageClass 'GLACIER' for filter '(prefix=logs/)' must be greater than 'Days' in the 'Transition' action for StorageClass 'STANDARD_IA' for filter '(prefix=logs/)'": the sentence skeleton is fixed and the storage-class names and filter description come from the submitted rule. Error also carries ArgumentName 'Days' and ArgumentValue the offending day count. Emulator: 400 MalformedXML, no Argument* members. Fix: the lifecycle rule-ordering validator must run on a well-formed document. Traces: s3-lifecycle-mixed-date-and-days#task#21.

Cause 5 of 10 (PutBucketReplication on a bucket whose versioning is not Enabled). AWS: recorded behavior only — 400 InvalidRequest, Message "Versioning must be 'Enabled' on the bucket to apply a replication configuration" (fixed text). Emulator: 400 MalformedXML. Why: the client is told its document is malformed when the actual precondition is bucket state. Fix: PutBucketReplication's handler — check bucket versioning state before/instead of reporting a schema failure. Traces: s3-replication-and-queue-notification-configuration-refusals#task#6.

Cause 6 of 10 (RestoreObject on a STANDARD object). AWS: 403 Code 'InvalidObjectState', Message "Restore is not allowed for the object's current storage class" (fixed text). Smithy models InvalidObjectState at httpError 403. Emulator: 400 MalformedXML. Why: the status class itself is wrong (4xx client-argument vs 403 object-state), so retry logic keyed on 403 never fires. Fix: RestoreObject's handler — evaluate storage class before the RestoreRequest schema check. Traces: s3-restore-and-torrent-refusals-on-standard-and-absent-objects#task#7.

Cause 7 of 10 (UpdateBucketMetadataJournalTableConfiguration). AWS: recorded behavior only — 400 InvalidRequest, Message 'Request invalid'. Emulator: 400 MalformedXML. Fix: the journal-table configuration validator. Traces: s3-metadata-configuration-error-codes#task#25.

Cause 8 of 10 (UpdateBucketMetadataInventoryTableConfiguration). AWS: recorded behavior only — 400 InvalidRequest 'Request invalid'. Emulator: 400 MalformedXML. Fix: the inventory-table configuration validator. Traces: s3-metadata-configuration-error-codes#task#28.

Cause 9 of 10 (UpdateBucketMetadataAnnotationTableConfiguration). AWS: recorded behavior only — 400 InvalidRequest 'Request invalid'. Emulator: 400 MalformedXML. Fix: the annotation-table configuration validator. Traces: s3-metadata-configurations-2#task#12.

Cause 10 of 10 (CreateBucket for a directory bucket whose name does not match its availability zone). AWS: recorded behavior only — 400 Code 'InvalidBucketName', Message 'The specified bucket is not valid.' (fixed text) with Error.BucketName set to the requested bucket name. Emulator: 400 MalformedXML with no BucketName. Fix: CreateBucket's directory-bucket name validation, which must run before the CreateBucketConfiguration schema check. Traces: s3-directory-bucket-zones-1#task#11.

## Evidence
Representative: PutBucketEncryption with a document AWS stores — expected 200 and an empty body; got 400 {'Error': {'Code': 'MalformedXML', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema', ...}}. The other nine replace the recorded InvalidRequest / InvalidArgument / NoSuchKey / InvalidObjectState / InvalidBucketName verdict (and in three cases the recorded 403 or 404 status) with 400 MalformedXML, dropping Error.Key, Error.BucketName and Error.ArgumentName/ArgumentValue.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-default-encryption-rule-elements#task#6 and the nine fixture#step pairs in trace_ids; assert each recorded status and Error.Code/Message plus the recorded contextual members (Key, BucketName, ArgumentName, ArgumentValue).
