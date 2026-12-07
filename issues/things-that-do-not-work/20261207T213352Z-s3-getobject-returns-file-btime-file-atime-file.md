Issue-Source: trace-sweep-divergence
Issue-Trace: s3files-nfs-mount-write-lands-in-bucket
Issue-Step: task#30
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3files-nfs-mount-write-lands-in-bucket
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-meta-file-atime
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-meta-file-btime
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-meta-file-mtime
Issue-Commit: f2b243562c92f3697f8f442c2d8ef57640aefeb4

# s3 GetObject returns file-btime/file-atime/file-mtime user metadata in a timestamp format the recorded objects do not carry

> _Note: this issue was identified against the code base at commit `f2b243562c92f3697f8f442c2d8ef57640aefeb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
One cause.

Cause 1 of 1: the POSIX times an s3files mount write stamps onto the object it writes through are serialized as a DECIMAL seconds-and-nanoseconds string, and GetObject therefore serves x-amz-meta-file-btime / x-amz-meta-file-atime / x-amz-meta-file-mtime in a shape the recorded response's headers do not have.

AWS: recorded behavior only. The Smithy model says nothing about these names or their values — GetObject's user metadata is an opaque string map (Smithy: GetObjectOutput$Metadata, @httpPrefixHeaders("x-amz-meta-"), target Metadata, a map of string to string), so there is no modeled constraint, format trait or error for them. What is a requirement is the RECORDING: an object written into a bucket through an s3files file-system mount carries the file's three POSIX times as user metadata under the names file-btime, file-atime and file-mtime, and the recorded values of those three headers have a fixed SHAPE (the fixture asserts the shape rather than the instant, because the instant itself is a per-run value and is not a requirement). The shape a reader of this metadata set is entitled to is the one the recording carries, for every object a mount write produces. Hypothesis: the recorded form is a whole POSIX count of seconds since the epoch with no fractional part, which is what the emulator's extra ".<nanoseconds>" suffix breaks; the replay withholds the recorded literal ('<shaped-not-asserted>'), so only the fact that the emulator's shape is not the recorded one is established, not which other shape it is.

Emulator: the write-through stamps all three times with a decimal "<seconds>.<9-digit nanoseconds>" string (e.g. the replayed read returned '1796679077.836886087' for all three headers), and the replayed GetObject of the key the mount write landed reports shape_mismatch on each of x-amz-meta-file-btime, x-amz-meta-file-atime and x-amz-meta-file-mtime. The status is right (200 expected, 200 served) and the names are right; only the value format diverges. Secondarily, the three values are byte-identical because the birth, access and modify stamps are all taken from the one write instant — correct for a file created by its first write, but it means a reader cannot tell the three times apart for any object this data plane produces.

Why: a client that reads these headers back — the permission-preserving restore this metadata set exists for, or any tool that reconstructs a file's st_atim/st_mtim/st_birthtim from the object — parses the value as the recorded form. Handed a value with a fractional part it either fails to parse the integer seconds, or (worse) silently truncates/mis-scales it, so every restored file gets the wrong times. The object is byte-correct and the read succeeds, so the corruption is silent: nothing surfaces until the restored timestamps are compared.

Fix: the s3files write-through's metadata stamping — the POSIX-time formatter the stamped user metadata is built from must emit the recorded shape for file-btime, file-atime and file-mtime (and its unit tests, which currently pin the decimal form, move with it). Nothing in the s3 GetObject serializer needs changing: it serves whatever the stored metadata map holds.

Traces: s3files-nfs-mount-write-lands-in-bucket#task#30 (GetObject, 200 -> 200, three header shape mismatches in one cluster).

## Evidence
Replayed step s3files-nfs-mount-write-lands-in-bucket / task#30, operation GetObject, verdict mismatch, expected_status 200, actual_status 200.

Divergence detail, verbatim:
  $headers.x-amz-meta-file-btime: shape_mismatch (expected '<shaped-not-asserted>', got '1796679077.836886087')
  $headers.x-amz-meta-file-atime: shape_mismatch (expected '<shaped-not-asserted>', got '1796679077.836886087')
  $headers.x-amz-meta-file-mtime: shape_mismatch (expected '<shaped-not-asserted>', got '1796679077.836886087')

Expected: three user-metadata headers whose values have the shape the recorded mount-written object carries (the literal instant is per-run and is not asserted).
Actual: all three headers carry one decimal "<seconds>.<9-digit nanoseconds>" string, which is not that shape. The digits shown ('1796679077' seconds, '836886087' nanoseconds) are this run's clock and are NOT part of the requirement; the requirement is the format, and that the three names are present on an object a mount write produced.

Emulator source of the format (citation only, not a patch): services/service-com-amazonaws-s3files-s3files/src/state/file_data.rs — posix_timestamp() at lines 484-493 formats "{secs}.{nanos:09}"; stamped_metadata() at lines 376-403 puts that string under file-btime (from the entry's birth instant) and under file-atime and file-mtime (both from the write instant); the names are declared at lines 115-117.

No other step of the corpus diverged (79 steps, 78 passed, 1 mismatched; score 98.7%).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture s3files-nfs-mount-write-lands-in-bucket.
2. The fixture creates an s3files file system scoped to a bucket, mounts it, and writes a file through the NFS mount so the write-through records the file as an object of that bucket.
3. At step task#30 it calls s3 GetObject on the key the written file landed under.
4. Inspect the response's x-amz-meta-file-btime, x-amz-meta-file-atime and x-amz-meta-file-mtime headers: each is a decimal "<seconds>.<nanoseconds>" string (all three identical), where the recorded response's headers carry the shape the fixture asserts. The replay reports shape_mismatch on all three keys while the status stays 200.
