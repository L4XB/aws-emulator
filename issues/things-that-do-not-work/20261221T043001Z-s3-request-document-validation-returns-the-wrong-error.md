Issue-Source: trace-sweep-divergence
Issue-Trace: s3-b2b-lifecycle-rule-document-mistakes
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-b2b-lifecycle-rule-document-mistakes s3-lifecycle-date-and-day-rules s3-lifecycle-filters-1 s3-lifecycle-mixed-date-and-days s3-lifecycle-object-size-and-and-filter-bounds s3-lifecycle-object-size-filter-value-bounds s3-lifecycle-transition-order-days-and-dates s3-lifecycle-mixed-forms-against-other-rule-checks s3-lifecycle-transition-order s3-lifecycle-transition-order-2 s3-lifecycle-transition-pairs-and-filter-descriptions s3-replication-documents-refused-element-order s3-replication-schema-and-semantics s3-replication-schema-and-semantics-2 s3-replication-schema-errors-with-a-missing-destination s3-directory-bucket-zones-1 s3-object-tag-set-limits-header-and-directive s3-tagging-limits-and-characters
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.BucketName
Issue-Key: s3|PutObjectTagging|2xx->4xx|$
Issue-Key: s3|PutObjectTagging|2xx->4xx|status
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-bucket-scoped-reads-answer-the-wrong-not.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# S3 request-document validation returns the wrong error code and message

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketLifecycleConfiguration

## Description
Six distinct causes, all in S3's validation of an XML request document: the emulator picks a different error code/message class than S3 does for the same document, and in one case refuses a document S3 accepts. All six are service s3 and all are reached through the document-validation layer that runs before an operation's handler, which is why they are bundled; a fixer must close all six.

Cause 1 of 6: PutBucketLifecycleConfiguration reports a schema refusal as a semantic error.
AWS: Smithy: PutBucketLifecycleConfiguration input LifecycleConfiguration -> BucketLifecycleConfiguration (httpPayload, xmlName LifecycleConfiguration); the operation models no operation-specific errors, so document faults surface as the service-common S3 REST error. For a lifecycle rule that mixes Date-based and Days-based Transition actions, S3 answers HTTP 400 with Error.Code 'MalformedXML' and the fixed Error.Message 'The XML you provided was not well-formed or did not validate against our published schema' (that message has no variable parts). Recorded behavior confirms 400 / MalformedXML.
Emulator: answers 400 but with Error.Code 'InvalidRequest' and a rule-specific message describing the mixed Date/Days transitions and naming the offending filter.
Why: a client that branches on Error.Code to distinguish a document that failed schema validation (retry after regenerating the document) from a semantically rejected request takes the wrong branch, and SDK error-shape matching for MalformedXML never fires.
Fix: the PutBucketLifecycleConfiguration request-document validation, which must classify rule-shape violations of the published lifecycle schema as MalformedXML before the semantic rule checks run.
Traces: s3-b2b-lifecycle-rule-document-mistakes#task#4 (+8 more steps in the cluster, incl. s3-lifecycle-filters-1#task#10, s3-lifecycle-object-size-filter-value-bounds#task#3).

Cause 2 of 6: PutBucketLifecycleConfiguration duplicate-storage-class message is not S3's wording.
AWS: when two Transition actions in one rule name the same StorageClass, S3 answers 400 with the message whose fixed text is "'StorageClass' must be different for 'Transition' actions in same 'Rule' with filter '(...)'" — the only variable part is the rule's filter description rendered inside the parentheses (e.g. prefix=<the rule's prefix>). Recorded behavior only for the exact phrasing; the model carries no message text.
Emulator: emits its own wording of the form 'Rule <n>: two transitions name storage class "<class>"', which is not S3's template at all (wrong fixed text, wrong variable parts — a rule index instead of the filter description).
Why: tooling and tests that assert on S3's documented message, and humans reading the failure, see a message no S3 region ever produces, and the filter that actually failed is not identified.
Fix: the lifecycle validation's message construction for duplicate transition storage classes.
Traces: s3-lifecycle-date-and-day-rules#task#8 (+9 more, incl. s3-lifecycle-transition-pairs-and-filter-descriptions#task#4, s3-lifecycle-transition-order#task#11).

Cause 3 of 6: PutBucketLifecycleConfiguration mis-renders the Expiration-vs-Transition ordering error and drops ArgumentName/ArgumentValue.
AWS: when a rule's Expiration is Date-based, S3 validates it against the Transition's Date and answers 400 with the fixed text "'Date' in the Expiration action for filter '(...)' must be later than 'Date' in the Transition action" plus Error.ArgumentName 'Date' and Error.ArgumentValue carrying the offending date from the request. The variable parts are the filter description and the request's date value; 'Date', the sentence and the ArgumentName are fixed.
Emulator: emits the Days-based variant of the message ("'Days' ... must be greater than 'Days' ...") regardless of which form the rule used, and omits Error.ArgumentName and Error.ArgumentValue entirely.
Why: a client cannot tell which element it must correct — the message names the wrong element and the machine-readable ArgumentName/ArgumentValue pair S3 supplies for InvalidArgument-style detail is absent.
Fix: the lifecycle validation's Expiration/Transition comparison, which must branch on whether the rule is Date- or Days-based and populate the Argument* detail members in the serialized error.
Traces: s3-lifecycle-date-and-day-rules#task#9 (+3 more, incl. s3-lifecycle-transition-pairs-and-filter-descriptions#task#10).

