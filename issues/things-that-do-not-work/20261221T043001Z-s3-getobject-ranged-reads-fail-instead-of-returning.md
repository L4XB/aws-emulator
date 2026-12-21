Issue-Source: trace-sweep-divergence
Issue-Trace: s3-cors-documents-and-origin-reads
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-cors-documents-and-origin-reads s3-customer-key-multipart-parts-and-completion s3-newer-checksum-algorithms-on-writes-reads-and-uploads
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.cache-control
Issue-Key: s3|GetObject|2xx->4xx|$headers.content-range
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-object-reads-carrying-an-origin-header-are.md
Issue-Related: 20261217T210340Z-s3-object-reads-replication-and-acl-refusals-answer.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# S3 GetObject ranged reads fail instead of returning 206

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Three causes in the GetObject read path: a Range request that AWS answers with 206 Partial Content and the object's bytes is instead answered with an error, in three different preceding-state situations. All three are service s3 in GetObject; a fixer must close all three.

Cause 1 of 3: a ranged read carrying CORS origin headers is rejected as an unknown access key.
AWS: Smithy: GetObject http GET /{Bucket}/{Key+}, Range an httpHeader member, output ContentRange -> 'Content-Range' and AcceptRanges -> 'accept-ranges'; modeled errors are only InvalidObjectState(403) and NoSuchKey(404). A valid, signed ranged GET on an existing object in a bucket with a CORS configuration returns 206 with the requested byte range as the body, Content-Type of the stored object, accept-ranges 'bytes', a Content-Range of the form 'bytes <first>-<last>/<total>', and the access-control-* / vary response headers derived from the matching CORS rule (allow-origin echoing the request's Origin, allow-credentials 'true' when the rule allows it, max-age the rule's MaxAgeSeconds).
Emulator: answers 403 with Error.Code 'InvalidAccessKeyId' / 'The AWS Access Key Id you provided does not exist in our records.' and an application/xml body, with none of the CORS or range headers. Hypothesis: the request's signature is recomputed over the Origin/access-control request headers, so the emulator's credential lookup for an otherwise identical request fails only when those headers are present.
Why: a browser client reading a byte range through CORS gets an authentication failure for correctly signed credentials — the read is impossible and the error misdirects the user to their keys.
Fix: GetObject's request authentication/CORS handling (the signing input must not include the CORS request headers) and the CORS response-header emission on the object read path.
Traces: s3-cors-documents-and-origin-reads#task#17.

Cause 2 of 3: a ranged read of an SSE-C multipart object after CompleteMultipartUpload answers 404.
AWS: once a multipart upload completes, the assembled object is readable: a ranged GET supplying the matching SSE-C algorithm and key returns 206 with the range's bytes, accept-ranges 'bytes', a 'bytes <first>-<last>/<total>' Content-Range, the stored Content-Type, x-amz-server-side-encryption-customer-algorithm echoing the request's algorithm, x-amz-server-side-encryption-customer-key-MD5 echoing the key MD5, and x-amz-mp-parts-count set to the number of parts the object was assembled from.
Emulator: answers 404 Error.Code 'NoSuchKey' / 'The specified key does not exist.' — the completed multipart object was never materialised as a readable object, so none of those headers appear.
Why: every SSE-C multipart upload is unreadable after completion; the client's upload appears to succeed and the data is then unreachable.
Fix: the CompleteMultipartUpload handler's state write (the assembled object must be stored under the key) and GetObject's parts-count/SSE-C header emission.
Traces: s3-customer-key-multipart-parts-and-completion#task#21.

Cause 3 of 3: a ranged conditional read of an object written with a newer checksum algorithm fails its precondition.
AWS: GetObject's IfMatch httpHeader is compared against the object's current ETag; when it matches, the ranged read returns 206 with the range's bytes and the usual range/encryption headers. Choosing a newer checksum algorithm on the write (x-amz-sdk-checksum-algorithm / the ChecksumXXHASH*, CRC64NVME, SHA512 members in the model) does not change the object's ETag semantics.
Emulator: answers 412 Error.Code 'PreconditionFailed' / 'At least one of the pre-conditions you specified did not hold' with Condition 'If-Match' — it computes an ETag for such an object that does not equal the one it reported on the write.
Why: a client using If-Match for optimistic concurrency can never read back an object it just wrote with one of these algorithms; the read fails permanently rather than transiently.
Fix: the object-state ETag computation for writes using the newer checksum algorithms, and GetObject's If-Match evaluation against it.
Traces: s3-newer-checksum-algorithms-on-writes-reads-and-uploads#task#35.

## Evidence
Cause 1 - expected 206 with the object's byte range as body, Content-Type of the stored object, accept-ranges 'bytes', Content-Range 'bytes <first>-<last>/<total>', access-control-allow-origin echoing the request Origin, access-control-allow-credentials 'true', access-control-max-age from the CORS rule, vary, etag, last-modified; got 403 application/xml with Error.Code 'InvalidAccessKeyId' / 'The AWS Access Key Id you provided does not exist in our records.' and none of those headers.
Cause 2 - expected 206 with the range's bytes, accept-ranges 'bytes', Content-Range 'bytes <first>-<last>/<total>', x-amz-server-side-encryption-customer-algorithm 'AES256', x-amz-server-side-encryption-customer-key-md5 echoing the request key MD5, x-amz-mp-parts-count = part count; got 404 'NoSuchKey' / 'The specified key does not exist.'.
Cause 3 - expected 206 with the range's bytes and the range/encryption headers; got 412 'PreconditionFailed' / 'At least one of the pre-conditions you specified did not hold' with Condition 'If-Match'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture s3-cors-documents-and-origin-reads step task#17 - signed GET /{Bucket}/{Key} with a Range header and an Origin matching the bucket's CORS rule; expect 206, observe 403 InvalidAccessKeyId.
3. Cause 2: fixture s3-customer-key-multipart-parts-and-completion step task#21 - after CompleteMultipartUpload of an SSE-C multipart object, GET it with a Range and the matching SSE-C headers; expect 206, observe 404 NoSuchKey.
4. Cause 3: fixture s3-newer-checksum-algorithms-on-writes-reads-and-uploads step task#35 - PUT an object with a newer checksum algorithm, then ranged GET with If-Match set to the returned ETag; expect 206, observe 412 PreconditionFailed.
