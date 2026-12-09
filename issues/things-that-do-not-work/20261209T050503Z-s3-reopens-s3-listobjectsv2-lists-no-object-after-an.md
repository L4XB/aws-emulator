Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: s3|ListObjectsV2|2xx->2xx|$
Issue-Related: 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md
Issue-Commit: 12035809caa3d79c338d4cdb1f2b04ee78b3c904

# REOPENS: s3 ListObjectsV2 lists no object after an explicit-defaults ExtendedS3 DirectPut stream delivers

> _Note: this issue was identified against the code base at commit `12035809caa3d79c338d4cdb1f2b04ee78b3c904`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
Cause 1 of 1: a record put into a DirectPut delivery stream whose ExtendedS3Destination was created with its buffering hints stated EXPLICITLY at their documented default values, and whose tags were then changed and removed, never becomes listable in the destination bucket. The S3 read-back of the destination bucket answers an empty listing for the whole polling window.

AWS: recorded behavior only for the delivery timing; the Smithy model grounds the configuration. Smithy (firehose): BufferingHints.SizeInMBs @range 1-128 (doc: "The default value is 5"), BufferingHints.IntervalInSeconds @range 0-900 (doc: "The default value is 300"), and the structure's own doc states the two are "treated as hints". Stating those defaults explicitly is therefore equivalent to omitting them, and TagDeliveryStream/UntagDeliveryStream carry no delivery semantics at all. The recording shows that after the put the destination bucket holds exactly one delivered object: s3 ListObjectsV2 answers 200 with IsTruncated 'false', KeyCount '1' and ONE Contents entry, keyed under the yyyy/MM/dd/HH/ time prefix, Size equal to the record's byte length, StorageClass 'STANDARD'. The bucket name, the generated key, ETag, LastModified and the byte count are per-run values and are NOT the requirement; the requirement is that exactly one delivered object becomes listable inside the buffering window.

Emulator: ListObjectsV2 answers 200 with a well-formed but EMPTY listing — KeyCount '0' and no Contents member at all — for the entire read-back window: the step polled 19 times and was cut off at the 180 s poll cap with 0 items. No status or error-code divergence is involved (200 vs 200, no error envelope); the divergence is the permanent absence of the delivered object. Other fixtures in the same corpus do deliver, so the flush path is not globally dead: it is this stream — defaults spelled out, then re-tagged and untagged — that never flushes.

Why: a client that writes through Firehose and verifies by reading the destination bucket (the canonical delivery-stream verification, and the premise of every downstream consumer — Athena/Glue over the delivery prefix, S3 event notifications, log pipelines) observes an empty bucket forever. Nothing is refused, so there is no error to handle: the record is accepted and silently dropped, and any caller gated on the object's existence hangs until its own timeout.

Fix: the firehose delivery/flush path for ExtendedS3 destinations — the buffering timer that must flush a DirectPut record to the destination bucket when SizeInMBs/IntervalInSeconds are supplied explicitly at their default values, and its interaction with the tag-mutation path on the same stream (a TagDeliveryStream/UntagDeliveryStream must neither stop nor reset delivery). The s3 ListObjectsV2 handler is reporting the bucket's real (empty) contents correctly and is only where the divergence is observed.

REOPENS: this exact fixture step and divergence key were filed and RESOLVED twice — 20261118T173242Z-s3-listobjectsv2-lists-no-object-for-an-explicit.md (Issue-Key s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents / .KeyCount) and 20261117T165539Z-s3-listobjectsv2-never-lists-the-object-an-explicit.md. Both are in the resolved folder, so neither covers this replay: the behavior is back (or was never fixed). Open but NON-covering: 20261205T040643Z-firehose-lambda-s3-a-delivery-stream-with-a.md (same shape of failure but only for streams carrying a Lambda ProcessingConfiguration — this stream has none) and 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md (zero-byte keys written directly to S3).

Traces: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found#task#14 (replay reported this cluster with an EMPTY owned_by and no blocking stub, so no OPEN issue carries its replay key).

## Evidence
Replayed against the emulator built from this checkout (trace set simparity-wire-aws-v1; emulator_up true, bootstrap_signal false, 447/452 steps passed).

Fixture firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found, step task#14, service s3, operation ListObjectsV2, expected status 200, actual status 200, verdict mismatch, divergence key service=s3|ListObjectsV2|status=200->200|keys=$,$.ListBucketResult.Contents,$.ListBucketResult.KeyCount:
  $.ListBucketResult.KeyCount: value_mismatch — expected '1', got '0'
  $.ListBucketResult.Contents: missing — expected one entry (Key under a yyyy/MM/dd/HH/ prefix, LastModified shape-asserted, ETag, ChecksumAlgorithm 'CRC32', ChecksumType 'FULL_OBJECT', Size '31', StorageClass 'STANDARD'), got None
  $.ListBucketResult.Contents: poll: 0 item(s), not 1 after 19 attempt(s)
  $: poll capped at 180 s

Emulator body: {'ListBucketResult': {'IsTruncated': 'false', 'Name': <destination bucket>, 'Prefix': '', 'MaxKeys': '1000', 'KeyCount': '0'}}.

The recorded Key, ETag and Size (31 bytes) are that run's values and are not the requirement; the requirement is that one delivered object is listable. No error code or message is involved — both sides answer 200 with a valid ListBucketResult envelope.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() so the emulator is built and booted from this checkout.
2. Replay fixture firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found: it creates the destination S3 bucket and a DirectPut delivery stream with an ExtendedS3Destination whose BufferingHints are set EXPLICITLY to the documented defaults (SizeInMBs 5, IntervalInSeconds 300), tags the stream, changes and then removes the tags, and puts one small record.
3. At step task#14 the fixture polls s3 ListObjectsV2 on the destination bucket.
4. Observe KeyCount '0' and no Contents for the full 19-attempt / 180 s window, where AWS lists exactly one delivered object under the yyyy/MM/dd/HH/ prefix.
5. Compare a direct-put fixture in the same corpus that does list a delivered object, to confirm the flush path is not globally dead.
