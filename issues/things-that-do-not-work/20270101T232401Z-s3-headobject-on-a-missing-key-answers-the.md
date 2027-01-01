Issue-Source: trace-sweep-divergence
Issue-Trace: s3-customer-key-header-sets-on-uploads-copies-and-reads
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-customer-key-header-sets-on-uploads-copies-and-reads s3-customer-key-object-reads-copies-and-header-conflicts s3-sse-c-headers-2 s3-sse-c-reads-3 s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|HeadObject|4xx->4xx|status
Issue-Related: 20261229T125217Z-s3-cors-response-headers-are-dropped-and-cross.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: eafb8f8b8338890333dc14e39ae5c728a4948947

# s3 HeadObject on a missing key answers the wrong status and drops CORS headers

> _Note: this issue was identified against the code base at commit `eafb8f8b8338890333dc14e39ae5c728a4948947`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
A HEAD against a key that is not present does not produce AWS's not-found response: the emulator resolves other request facets first and answers a different status, and on a CORS-origin request it also omits the CORS response headers AWS attaches to the miss. 2 causes, both in HeadObject's miss path.

Cause 1 of 2: HeadObject carrying SSE-C headers against a missing key answers 400 instead of 404.
AWS: Smithy: HeadObject, http {method: HEAD, uri: /{Bucket}/{Key+}, code: 200}; input members SSECustomerAlgorithm (@httpHeader x-amz-server-side-encryption-customer-algorithm), SSECustomerKey (x-amz-server-side-encryption-customer-key), SSECustomerKeyMD5 (...-customer-key-MD5); modeled error NotFound. Recorded behavior: AWS answers HTTP 404 for the absent key even when the request carries a customer-key header set. HEAD has no response body, so the status is the entire signal.
Emulator: answers HTTP 400 — it validates the customer-key header set before resolving whether the key exists, so a miss is reported as a bad request.
Why: 404 and 400 drive different client logic. An SDK maps 404 to 'object absent' (create it, fall through to a default, stop polling) and 400 to 'my request is wrong' (do not retry, surface a bug). A client probing for an SSE-C object's existence is told its request is malformed instead of that the object is not there, so existence checks and create-if-absent flows break.
Fix: the check ordering in HeadObject's handler — key resolution must precede SSE-C header-set validation so an absent key yields 404.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#17 (representative); cluster also covers s3-customer-key-object-reads-copies-and-header-conflicts#task#13, s3-sse-c-headers-2#task#6, s3-sse-c-reads-3#task#10 and #task#16.
Note: open issues 20261231T102523Z-elasticbeanstalk-s3-s3-headobject-on-an-sse-c-sealed-object.md and 20261231T152606Z-s3-headobject-on-an-sse-c-sealed-object.md describe the OPPOSITE direction (a sealed object that exists answering 404 where AWS answers 400) and do not cover this miss-path ordering or carry its replay key.

Cause 2 of 2: HeadObject on a missing key with an Origin header answers 403 and emits no CORS response headers.
AWS: when the bucket has a CORS configuration whose rule matches the request's Origin, AWS attaches the CORS response headers to the response even when the object is absent: access-control-allow-origin echoing the matched request Origin, access-control-allow-methods and access-control-expose-headers from the matched rule, access-control-max-age from the rule's MaxAgeSeconds, access-control-allow-credentials 'true', and a vary header. The status for the absent key is HTTP 404.
Emulator: answers HTTP 403 and emits none of access-control-allow-origin, access-control-allow-methods, access-control-expose-headers, access-control-max-age, access-control-allow-credentials or vary.
Why: a browser discards a cross-origin response that lacks access-control-allow-origin, so the caller sees an opaque network failure rather than the 404 it should handle; the 403 also tells a non-browser client the request was denied when the object simply does not exist, which is a different and misleading remediation.
Fix: HeadObject's miss path and the CORS response-header decoration in the s3 object handler — CORS headers must be applied to non-2xx object responses too, and a missing key must answer 404 rather than 403.
Traces: s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#43.

## Evidence
Cause 1 — HeadObject, fixture s3-customer-key-header-sets-on-uploads-copies-and-reads step task#17: status expected 404, got 400 (no body on HEAD; status is the only assertion). 5 steps affected.
Cause 2 — HeadObject, fixture s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses step task#43: status expected 404, got 403; $headers.access-control-allow-origin missing (expected the request's Origin, got None); $headers.access-control-allow-methods missing; $headers.access-control-expose-headers missing; $headers.access-control-max-age missing (expected the rule's MaxAgeSeconds, got None); $headers.access-control-allow-credentials missing (expected 'true', got None); $headers.vary missing.

## Steps to Reproduce
1. Cause 1: HEAD /{bucket}/{missing-key} with x-amz-server-side-encryption-customer-algorithm / -customer-key / -customer-key-MD5 set. Expect 404; observe 400.
2. Cause 2: PutBucketCors a rule that matches an origin and allows HEAD with MaxAgeSeconds and ExposeHeaders set, then HEAD /{bucket}/{missing-key} with that Origin header. Expect 404 carrying access-control-allow-origin, -allow-methods, -expose-headers, -max-age, -allow-credentials and vary; observe 403 with none of those headers.
3. Or replay the fixture steps listed in the evidence.
