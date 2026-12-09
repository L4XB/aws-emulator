Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.delete-objects-refuses-a-checksum-algorithm-outside-its-enum s3.put-bucket-cors-unlisted-checksum-algorithm-hint-rejected s3.put-bucket-policy-unlisted-checksum-algorithm-hint-rejected s3.put-bucket-tagging-unlisted-checksum-algorithm-hint-rejected s3.put-object-tagging-checksum-algorithm-outside-enum-rejected s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.delete-objects-refuses-a-checksum-algorithm-outside-its-enum|_refusal#14|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: s3.put-bucket-cors-unlisted-checksum-algorithm-hint-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {result!r}")
Issue-Key: s3.put-bucket-policy-unlisted-checksum-algorithm-hint-rejected|_error_of#13|AssertionError|raise AssertionError(f"a refusal was expected; the call answered {answer!r}")
Issue-Key: s3.put-bucket-tagging-unlisted-checksum-algorithm-hint-rejected|_rejected#12|AssertionError|raise AssertionError(f"the call should have been refused; it returned {out!r}")
Issue-Key: s3.put-object-tagging-checksum-algorithm-outside-enum-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the tagging write to be refused, but it succeeded: {result!r}")
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# s3: 2 net-new causes — an x-amz-sdk-checksum-algorithm value outside the ChecksumAlgorithm enum is silently accepted by five operations, and the replication-priority check exhausts its budget

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObjects

## Description
Two net-new root causes, bundled because they share the service heading s3. A fixer must close both before submitting.

Cause 1 of 2: the request header x-amz-sdk-checksum-algorithm is never validated — a value that names no supported algorithm is accepted and the request is applied. Failing checks: s3.delete-objects-refuses-a-checksum-algorithm-outside-its-enum, s3.put-bucket-cors-unlisted-checksum-algorithm-hint-rejected, s3.put-bucket-policy-unlisted-checksum-algorithm-hint-rejected, s3.put-bucket-tagging-unlisted-checksum-algorithm-hint-rejected, s3.put-object-tagging-checksum-algorithm-outside-enum-rejected.
AWS:      Smithy (com.amazonaws.s3) enum ChecksumAlgorithm = CRC32, CRC32C, SHA1, SHA256, CRC64NVME, SHA512, MD5, XXHASH64, XXHASH3, XXHASH128; the ChecksumAlgorithm member of DeleteObjects, PutBucketCors, PutBucketPolicy, PutBucketTagging and PutObjectTagging is carried on the wire in the x-amz-sdk-checksum-algorithm header. On AWS, a request whose header names a value outside that enum is refused with HTTP 400, error code InvalidRequest and the message 'Value for x-amz-sdk-checksum-algorithm header is invalid.' — the message is wholly fixed text, with no variable part (it does not echo the offending value). The refusal stands even when a valid checksum of a supported algorithm is also present on the request (the recordings send a correct x-amz-checksum-crc32 alongside the bad hint), and nothing is applied: the bucket's CORS read still answers 404 NoSuchCORSConfiguration, the policy/tag set is unchanged, and the objects named in a DeleteObjects body are still present. The same request naming a supported algorithm (CRC32) succeeds and is applied.
Emulator: every one of the five operations ignores the header and performs the request. DeleteObjects answers HTTP 200 with Deleted: [{'Key': 'tray/kept.txt'}] (the key the check expects to survive is deleted); PutBucketCors, PutBucketPolicy and PutBucketTagging answer success (the SDK returns None) and store the configuration; PutObjectTagging answers HTTP 200 and writes the tag set. The values exercised ('CRC16', 'SHA3', 'CRC128' and one more outside the enum) are examples — the defect is that the header's value is never checked against the enum.
Why:      a client whose SDK or proxy sends a mistyped or unsupported algorithm hint gets its write applied with no integrity check performed and no error, exactly where it believes it asked for one; for DeleteObjects that means objects are irreversibly deleted on a request AWS would have refused outright.
Fix:      the shared request-validation layer that parses the x-amz-sdk-checksum-algorithm header for these S3 operations (and the per-operation handlers for DeleteObjects, PutBucketCors, PutBucketPolicy, PutBucketTagging, PutObjectTagging): reject a value outside the ChecksumAlgorithm enum with HTTP 400 InvalidRequest 'Value for x-amz-sdk-checksum-algorithm header is invalid.' before any state is mutated.

