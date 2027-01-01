Issue-Source: trace-sweep-divergence
Issue-Trace: s3-create-bucket-document-elements-and-tag-values
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-create-bucket-document-elements-and-tag-values s3-create-bucket-tags-and-configuration-errors s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes s3-lifecycle-base-level-prefix-and-noncurrent-standard s3-notification-documents-4 s3-replication-documents-refused-element-order s3-wrong-document-roots-continued
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucket|4xx->2xx|$
Issue-Key: s3|CreateBucket|4xx->2xx|$headers.content-type
Issue-Key: s3|CreateBucket|4xx->2xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketReplication|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectTagging|2xx->4xx|$
Issue-Key: s3|PutObjectTagging|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: eafb8f8b8338890333dc14e39ae5c728a4948947

# s3 bucket and tagging configuration documents are validated with the wrong refusal

> _Note: this issue was identified against the code base at commit `eafb8f8b8338890333dc14e39ae5c728a4948947`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
The emulator's XML-document validation for bucket-configuration and object-tagging writes reaches the wrong verdict in both directions: documents AWS refuses are accepted, documents AWS accepts are refused, and several genuine refusals are collapsed onto the generic MalformedXML code instead of the specific error AWS returns. 6 causes, all in the same configuration-document validation layer.

Cause 1 of 6: CreateBucket accepts a configuration document AWS rejects as malformed.
AWS: Smithy: CreateBucket, http {method: PUT, uri: /{Bucket}}, body CreateBucketConfiguration. A body whose elements do not validate against the published schema is refused with HTTP 400, Content-Type: application/xml, and an XML Error whose Code is the fixed token 'MalformedXML' and whose Message is the fixed sentence 'The XML you provided was not well-formed or did not validate against our published schema'. RequestId/HostId are per-run values. Recorded response confirms 400 and that code/message pair.
Emulator: answers HTTP 200 with an empty body and no application/xml content-type — the bucket is created from an invalid document.
Why: a client that sends a bad CreateBucketConfiguration gets a bucket whose configuration was silently discarded rather than the refusal it must handle, so the malformed-document path is never exercised and the bucket's real configuration differs from what the client believes it set.
Fix: CreateBucket's request validation in the s3 bucket handler — the CreateBucketConfiguration document must be schema-validated before the bucket is created, and the failure serialized as the XML MalformedXML error.
Traces: s3-create-bucket-document-elements-and-tag-values#task#8 (representative); cluster also covers s3-create-bucket-tags-and-configuration-errors#task#10 and #task#12.

Cause 2 of 6: PutBucketLifecycleConfiguration accepts a request whose x-amz-checksum-<algorithm> header names an invalid algorithm.
AWS: Smithy: PutBucketLifecycleConfiguration takes the lifecycle document in the body with a request checksum. When the x-amz-checksum- header names an algorithm S3 does not support, AWS answers HTTP 400 with Content-Type: application/xml and an XML Error whose Code is the fixed token 'InvalidRequest' and whose Message is the fixed sentence 'The algorithm type you specified in x-amz-checksum- header is invalid.'
Emulator: answers HTTP 200 with an empty body and no application/xml content-type — the lifecycle configuration is applied unchecked.
Why: a client sending an unsupported checksum algorithm believes its lifecycle rules were accepted under an integrity check that was never performed, and no error surfaces for the unsupported algorithm at all.
Fix: PutBucketLifecycleConfiguration's request validation in the s3 bucket-configuration handler — validate the x-amz-checksum-<algorithm> header name against the supported set before applying the document.
Traces: s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes#task#43 (representative); cluster covers 12 steps, #task#43 through #task#54 of that fixture.

Cause 3 of 6: PutBucketLifecycleConfiguration refuses a base-level Prefix with the wrong message.
AWS: when a Lifecycle V2 document places a Prefix at the rule's base level instead of inside Filter, AWS answers HTTP 400 with the fixed sentence 'Base level prefix cannot be used in Lifecycle V2, prefixes are only supported in the Filter.' (no variable parts).
Emulator: answers HTTP 400 with the message 'Filter element can only be used in Lifecycle V2.' — the right status and code, a sentence naming the wrong element as the fault.
Why: the message is what a human operator and a message-matching client read to locate the offending element; the emulator points them at Filter when the fault is the base-level Prefix, so the document is edited in the wrong place.
Fix: the refusal wording in PutBucketLifecycleConfiguration's lifecycle-document validation — the base-level-prefix branch needs its own message, distinct from the Filter-placement branch.
Traces: s3-lifecycle-base-level-prefix-and-noncurrent-standard#task#4 (representative); cluster also covers #task#5, #task#6 and #task#7 of that fixture.

Cause 4 of 6: PutBucketNotificationConfiguration reports an over-long configuration Id as MalformedXML instead of InvalidArgument.
AWS: a notification configuration whose Id exceeds 255 characters is refused with HTTP 400 and an XML Error whose Code is the fixed token 'InvalidArgument', whose Message is the fixed sentence 'ID length exceeded allowed limit of 255', and which additionally carries ArgumentName — here the fixed member name 'Id' — and ArgumentValue, the offending Id copied from the request.
Emulator: answers HTTP 400 with Code 'MalformedXML' and Message 'The XML you provided was not well-formed or did not validate against our published schema', and emits neither ArgumentName nor ArgumentValue.
Why: the document is well-formed, so a client told it is malformed looks for a syntax fault that does not exist; it also loses ArgumentName/ArgumentValue, the only members that say which Id was too long.
Fix: PutBucketNotificationConfiguration's document validation and its error serializer — the Id length constraint must raise InvalidArgument with the ArgumentName/ArgumentValue members populated, not fall through to the generic MalformedXML branch.
Traces: s3-notification-documents-4#task#13.

