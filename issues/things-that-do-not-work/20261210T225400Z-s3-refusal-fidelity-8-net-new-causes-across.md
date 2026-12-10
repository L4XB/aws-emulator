Issue-Source: trace-sweep-divergence
Issue-Trace: s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum s3-head-object-request-payer-and-checksum-mode-outside-their-enums s3-copy-from-an-archived-source-refused-while-a-live-source-copies s3-x2x-overlap-and-id-rules-for-one-function
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UploadPart|4xx->2xx|$.Error
Issue-Key: s3|UploadPart|4xx->2xx|$headers.content-type
Issue-Key: s3|UploadPart|4xx->2xx|status
Issue-Key: s3|ListParts|2xx->2xx|$.ListPartsResult.NextPartNumberMarker
Issue-Key: s3|PutObjectAnnotation|4xx->2xx|$.Error
Issue-Key: s3|PutObjectAnnotation|4xx->2xx|status
Issue-Key: s3|GetObjectAnnotation|4xx->2xx|$
Issue-Key: s3|GetObjectAnnotation|4xx->2xx|$headers.content-type
Issue-Key: s3|GetObjectAnnotation|4xx->2xx|status
Issue-Key: s3|HeadObject|4xx->4xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.StorageClass
Issue-Key: s3|GetObject|4xx->4xx|$.Error.StorageClass
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Message
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 13686f85156bbefbcb85caee3793a23bfd992dc6

# s3 refusal fidelity: 8 net-new causes across checksum-algorithm validation, refusal status and error-envelope members