Cause 4 of 6: PutBucketReplication reports a schema-invalid replication document as a missing destination bucket.
AWS: Smithy: PutBucketReplication input ReplicationConfiguration (required, httpPayload, xmlName ReplicationConfiguration); no operation-specific errors are modeled. For a replication document whose elements are out of the schema's order or whose Destination is absent/ill-formed, S3 answers 400 Error.Code 'MalformedXML' with the fixed message 'The XML you provided was not well-formed or did not validate against our published schema'.
Emulator: answers 400 Error.Code 'InvalidRequest' with 'Destination bucket must exist.' — it skips schema validation of the document and goes straight to resolving the destination.
Why: the client is told the destination bucket is missing when the real fault is the document it sent, so the obvious remediation (create the bucket) does not help; code keyed on MalformedXML never matches.
Fix: PutBucketReplication's request-document validation, which must validate the document against the replication schema (element presence and order) before any destination resolution in the handler.
Traces: s3-replication-documents-refused-element-order#task#14 (+11 more, incl. s3-replication-schema-errors-with-a-missing-destination#task#6, s3-replication-schema-and-semantics#task#11).

Cause 5 of 6: CreateBucket reports an invalid directory-bucket name as MalformedXML.
AWS: Smithy: CreateBucket input Bucket is an httpLabel (BucketName) with CreateBucketConfiguration as the payload; modeled errors are only BucketAlreadyExists/BucketAlreadyOwnedByYou, so a name that violates the bucket naming rules surfaces as 400 Error.Code 'InvalidBucketName' with the fixed message 'The specified bucket is not valid.' and Error.BucketName set to the bucket name taken from the request URI.
Emulator: answers 400 Error.Code 'MalformedXML' with the schema message and no Error.BucketName — it blames the CreateBucketConfiguration document for a fault in the URI label.
Why: the client is pointed at the wrong part of its request and loses the BucketName detail S3 echoes, so a name-validation failure is indistinguishable from a bad configuration document.
Fix: CreateBucket's handler/validation ordering — validate the bucket name from the httpLabel before parsing or validating CreateBucketConfiguration, and include BucketName in the error.
Traces: s3-directory-bucket-zones-1#task#11.

Cause 6 of 6: PutObjectTagging rejects a tag set AWS accepts.
AWS: Smithy: PutObjectTagging input Tagging (required, httpPayload, xmlName Tagging) -> TagSet of Tag{Key (required, @length min 1), Value (required)}; http code 200 with an empty body and no operation-specific errors. A tag set within S3's documented limits is accepted with 200 and an empty body.
Emulator: answers 400 with Error.Code 'MalformedXML' and the schema message for that same tag set, so the write never lands.
Why: this is a false rejection of a valid request — the object's tags are silently never set, and the client sees a schema error for a document that validates.
Fix: PutObjectTagging's tag-set validation (its limit/character bounds are stricter than S3's) in the operation's validation path.
Traces: s3-object-tag-set-limits-header-and-directive#task#12, s3-tagging-limits-and-characters#task#20.

## Evidence
Cause 1 - expected 400 Error.Code 'MalformedXML' / 'The XML you provided was not well-formed or did not validate against our published schema'; got 400 Error.Code 'InvalidRequest' / "Found mixed 'Date' and 'Days' based Transition actions in lifecycle rule for filter '(prefix=...)'".
Cause 2 - expected Error.Message "'StorageClass' must be different for 'Transition' actions in same 'Rule' with filter '(prefix=...)'"; got 'Rule 1: two transitions name storage class "GLACIER"'.
Cause 3 - expected Error.Message "'Date' in the Expiration action for filter '(prefix=...)' must be later than 'Date' in the Transition action" + Error.ArgumentName 'Date' + Error.ArgumentValue <request date>; got the 'Days' variant of the message and no ArgumentName/ArgumentValue members.
Cause 4 - expected 400 'MalformedXML' / schema message; got 400 'InvalidRequest' / 'Destination bucket must exist.'.
Cause 5 - expected 400 'InvalidBucketName' / 'The specified bucket is not valid.' + Error.BucketName = request bucket; got 400 'MalformedXML' / schema message, Error.BucketName absent.
Cause 6 - expected HTTP 200 with an empty body; got HTTP 400 with Error.Code 'MalformedXML'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture s3-b2b-lifecycle-rule-document-mistakes step task#4 - PUT /{Bucket}?lifecycle with a rule mixing Date and Days transitions; compare Error.Code.
3. Cause 2: fixture s3-lifecycle-date-and-day-rules step task#8 - PUT ?lifecycle with two transitions naming the same StorageClass; compare Error.Message.
4. Cause 3: fixture s3-lifecycle-date-and-day-rules step task#9 - PUT ?lifecycle with a Date-based Expiration not later than the Transition Date; compare Error.Message and the Argument* members.
5. Cause 4: fixture s3-replication-documents-refused-element-order step task#14 - PUT /{Bucket}?replication with out-of-order replication elements; compare Error.Code.
6. Cause 5: fixture s3-directory-bucket-zones-1 step task#11 - PUT /{Bucket} with an invalid directory-bucket name; compare Error.Code and Error.BucketName.
7. Cause 6: fixture s3-object-tag-set-limits-header-and-directive step task#12 - PUT /{Bucket}/{Key}?tagging with a tag set inside S3's limits; expect 200, observe 400.