Cause 5 of 6: PutBucketReplication reports a nonexistent destination bucket as MalformedXML instead of InvalidRequest.
AWS: a replication configuration whose Destination names a bucket that does not exist is refused with HTTP 400 and an XML Error whose Code is the fixed token 'InvalidRequest' and whose Message is the fixed sentence 'Destination bucket must exist.'
Emulator: answers HTTP 400 with Code 'MalformedXML' and Message 'The XML you provided was not well-formed or did not validate against our published schema'.
Why: the client is told its document is syntactically bad when the document is fine and the real fault is a missing destination bucket, so it never creates the destination bucket that would make the call succeed.
Fix: PutBucketReplication's validation in the s3 bucket-configuration handler — destination-bucket existence must be checked as a semantic step producing InvalidRequest, not folded into schema validation.
Traces: s3-replication-documents-refused-element-order#task#20 (representative); cluster also covers #task#21 of that fixture.

Cause 6 of 6: PutObjectTagging refuses a tagging document AWS accepts.
AWS: Smithy: PutObjectTagging takes a Tagging document and answers HTTP 200 with an empty body for a valid one. The recorded response is status 200 with an empty body.
Emulator: answers HTTP 400 with an XML Error whose Code is 'MalformedXML' and Message 'The XML you provided was not well-formed or did not validate against our published schema' — a false rejection.
Why: this is the opposite failure and the most disruptive: a perfectly legal tagging write never lands, so tags a client depends on for lifecycle rules, cost allocation and policy conditions are silently absent while the client sees a syntax error it cannot fix.
Fix: PutObjectTagging's Tagging-document parsing in the s3 object-tagging handler — its accepted-root/element set is too narrow and rejects a document the schema allows.
Traces: s3-wrong-document-roots-continued#task#12 (representative); cluster also covers #task#13 of that fixture.

## Evidence
Cause 1 — CreateBucket, fixture s3-create-bucket-document-elements-and-tag-values step task#8: expected 400, got 200; $ empty_body (expected {'Error': {'Code': 'MalformedXML', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema', ...}}, got {}); $headers.content-type missing (expected 'application/xml'). 3 steps affected.
Cause 2 — PutBucketLifecycleConfiguration, fixture s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes step task#43: expected 400, got 200; $ empty_body (expected {'Error': {'Code': 'InvalidRequest', 'Message': 'The algorithm type you specified in x-amz-checksum- header is invalid.', ...}}); $headers.content-type missing. 12 steps affected.
Cause 3 — PutBucketLifecycleConfiguration, fixture s3-lifecycle-base-level-prefix-and-noncurrent-standard step task#4: status 400 both sides; $.Error.Message expected 'Base level prefix cannot be used in Lifecycle V2, prefixes are only supported in the Filter.', got 'Filter element can only be used in Lifecycle V2.'. 4 steps affected.
Cause 4 — PutBucketNotificationConfiguration, fixture s3-notification-documents-4 step task#13: status 400 both sides; $.Error.Code expected 'InvalidArgument', got 'MalformedXML'; $.Error.Message expected 'ID length exceeded allowed limit of 255', got 'The XML you provided was not well-formed or did not validate against our published schema'; $.Error.ArgumentName expected 'Id', got None; $.Error.ArgumentValue expected the over-long Id from the request, got None.
Cause 5 — PutBucketReplication, fixture s3-replication-documents-refused-element-order step task#20: status 400 both sides; $.Error.Code expected 'InvalidRequest', got 'MalformedXML'; $.Error.Message expected 'Destination bucket must exist.', got 'The XML you provided was not well-formed or did not validate against our published schema'. 2 steps affected.
Cause 6 — PutObjectTagging, fixture s3-wrong-document-roots-continued step task#12: expected 200, got 400; $ value_mismatch (expected {}, got {'Error': {'Code': 'MalformedXML', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema', ...}}). 2 steps affected.

## Steps to Reproduce
1. Cause 1: PUT /{bucket} with a CreateBucketConfiguration body whose elements do not validate. Expect 400 + XML MalformedXML; observe 200 with an empty body.
2. Cause 2: PUT /{bucket}?lifecycle with an x-amz-checksum-<alg> header naming an unsupported algorithm. Expect 400 InvalidRequest 'The algorithm type you specified in x-amz-checksum- header is invalid.'; observe 200.
3. Cause 3: PUT /{bucket}?lifecycle with a V2 rule carrying a base-level Prefix. Expect the base-level-prefix sentence; observe the Filter sentence.
4. Cause 4: PUT /{bucket}?notification with a configuration Id longer than 255 characters. Expect 400 InvalidArgument with ArgumentName 'Id' and ArgumentValue; observe 400 MalformedXML with neither member.
5. Cause 5: PUT /{bucket}?replication naming a Destination bucket that does not exist. Expect 400 InvalidRequest 'Destination bucket must exist.'; observe 400 MalformedXML.
6. Cause 6: PUT /{bucket}/{key}?tagging with a valid Tagging document. Expect 200 with an empty body; observe 400 MalformedXML.
7. Or replay the fixtures/steps listed in the evidence.
