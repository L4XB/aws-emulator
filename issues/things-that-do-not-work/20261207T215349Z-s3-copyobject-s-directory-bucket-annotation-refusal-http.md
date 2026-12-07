Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded|run#19|AssertionError|assert implicit == _REFUSED, f"a copy with no annotation directive gave {implicit!r}"
Issue-Key: s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected|run#21|AssertionError|assert got == (501, "NotImplemented", "Annotations are not supported for S3 directory buckets."), (
Issue-Commit: f2b243562c92f3697f8f442c2d8ef57640aefeb4

# s3: CopyObject's directory-bucket annotation refusal (HTTP 501 NotImplemented) carries the object-annotation operations' sentence instead of AWS's CopyObject wording (1 cause)

> _Note: this issue was identified against the code base at commit `f2b243562c92f3697f8f442c2d8ef57640aefeb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
One net-new root cause in the s3 emulator's CopyObject refusal path. This bundle has 1 cause; it must be closed.

Cause 1 of 1: a CopyObject that would carry a source object's annotations into a directory bucket is refused with the right status and the right error code, but with the message AWS words for the four OBJECT-ANNOTATION operations instead of the message AWS words for this copy refusal.
Failing check ids: s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded, s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected

AWS: Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) models CopyObject as PUT /{Bucket}/{Key+} with member AnnotationDirective bound to the header x-amz-object-annotation-directive, enum AnnotationDirective = COPY | EXCLUDE. Its documentation (CopyObjectRequest$AnnotationDirective) states "If this header isn't specified, COPY is the default behavior" and, for the destination kind at issue: "For directory buckets, annotations are not supported. Use EXCLUDE to copy objects to directory buckets without errors. If you specify COPY for a directory bucket, the request returns HTTP 501 (Not Implemented)." The recorded refusal for a copy of an annotated source object into a directory bucket (a `<stem>--<zone-id>--x-s3` name) is HTTP 501, Error.Code "NotImplemented", Error.Message "Annotations are not supported for S3 directory buckets." — the whole sentence is fixed text, it interpolates nothing from the request or from state (no bucket name, key, directive value or annotation name). It is returned both for the DEFAULT (no directive sent, i.e. COPY) and for an explicit AnnotationDirective=COPY, nothing is written at the destination key (a subsequent HeadObject/GetObject answers 404 NoSuchKey), the source object's annotations are left intact, and the same copy with AnnotationDirective=EXCLUDE lands the source bytes.

Note that this sentence is NOT the one AWS uses when the four object-annotation operations themselves (PutObjectAnnotation / GetObjectAnnotation / ListObjectAnnotations / DeleteObjectAnnotation) are addressed at a directory bucket: there AWS answers 501 NotImplemented "This bucket does not support Object Annotation." (that error class is the subject of the resolved issue 20261204T235753Z-s3-2-net-new-annotation-refusal-wording-causes.md, Cause 2). AWS words the two refusals differently; the emulator serves one sentence for both.

Emulator: the status (501) and the code (NotImplemented) are right, but the message served is the annotation operations' sentence: "This bucket does not support Object Annotation." Replay: AssertionError: a copy with no annotation directive gave ('NotImplemented', 'This bucket does not support Object Annotation.', 501); and AssertionError: copying annotations into a directory bucket answered (501, 'NotImplemented', 'This bucket does not support Object Annotation.'). Both checks fail at the message comparison, so everything the checks grade AFTER that assertion (the destination key staying absent, the EXCLUDE copy landing the bytes, the source annotations surviving) is unverified rather than reported as correct.

Why: a client that branches on, logs, or asserts the documented refusal text of a copy gets a sentence that describes a different error class — a bucket-capability statement about the Object Annotation API — rather than AWS's statement about the copy and its remedy (use EXCLUDE). Code and status agree, so the divergence is invisible to a client that only inspects those and silently wrong for every client, test or operator that reads the message; and the two refusal classes become indistinguishable by message, which AWS keeps distinct.

Fix: the directory-bucket annotation guard in CopyObject's handler. It currently returns the shared constant `crate::service::directory_bucket::ANNOTATIONS_UNSUPPORTED_MESSAGE` — the constant the four annotation handlers answer with — so the two error classes cannot carry different sentences. CopyObject's refusal needs its own fixed sentence, with the annotation operations' constant left as the annotation operations' message; status (NOT_IMPLEMENTED_STATUS) and code (NOT_IMPLEMENTED_CODE) are already correct and the predicate that decides to refuse (destination is a directory bucket AND the directive copies annotations AND either the directive was stated or the source carries annotations) is not reported as diverging.

Traces: s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded (assertion at check_s3_copy_annotated_object_into_directory_bucket_rejected_unless_excluded.py line 113) and s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected (assertion at check_s3_copy_object_into_a_directory_bucket_with_the_copy_annotation_directive_rejected.py line 103). Emulator site: services/service-com-amazonaws-s3-amazons3/src/ops/copy_object.rs lines 1299-1314 (the comment at 1299-1302 states the choice to reuse the annotation operations' one sentence; the refusal is raised at 1309-1313).

## Evidence
Behavioral suite (service s3), 2 failing checks, identical divergence.

Check 1 — s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected
Request: PutObject a key into a general-purpose bucket, PutObjectAnnotation on it, create a directory bucket (CreateBucketConfiguration={"Location":{"Type":"AvailabilityZone","Name":<zone-id>},"Bucket":{"Type":"Directory","DataRedundancy":"SingleAvailabilityZone"}}), then CopyObject into the directory bucket with AnnotationDirective="COPY".
Expected (recorded AWS): HTTP 501, Error.Code "NotImplemented", Error.Message "Annotations are not supported for S3 directory buckets." (entirely fixed text).
Actual (emulator): HTTP 501, Error.Code "NotImplemented", Error.Message "This bucket does not support Object Annotation."
Replay line: AssertionError: copying annotations into a directory bucket answered (501, 'NotImplemented', 'This bucket does not support Object Annotation.')

Check 2 — s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded
Request: the same setup, then CopyObject into the directory bucket with NO AnnotationDirective at all (the modeled default, COPY).
Expected (recorded AWS): HTTP 501, Error.Code "NotImplemented", Error.Message "Annotations are not supported for S3 directory buckets."
Actual (emulator): ('NotImplemented', 'This bucket does not support Object Annotation.', 501)
Replay line: AssertionError: a copy with no annotation directive gave ('NotImplemented', 'This bucket does not support Object Annotation.', 501)

Model citation: CopyObjectRequest$AnnotationDirective (x-amz-object-annotation-directive, COPY | EXCLUDE) — "For directory buckets, annotations are not supported. Use EXCLUDE to copy objects to directory buckets without errors. If you specify COPY for a directory bucket, the request returns HTTP 501 (Not Implemented)."

In both checks the HTTP status and the error code already match AWS; only the message diverges, and the message is a requirement. The message the emulator serves is the sentence AWS reserves for the object-annotation operations addressed at a directory bucket.

## Steps to Reproduce
1. Boot the emulator. CreateBucket a general-purpose bucket (add CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. PutObject a key into it, then PutObjectAnnotation on that key (any AnnotationName/AnnotationPayload).
3. CreateBucket a directory bucket named <stem>--<zone-id>--x-s3 with CreateBucketConfiguration={"Location":{"Type":"AvailabilityZone","Name":<zone-id>},"Bucket":{"Type":"Directory","DataRedundancy":"SingleAvailabilityZone"}}.
4. CopyObject(Bucket=<directory bucket>, Key="with-annotations.csv", CopySource={general-purpose bucket, annotated key}, AnnotationDirective="COPY") — and repeat with the directive omitted entirely.
5. Observe HTTP 501 / NotImplemented with Message "This bucket does not support Object Annotation."; AWS answers "Annotations are not supported for S3 directory buckets." for both forms.
6. Confirm the refusal still writes nothing (GetObject on the destination key answers 404 NoSuchKey), that the same copy with AnnotationDirective="EXCLUDE" lands the source bytes, and that PutObjectAnnotation/Get/List/DeleteObjectAnnotation on a directory bucket keep answering "This bucket does not support Object Annotation." — the two sentences must stay distinct.
7. Re-replay s3.copy-annotated-object-into-directory-bucket-rejected-unless-excluded and s3.copy-object-into-a-directory-bucket-with-the-copy-annotation-directive-rejected.
