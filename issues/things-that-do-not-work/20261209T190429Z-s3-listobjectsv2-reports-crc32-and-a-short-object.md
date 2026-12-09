Issue-Source: trace-sweep-divergence
Issue-Trace: glue-table-retention-optimizer-lifecycle
Issue-Step: teardown#14
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-table-retention-optimizer-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents.Size
Issue-Related: 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# S3 ListObjectsV2 reports CRC32 and a short object size for a Glue-written object

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
One cause. A ListObjectsV2 listing of the bucket a Glue retention-optimizer fixture wrote reports a different default checksum algorithm and a smaller object size than the recording.

AWS: ListObjectsV2 reports Contents.ChecksumAlgorithm as the algorithm the object was stored with; for an object uploaded without an explicit choice this is CRC64NVME (S3's current default full-object checksum algorithm), and Contents.Size is the object's exact stored byte length. Recorded behavior only: the checksum default and the byte length are not stated in the model, so the recording is the statement of both.

Emulator: reports ChecksumAlgorithm 'CRC32' and a Size smaller than the recorded object by the same amount in every replay — i.e. the object the emulator stored for this flow is not byte-identical to the one AWS stored, and its default checksum algorithm is the older CRC32.

Why: a client that reads ChecksumAlgorithm to decide how to verify a download picks the wrong algorithm, and a client that compares Size against what it wrote (or uses it to size a range read) is off. The divergence is in the listing's reported metadata, so any integrity check driven off ListObjectsV2 disagrees with S3.

Fix: the S3 object-store default checksum selection (default to CRC64NVME when the request names no algorithm) and the write path/serializer that determines the stored object's byte length reported by Contents.Size.

Trace: glue-table-retention-optimizer-lifecycle#teardown#14.

## Evidence
$.ListBucketResult.Contents.ChecksumAlgorithm: expected 'CRC64NVME', got 'CRC32'. $.ListBucketResult.Contents.Size: expected '772', got '690'. Status 200 on both sides.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-table-retention-optimizer-lifecycle#teardown#14 — the fixture's teardown lists the bucket the retention-optimizer flow wrote and compares Contents.ChecksumAlgorithm and Contents.Size.