Cause 2 of 2: the two-rule replication-priority trajectory does not fit the check's time budget. Failing check: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.
AWS:      recorded behavior only for timing (the wire operations are PutBucketReplication, PutObject, HeadObject and ListObjectsV2). The recording runs the whole trajectory inside the same budget: two Enabled rules with disjoint Prefix filters ('east/', 'west/') each replicate only their own keys to their own destination bucket (source HeadObject ReplicationStatus COMPLETED, destination copy marked REPLICA with identical bytes), each key stays absent from the other rule's destination for an absence window of max(10 s, 3x the measured copy latency), and swapping the two rules' Priority values changes nothing.
Emulator: replication itself worked for the keys it checked, but by the time the check reached the absence window it had only 45 s of its budget left and aborted with 'AssertionError: 45s left cannot hold the 10s absence window' — the guard the check uses to refuse to start a window it cannot complete. So the priority-swap half of the trajectory was never exercised.
Why:      a client cannot tell from this run whether a stray copy to the wrong destination ever appears, or whether rule Priority is correctly ignored for disjoint filters; and the trajectory being this slow means replication-dependent workflows take far longer against the emulator than against AWS.
Fix:      whichever part of this trajectory dominates its elapsed time — the PutBucketReplication/replication engine's per-object copy and status-settling path, plus the bucket/role setup it depends on. A fixer should treat 'the two-round trajectory completes inside the check's budget' as the requirement.
Note:     Cause 2 is grounded in budget exhaustion, not in an observed wrong value: no object was found in the wrong destination. It is filed rather than dropped so the non-convergence is not lost.

Traces:   the five checksum-hint checks (Cause 1) and s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority (Cause 2).

## Evidence
All six checks, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — S3 answered every call).

Cause 1, actual (emulator):
  s3.delete-objects-refuses-a-checksum-algorithm-outside-its-enum:
    AssertionError: expected the request to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Deleted': [{'Key': 'tray/kept.txt'}]}
  s3.put-bucket-cors-unlisted-checksum-algorithm-hint-rejected:
    AssertionError: the call was expected to be refused but answered None
    (the check sends PutBucketCors with ChecksumAlgorithm='CRC32', then rewrites the header to 'CRC16' after the CRC32 checksum is computed; it verifies the wire carried ('CRC16', crc32-present) and then asserts
     got == (400, 'InvalidRequest', 'Value for x-amz-sdk-checksum-algorithm header is invalid.'))
  s3.put-bucket-policy-unlisted-checksum-algorithm-hint-rejected ('SHA3'):
    AssertionError: a refusal was expected; the call answered None
  s3.put-bucket-tagging-unlisted-checksum-algorithm-hint-rejected ('CRC128'):
    AssertionError: the call should have been refused; it returned None
  s3.put-object-tagging-checksum-algorithm-outside-enum-rejected:
    AssertionError: expected the tagging write to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected (AWS) in all five: HTTP 400, error code InvalidRequest, message 'Value for x-amz-sdk-checksum-algorithm header is invalid.', with no state change — the CORS read still answers 404 NoSuchCORSConfiguration, the policy/tag set is unchanged, and the keys in the DeleteObjects body are still present; the identical request naming CRC32 succeeds and is applied. Bucket names, keys, request ids and host ids are per-run values.

Cause 2, actual (emulator):
  File "check_s3_replication_prefix_rules_route_each_object_by_its_filter_whatever_the_priority.py", line 265, in run
    _never_in_other(...)
  File "...", line 203, in _never_in_other
    raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
  AssertionError: 45s left cannot hold the 10s absence window
  (window = max(10.0, 3 x measured copy latency); the guard requires time_left - 45 s >= window.)
  Expected (AWS): the check reaches and completes both absence windows and the priority-swapped second round, with each key present only in the destination its prefix rule names.

## Steps to Reproduce
Cause 1 (repeat for each of the five operations):
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Create a bucket (and for the tagging/delete cases an object), then issue DeleteObjects / PutBucketCors / PutBucketPolicy / PutBucketTagging / PutObjectTagging with ChecksumAlgorithm='CRC32' so the SDK computes a valid x-amz-checksum-crc32, and rewrite the x-amz-sdk-checksum-algorithm header to a value outside the ChecksumAlgorithm enum (e.g. 'CRC16', 'SHA3', 'CRC128') just before signing.
3. Observe the request succeeds (HTTP 200 / an empty SDK answer) and the change is applied — e.g. DeleteObjects reports the key as Deleted and GetBucketCors now returns the rule.
4. Expected: HTTP 400 with error code InvalidRequest and message 'Value for x-amz-sdk-checksum-algorithm header is invalid.', and nothing applied; the same request naming CRC32 succeeds.
Cause 2:
5. Create a source bucket plus two destination buckets and a replication role, PutBucketReplication with two Enabled rules whose Filters are Prefix 'east/' and 'west/' pointing at the two destinations, put one object under each prefix, and verify each lands only in its own destination; then swap the rules' Priority values and repeat.
6. Observe the check aborts with '45s left cannot hold the 10s absence window' before the absence window runs.
7. Expected: the whole two-round trajectory completes inside the check's budget with no object ever appearing in the other rule's destination.
8. Re-replay the six listed checks to confirm the fix.
