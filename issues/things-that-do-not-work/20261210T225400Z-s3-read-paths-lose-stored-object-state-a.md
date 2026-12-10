Issue-Source: trace-sweep-divergence
Issue-Trace: s3-object-key-relative-path-segments
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-object-key-relative-path-segments s3-directory-bucket-rename-client-token-reuse-refused s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CopyObject|2xx->4xx|$.CopyObjectResult
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CopyObject|2xx->4xx|status
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.CommonPrefixes
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-expiration
Issue-Key: s3|HeadObject|2xx->2xx|$headers.content-disposition
Issue-Related: 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 13686f85156bbefbcb85caee3793a23bfd992dc6

# s3 read paths lose stored object state: a copy source with dotted key segments is not found, listings report nothing, and response metadata headers are dropped (4 causes)

> _Note: this issue was identified against the code base at commit `13686f85156bbefbcb85caee3793a23bfd992dc6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
4 net-new root causes from the replay of simparity-wire-aws-v1, bundled because they share one fault family on the s3 service: state the emulator accepted on the write path is not served back on the read path — a stored key cannot be addressed, a stored key is not listed, and stored/derived response metadata headers are omitted. A fixer MUST close all four causes before submitting. None of the four is carried by an open issue's replay key.

Cause 1 of 4: CopyObject answers 404 for a source object whose key contains relative-path segments.
AWS:      Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) models CopyObject input member CopySource on header x-amz-copy-source, required, with pattern ^\/?.+\/.+$ — the only constraint on the source is that it name a bucket and a key. S3 object keys are opaque byte strings: a key containing '.' or '..' segments is a normal key and is NOT path-normalized, so a copy whose x-amz-copy-source names that key verbatim resolves to the object that was stored under it. The recorded answer is HTTP 200 with a CopyObjectResult payload carrying ETag and the copy's checksum members (ChecksumCRC32, ChecksumType FULL_OBJECT) plus the x-amz-server-side-encryption response header; the ETag/checksum values are derived from the object's bytes, not constants.
Emulator: HTTP 404 with no CopyObjectResult and no x-amz-server-side-encryption header (replay detail: 'status: expected 200, got 404 / $.CopyObjectResult: missing / $headers.x-amz-server-side-encryption: missing (expected AES256, got None)') — the source object, which an earlier accepted PutObject stored, cannot be found.
Why:      a client that stores keys built from path-like strings (very common for mirrored filesystem trees and for keys assembled from user input) can write the object but can never server-side copy it: the copy fails with 'not found' for an object the same client just listed or read. Worse, if the emulator normalizes the key on one path and not the other, two distinct AWS keys collapse onto one.
Fix:      the key-resolution step shared by the object handlers (the CopyObject handler's resolution of x-amz-copy-source in particular) must treat the decoded object key as an opaque byte string and perform no path normalization or dot-segment collapsing.
Hypothesis: the copy-source path is run through a URI/path normalizer that collapses '..' segments, so the lookup key no longer matches the key the PutObject stored.
Traces:   s3-object-key-relative-path-segments#task#8

Cause 2 of 4: ListObjectsV2 reports KeyCount 0 and neither Contents nor CommonPrefixes for keys the bucket holds.
AWS:      ListObjectsV2 answers HTTP 200 with a ListBucketResult whose KeyCount is the number of keys plus common prefixes returned on the page; with a delimiter set, each stored key either appears as a Contents entry (Key, LastModified, ETag, ChecksumAlgorithm, ChecksumType, Size, StorageClass) or is rolled up into a CommonPrefixes entry. The recorded page for this bucket returns KeyCount 2: one Contents entry for the key stored at the bucket root and one CommonPrefixes entry for the delimiter-rolled prefix. The key names, ETags and sizes are this fixture's values; the requirement is that every key the bucket holds is accounted for by exactly one Contents or CommonPrefixes entry and that KeyCount equals that total.
Emulator: HTTP 200 with KeyCount '0', no Contents and no CommonPrefixes (replay detail: "$.ListBucketResult.KeyCount: value_mismatch (expected '2', got '0') / $.ListBucketResult.Contents: missing / $.ListBucketResult.CommonPrefixes: missing").
Why:      a client that enumerates a bucket to drive a sync, a cleanup or a batch job sees an empty bucket while the objects are there, so it deletes nothing, copies nothing and reports the dataset as missing; a bucket-emptying routine driven by listings also leaves objects behind.
Fix:      the ListObjectsV2 handler's state query and its delimiter/prefix roll-up — the listing must enumerate the keys object state holds and set KeyCount from the entries actually emitted.
Note:     open issue 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md carries the replay key for the *un-delimited* listing step of this same fixture (task#10). It does NOT cover this delimiter+prefix page (task#11), which is why this cause is filed; a fixer should expect the two to share a root cause.
Traces:   s3-object-key-relative-path-segments#task#11

Cause 3 of 4: GetObject omits the x-amz-expiration response header on a directory-bucket read.
AWS:      Smithy models GetObject output member Expiration bound to the response header x-amz-expiration. Recorded behavior only for the value: on these directory-bucket reads the recorded responses carry x-amz-expiration whose value is the fixed token the service returns for this bucket class rather than an expiry rule expression, and it is present on every one of the fixture's reads of the object (three steps in this cluster).
Emulator: the header is absent from the 200 response (replay detail: "$headers.x-amz-expiration: missing (expected 'NotImplemented', got None)").
Why:      a client that reads x-amz-expiration to decide whether lifecycle expiry applies to an object sees no header at all and cannot distinguish 'no expiry configured' from 'this bucket class does not report expiry', so lifecycle-aware readers and cache-TTL logic take the wrong branch.
Fix:      the GetObject response serializer must emit the x-amz-expiration header for objects in this bucket class, from the same object/bucket state the recording's reads expose.
Traces:   s3-directory-bucket-rename-client-token-reuse-refused#task#6 (cluster also covers task#7 and task#10 of that fixture)

Cause 4 of 4: HeadObject omits the Content-Disposition response header for an object stored with a non-ASCII disposition value.
AWS:      Smithy models PutObject input member ContentDisposition on header Content-Disposition and both HeadObject and GetObject output a ContentDisposition member bound to the same response header. S3 keeps the system-metadata header as the bytes it was given — it is an opaque byte string with no modelled constraint and no charset normalization — and replays it on every read of that object. The recorded HeadObject therefore reports the exact disposition value the accepted PutObject carried; the recording's 'attachment; filename="<non-ASCII filename>"' is that request's value filling the template, and the requirement is that whatever bytes the accepted write carried are the bytes read back.
Emulator: HTTP 200 with no Content-Disposition response header at all (replay detail: "$headers.content-disposition: missing (expected 'attachment; filename=\"résumé.txt\"', got None)") — the value is absent, not mangled, and there is no refusal on the write.
Why:      Content-Disposition is how a client controls browser download behaviour and the suggested filename, and non-ASCII filenames are the normal case. A reader gets the object served with no disposition, so the browser inlines it and the uploader's filename is lost; a client that HEADs its own upload to verify it concludes the write did not take.
Fix:      the PutObject handler's system-metadata capture must retain the Content-Disposition value as the raw bytes received instead of discarding values that are not ASCII-decodable, and the HeadObject/GetObject response serializer must emit the stored value.
Note:     open behavioral issue 20261208T090953Z-s3-putobject-silently-drops-a-content-disposition-whose.md describes the same defect from the behavioral suite but carries no wire replay key, so this wire cause is filed separately and should be fixed and verified together with it.
Traces:   s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 415 fixtures replayed, 4507 steps, 4464 passed (99.0%), 35 mismatched; emulator_up true, bootstrap_signal false, so S3 answered every call. All four causes are verdict=mismatch clusters with empty stub_path and empty owned_by.

Cause 1 — s3-object-key-relative-path-segments#task#8, CopyObject:
  status: expected 200, got 404
  $.CopyObjectResult: missing (expected {'LastModified': '<shaped-not-asserted>', 'ETag': '"6f648643fcb7942b0320c0edb0b4e5cc"', 'ChecksumCRC32': 'dgzI/Q==', 'ChecksumType': 'FULL_OBJECT'}, got None)
  $headers.x-amz-server-side-encryption: missing (expected 'AES256', got None)

Cause 2 — s3-object-key-relative-path-segments#task#11, ListObjectsV2 (200 vs 200):
  $.ListBucketResult.KeyCount: value_mismatch (expected '2', got '0')
  $.ListBucketResult.Contents: missing (expected {'Key': 'copied.wmv', 'LastModified': '<shaped-not-asserted>', 'ETag': '"6f648643fcb7942b0320c0edb0b4e5cc"', 'ChecksumAlgorithm': 'CRC32', 'ChecksumType': 'FULL_OBJECT', 'Size': '8', 'StorageClass': 'STANDARD'}, got None)
  $.ListBucketResult.CommonPrefixes: missing (expected {'Prefix': 'videos/'}, got None)
  (the sibling un-delimited page, task#10 of the same fixture, diverges the same way and is owned by 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md)

Cause 3 — s3-directory-bucket-rename-client-token-reuse-refused#task#6, GetObject (200 vs 200), cluster size 3 (task#6, task#7, task#10):
  $headers.x-amz-expiration: missing (expected 'NotImplemented', got None)

Cause 4 — s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3, HeadObject (200 vs 200):
  $headers.content-disposition: missing (expected 'attachment; filename="résumé.txt"', got None)

Bucket names, object keys, ETags, checksum values, sizes and filenames above are this fixture's values filling the templates; the statuses, the presence of the named members/headers and the identity between what was written and what is read back are the requirements.

## Steps to Reproduce
0. git clone the repo, build and boot the emulator from that checkout, then replay the simparity-wire-aws-v1 wire corpus.

Cause 1 + 2 (fixture s3-object-key-relative-path-segments):
1. CreateBucket, then PutObject a key that contains relative-path segments (e.g. a key whose middle segments are 'x/../..') and confirm the PUT is accepted.
2. CopyObject with x-amz-copy-source naming '<bucket>/<that exact key>' and a new destination key. Observe HTTP 404 with no CopyObjectResult; expected HTTP 200 with a CopyObjectResult (ETag + checksum members) and the x-amz-server-side-encryption response header.
3. ListObjectsV2 on the bucket with a delimiter and prefix. Observe KeyCount '0' with no Contents and no CommonPrefixes; expected every stored key accounted for by exactly one Contents or CommonPrefixes entry and KeyCount equal to that total.

Cause 3 (fixture s3-directory-bucket-rename-client-token-reuse-refused):
4. Run the fixture up to its GetObject steps (task#6, task#7, task#10) and inspect the 200 responses. Observe no x-amz-expiration response header; expected the header to be present on each read.

Cause 4 (fixture s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab):
5. PutObject with a Content-Disposition header whose value contains non-ASCII (ISO-8859-1) bytes, signed over the bytes as sent, and confirm HTTP 200.
6. HeadObject (and GetObject) the same key. Observe no Content-Disposition response header; expected the exact bytes the accepted PUT carried.

7. Re-replay all four listed fixture steps (plus the sibling steps named in each cluster) to confirm the fix.