> _Note: this issue was identified against the code base at commit `13686f85156bbefbcb85caee3793a23bfd992dc6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadPart

## Description
8 net-new root causes from the replay of simparity-wire-aws-v1, bundled because they share one fault family on the s3 service: a request AWS refuses is not refused the same way by the emulator — the refusal is absent altogether, carries the wrong HTTP status, or omits / mis-fills the contextual members of the error envelope. A fixer MUST close all eight causes before submitting. All eight are net-new: no open issue carries their replay key.

Cause 1 of 8: UploadPart accepts an x-amz-sdk-checksum-algorithm value that names no supported algorithm.
AWS:      Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) models UploadPart input member ChecksumAlgorithm -> enum com.amazonaws.s3#ChecksumAlgorithm with values CRC32, CRC32C, SHA1, SHA256, CRC64NVME, SHA512, MD5, XXHASH64, XXHASH3, XXHASH128, bound to the request header x-amz-sdk-checksum-algorithm, and the operation carries httpChecksum{requestAlgorithmMember: ChecksumAlgorithm}. The recorded response for a value outside that enum is HTTP 400 with Content-Type application/xml and an Error document whose Code is InvalidRequest and whose Message is 'Value for x-amz-sdk-checksum-algorithm header is invalid.' — that sentence is wholly fixed text with no variable part (it does not echo the offending value); only RequestId and HostId are per-run values. The refusal stands even though a valid checksum of a supported algorithm is also present on the request, and no part is stored.
Emulator: the header is never checked against the enum. The request is applied and answered HTTP 200 with no Error document and no application/xml content-type (replay detail: 'status: expected 400, got 200 / $.Error: missing / $headers.content-type: missing (expected application/xml, got None)').
Why:      a client whose SDK or proxy sends a mistyped or unsupported algorithm hint has its part accepted with no integrity check performed and no error, exactly where it believes it asked for one; it cannot discover server-side that its checksum configuration is wrong.
Fix:      the UploadPart handler's request-validation step (the shared x-amz-sdk-checksum-algorithm header parser these S3 operations use) must reject a value outside the ChecksumAlgorithm enum with HTTP 400 InvalidRequest 'Value for x-amz-sdk-checksum-algorithm header is invalid.' before any state is mutated.
Note:     the open behavioral issue 20261209T095855Z-s3-2-net-new-causes-an-x-amz.md reports this same unvalidated header for DeleteObjects, PutBucketCors, PutBucketPolicy, PutBucketTagging and PutObjectTagging. It does NOT cover UploadPart or PutObjectAnnotation and carries no wire replay key, so Causes 1-4 here are filed separately.
Traces:   s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums#task#4

Cause 2 of 8: the multipart upload's part list reports a part that AWS never accepted.
AWS:      Smithy models ListParts output members PartNumberMarker / NextPartNumberMarker (both string, paginated{inputToken: PartNumberMarker, outputToken: NextPartNumberMarker, items: Parts}). Because the preceding UploadPart was refused (Cause 1), the upload holds zero parts and the recorded ListParts answers NextPartNumberMarker '0' with no Part entries. The requirement is that NextPartNumberMarker is the highest part number actually stored for the upload, i.e. '0' when nothing was stored.
Emulator: ListParts answers HTTP 200 with NextPartNumberMarker '1' (replay detail: "$.ListPartsResult.NextPartNumberMarker: value_mismatch (expected '0', got '1')") — the part the emulator wrongly accepted in Cause 1 is enumerated.
Why:      a client that resumes or verifies a multipart upload by paging ListParts sees a part that does not exist on AWS, and a resume loop that starts from NextPartNumberMarker skips the part number it still has to upload, so CompleteMultipartUpload later fails or assembles the wrong bytes.
Fix:      downstream of Cause 1 — the UploadPart handler must not write the part into multipart-upload state when the request is refused; ListParts' state read then reports the correct marker. Verify this cause by re-replaying the step after Cause 1 is fixed.
Traces:   s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums#task#5

Cause 3 of 8: PutObjectAnnotation accepts an x-amz-sdk-checksum-algorithm value outside the enum.
AWS:      Smithy models PutObjectAnnotation input member ChecksumAlgorithm -> enum ChecksumAlgorithm on header x-amz-sdk-checksum-algorithm, and models InvalidRequest (httpError 400) among the operation's errors. The recorded response for a value outside the enum is HTTP 400, error code InvalidRequest, message 'Value for x-amz-sdk-checksum-algorithm header is invalid.' (wholly fixed text; RequestId/HostId are per-run), and the annotation is NOT created.
Emulator: HTTP 200 with no Error document — the annotation write is applied (replay detail: 'status: expected 400, got 200 / $.Error: missing').
Why:      same as Cause 1, and worse here because the accepted write mutates durable annotation state the client believes was rejected.
Fix:      the PutObjectAnnotation handler's request-validation step must apply the same ChecksumAlgorithm-enum check before any annotation state is written.
Traces:   s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum#task#3

Cause 4 of 8: GetObjectAnnotation serves an annotation payload where AWS answers 404 NoSuchAnnotation.
AWS:      Smithy models error com.amazonaws.s3#NoSuchAnnotation as a client error with httpError 404, documented 'The specified annotation does not exist on this object.' Because the PutObjectAnnotation of Cause 3 was refused, the annotation does not exist and the recorded GetObjectAnnotation answers HTTP 404, Content-Type application/xml, with an Error document: Code NoSuchAnnotation, Message 'The specified annotation does not exist.' and an AnnotationName member. The Message sentence is fixed text; the AnnotationName member's value is the annotationName taken from the request (the recording's 'digest-a' is that request's value filling the template, not part of it). RequestId/HostId are per-run.
Emulator: HTTP 200 with Content-Type application/octet-stream and the annotation payload bytes as the body (replay detail: "status: expected 404, got 200 / $: type_mismatch (expected {'Error': {'Code': 'NoSuchAnnotation', ...}}, got 'payload one') / $headers.content-type: value_mismatch (expected 'application/xml', got 'application/octet-stream')").
Why:      a client that probes for an annotation to decide whether to create it reads a payload that AWS says does not exist, so it skips the write and then operates on data that is absent in production.
Fix:      downstream of Cause 3 — no annotation may exist after a refused PutObjectAnnotation; additionally the GetObjectAnnotation handler must serialize the absent-annotation case as 404 NoSuchAnnotation with the AnnotationName member set from the request, Content-Type application/xml.
Traces:   s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum#task#4

Cause 5 of 8: a HeadObject refusal carries HTTP 400 where AWS answers 404.
AWS:      Smithy models HeadObject's only error as com.amazonaws.s3#NotFound, and the model's httpError 400 on that shape is flagged httpErrorDefaulted:true — it is Smithy's default, not S3's wire status. The recorded wire answer for this HEAD refusal is HTTP 404 with an empty body (HEAD carries no error document, so the status IS the whole refusal).
Emulator: HTTP 400 (replay detail: 'status: expected 404, got 400').
Why:      every SDK and cache maps a HEAD on an object to 'absent' from 404 and to 'bad request' from 400. A client probing for existence with HeadObject treats 400 as a client bug rather than a missing object, so exists/not-exists branches, conditional-write guards and CloudFront/ALB origin behaviour all take the wrong path.
Fix:      the HeadObject handler's error serializer must emit the refusal with S3's wire status 404 instead of the Smithy-defaulted 400.
Hypothesis: the serializer reads the defaulted httpError off the NotFound shape rather than S3's documented HEAD status.
Traces:   s3-head-object-request-payer-and-checksum-mode-outside-their-enums#task#7

Cause 6 of 8: CopyObject's archived-source refusal omits the StorageClass member of the error envelope.
AWS:      Smithy models the InvalidObjectState error (client, httpError 403) with members StorageClass -> enum StorageClass and AccessTier -> IntelligentTieringAccessTier, documented 'Object is archived and inaccessible until restored... before you can retrieve the object you must first restore a copy using RestoreObject. Otherwise, this operation returns an InvalidObjectState error.' The recorded 403 refusal of a copy whose source object is archived carries the StorageClass member naming the source object's storage class; that value is taken from the object's state (the recording's GLACIER is that object's value, not a constant).
Emulator: the 403 is answered but the Error document has no StorageClass member (replay detail: "$.Error.StorageClass: missing (expected 'GLACIER', got None)").
Why:      InvalidObjectState's whole purpose is telling the client WHICH archive tier the object sits in, because that decides the RestoreObject parameters (and whether a restore is possible at all). With the member dropped, a client-side restore-and-retry handler cannot choose a retrieval tier and either fails or guesses.
Fix:      the CopyObject handler's error serializer for InvalidObjectState must populate StorageClass from the source object's stored storage class (and AccessTier where the object is Intelligent-Tiering).
Traces:   s3-copy-from-an-archived-source-refused-while-a-live-source-copies#task#6

Cause 7 of 8: GetObject's archived-object refusal omits the same StorageClass member.
AWS:      Smithy binds InvalidObjectState (httpError 403) to GetObject as well; the recorded 403 for a read of an archived object carries StorageClass set from the object's storage class, same template as Cause 6.
Emulator: 403 with no StorageClass member in the Error document (replay detail: "$.Error.StorageClass: missing (expected 'GLACIER', got None)").
Why:      same as Cause 6 on the read path: a reader cannot tell the archive tier it must restore from.
Fix:      the GetObject handler's InvalidObjectState serializer — share the envelope builder with CopyObject so both paths emit StorageClass/AccessTier.
Traces:   s3-copy-from-an-archived-source-refused-while-a-live-source-copies#task#9

Cause 8 of 8: PutBucketNotificationConfiguration refuses an overlapping configuration with the wrong rule, message and contextual members.
AWS:      Smithy models PutBucketNotificationConfiguration (PUT /{Bucket}?notification, payload NotificationConfiguration, required). The recorded refusal for two configurations on the same bucket that share a common event type is HTTP 400 with Code InvalidArgument and Message 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', plus ArgumentName 'Event' and ArgumentValue naming the overlapping event types as a comma-and-space joined list (the recording's 's3:ObjectCreated:*, s3:ObjectCreated:Put' is that request's values filling the template). The Message sentence and the ArgumentName literal 'Event' are fixed text; ArgumentValue is built from the request's event types. AWS applies the shared-event-type rule here — not a prefix/suffix filter-overlap rule.
Emulator: HTTP 400 with a different diagnosis: Message 'Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.', ArgumentName 'FilterRule', and no ArgumentValue at all (replay detail lists all three keys: $.Error.Message value_mismatch, $.Error.ArgumentName value_mismatch (expected 'Event', got 'FilterRule'), $.Error.ArgumentValue missing).
Why:      the client is told its FILTER rules collide when the actual problem is two configurations claiming the same event type, and the ArgumentValue that would name the colliding events is absent — so an operator or an IaC tool fixing the configuration edits the wrong element and the write keeps failing.
Fix:      PutBucketNotificationConfiguration's validation: run the shared-common-event-type overlap check and emit InvalidArgument with AWS's sentence, ArgumentName 'Event' and ArgumentValue set to the overlapping event types from the request, keeping the distinct prefix/suffix ambiguity check for the case it actually describes.
Traces:   s3-x2x-overlap-and-id-rules-for-one-function#task#9

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 415 fixtures replayed, 4507 steps, 4464 passed (99.0%), 35 mismatched; emulator_up true, bootstrap_signal false (/__admin/health answered 200 and the data listener accepted), so S3 answered every call. All eight causes below are verdict=mismatch clusters with empty stub_path and empty owned_by.

Cause 1 — s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums#task#4, UploadPart:
  expected 400, actual 200
  $.Error: missing (expected {'Code': 'InvalidRequest', 'Message': 'Value for x-amz-sdk-checksum-algorithm header is invalid.', 'RequestId': '<shaped-not-asserted>', 'HostId': '<shaped-not-asserted>'}, got None)
  $headers.content-type: missing (expected 'application/xml', got None)

Cause 2 — s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums#task#5, ListParts (200 vs 200):
  $.ListPartsResult.NextPartNumberMarker: value_mismatch (expected '0', got '1')

Cause 3 — s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum#task#3, PutObjectAnnotation:
  expected 400, actual 200
  $.Error: missing (expected {'Code': 'InvalidRequest', 'Message': 'Value for x-amz-sdk-checksum-algorithm header is invalid.', ...}, got None)

Cause 4 — s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum#task#4, GetObjectAnnotation:
  expected 404, actual 200
  $: type_mismatch (expected {'Error': {'Code': 'NoSuchAnnotation', 'Message': 'The specified annotation does not exist.', 'AnnotationName': 'digest-a', 'RequestId': '<shaped-not-asserted>', 'HostId': '<shaped-not-asserted>'}}, got 'payload one')
  $headers.content-type: value_mismatch (expected 'application/xml', got 'application/octet-stream')

Cause 5 — s3-head-object-request-payer-and-checksum-mode-outside-their-enums#task#7, HeadObject:
  status: expected 404, got 400

Cause 6 — s3-copy-from-an-archived-source-refused-while-a-live-source-copies#task#6, CopyObject (403 vs 403):
  $.Error.StorageClass: missing (expected 'GLACIER', got None)

Cause 7 — s3-copy-from-an-archived-source-refused-while-a-live-source-copies#task#9, GetObject (403 vs 403):
  $.Error.StorageClass: missing (expected 'GLACIER', got None)

Cause 8 — s3-x2x-overlap-and-id-rules-for-one-function#task#9, PutBucketNotificationConfiguration (400 vs 400):
  $.Error.Message: value_mismatch (expected 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', got 'Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.')
  $.Error.ArgumentName: value_mismatch (expected 'Event', got 'FilterRule')
  $.Error.ArgumentValue: missing (expected 's3:ObjectCreated:*, s3:ObjectCreated:Put', got None)

Bucket names, object keys, annotation names, storage-class values, request ids and host ids in the expectations above are per-run/per-request values filling the templates; the statuses, error codes, fixed message text and the presence of the named members are the requirements.

## Steps to Reproduce
0. git clone the repo, build and boot the emulator from that checkout, then replay the simparity-wire-aws-v1 wire corpus.

Cause 1 + 2 (fixture s3-upload-part-checksum-algorithm-and-request-payer-outside-their-enums):
1. CreateBucket, CreateMultipartUpload on a key.
2. Send UploadPart for partNumber 1 with a valid x-amz-checksum-crc32 but with x-amz-sdk-checksum-algorithm rewritten to a value outside the ChecksumAlgorithm enum just before signing.
3. Observe HTTP 200 and no Error document; expected HTTP 400, Content-Type application/xml, Code InvalidRequest, Message 'Value for x-amz-sdk-checksum-algorithm header is invalid.'.
4. ListParts for that uploadId and observe NextPartNumberMarker '1'; expected '0' with no Part entries.

Cause 3 + 4 (fixture s3w-put-object-annotation-checksum-algorithm-and-request-payer-outside-enum):
5. PutObject a key, then PutObjectAnnotation with annotationName set and x-amz-sdk-checksum-algorithm outside the enum. Observe HTTP 200; expected HTTP 400 InvalidRequest with the same sentence and no annotation created.
6. GetObjectAnnotation for that annotationName and observe HTTP 200, application/octet-stream and the payload bytes; expected HTTP 404, application/xml, Code NoSuchAnnotation, Message 'The specified annotation does not exist.', AnnotationName equal to the requested name.

Cause 5 (fixture s3-head-object-request-payer-and-checksum-mode-outside-their-enums):
7. Issue the fixture's HeadObject refusal step and observe HTTP 400; expected HTTP 404 with an empty body.

Cause 6 + 7 (fixture s3-copy-from-an-archived-source-refused-while-a-live-source-copies):
8. Put an object and transition it to an archive storage class, then CopyObject from it and GetObject it.
9. Observe HTTP 403 whose Error document has no StorageClass member; expected the InvalidObjectState envelope to carry StorageClass naming the source object's archive storage class.

Cause 8 (fixture s3-x2x-overlap-and-id-rules-for-one-function):
10. PutBucketNotificationConfiguration with two configurations for one function that share a common event type (e.g. a wildcard created-event and a specific created-event).
11. Observe HTTP 400 with the prefix/suffix-ambiguity sentence, ArgumentName 'FilterRule' and no ArgumentValue; expected Message 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', ArgumentName 'Event', ArgumentValue listing the overlapping event types.

12. Re-replay all eight listed fixture steps to confirm the fix.
