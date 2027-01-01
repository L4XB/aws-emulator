Issue-Source: trace-sweep-divergence
Issue-Trace: s3-explicit-deny-on-object-and-multipart-operations
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-explicit-deny-on-object-and-multipart-operations
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UploadPart|4xx->2xx|$.Error
Issue-Key: s3|UploadPart|4xx->2xx|$headers.content-type
Issue-Key: s3|UploadPart|4xx->2xx|status
Issue-Related: 20270101T232401Z-s3-conditional-deletes-and-multipart-completion-checksums-are.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: eafb8f8b8338890333dc14e39ae5c728a4948947

# s3 explicit-deny bucket policies are not applied to multipart upload writes

> _Note: this issue was identified against the code base at commit `eafb8f8b8338890333dc14e39ae5c728a4948947`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadPart

## Description
A resource-based bucket policy carrying an explicit Deny for s3:PutObject is enforced on direct object writes but not on the multipart write path: both the part upload and the completion succeed where AWS denies them. 2 causes, one missing authorization call-site each.

Cause 1 of 2: UploadPart is not denied by an explicit Deny on s3:PutObject.
AWS: Smithy: UploadPart, http {method: PUT, uri: /{Bucket}/{Key+}} — it is authorized as s3:PutObject, so a bucket policy statement with Effect Deny for that action covers it. AWS answers HTTP 403 with Content-Type: application/xml and an XML Error whose Code is the fixed token 'AccessDenied' and whose Message follows AWS's explicit-deny template: 'User: <principal-arn> is not authorized to perform: <action> on resource: "<resource-arn>" with an explicit deny in a resource-based policy'. The fixed text is 'User: ', ' is not authorized to perform: ', ' on resource: ' and ' with an explicit deny in a resource-based policy'; the principal ARN, the action token (s3:PutObject) and the quoted bucket/key resource ARN are taken from the request and the evaluated policy. RequestId/HostId are per-run values.
Emulator: answers HTTP 200 with no Error element and no application/xml content-type — the part is stored.
Why: a client or a security test that verifies a Deny policy actually blocks uploads sees it hold for PutObject but silently not hold for the multipart path, which is the path every large upload takes — so a bucket believed to be write-protected is writable in production in exactly the case that matters most.
Fix: the authorization call-site in UploadPart's handler — the bucket-policy evaluation that PutObject performs is not invoked for part uploads; it must run with action s3:PutObject and serialize the XML AccessDenied refusal.
Traces: s3-explicit-deny-on-object-and-multipart-operations#task#13.

Cause 2 of 2: CompleteMultipartUpload is not denied by an explicit Deny on s3:PutObject.
AWS: Smithy: CompleteMultipartUpload, http {method: POST, uri: /{Bucket}/{Key+}} — likewise authorized as s3:PutObject. AWS answers HTTP 403 with the same XML Error: Code 'AccessDenied' and the same explicit-deny message template described in Cause 1, with the principal ARN, action and quoted resource ARN taken from the request and policy.
Emulator: answers HTTP 200 with the completion result and no Error element — the object is materialized under a policy that denies writing it.
Why: even if the part uploads were blocked, completion is the step that creates the object; leaving it unauthorized means a denied principal can still land an object in the bucket, so the policy provides no protection at all for multipart writes.
Fix: the authorization call-site in CompleteMultipartUpload's handler — the same bucket-policy evaluation must run before the assembled object is committed.
Traces: s3-explicit-deny-on-object-and-multipart-operations#task#15.

## Evidence
Cause 1 — UploadPart, fixture s3-explicit-deny-on-object-and-multipart-operations step task#13: expected 403, got 200; $.Error missing (expected {'Code': 'AccessDenied', 'Message': 'User: <principal-arn> is not authorized to perform: s3:PutObject on resource: "<bucket/key arn>" with an explicit deny in a resource-based policy', ...}, got None); $headers.content-type missing (expected 'application/xml', got None).
Cause 2 — CompleteMultipartUpload, fixture s3-explicit-deny-on-object-and-multipart-operations step task#15: expected 403, got 200; $.Error missing (expected the same AccessDenied code and explicit-deny message, got None).

## Steps to Reproduce
1. Create a bucket and PutBucketPolicy a statement with Effect Deny, Action s3:PutObject, Resource arn:aws:s3:::<bucket>/* for the calling principal.
2. POST /{bucket}/{key}?uploads to start a multipart upload.
3. Cause 1: PUT /{bucket}/{key}?partNumber=1&uploadId=... . Expect 403 + XML AccessDenied with the explicit-deny sentence; observe 200 and the part stored.
4. Cause 2: POST /{bucket}/{key}?uploadId=... to complete. Expect the same 403 AccessDenied; observe 200 and the object created.
5. Or replay the fixture steps listed in the evidence.
