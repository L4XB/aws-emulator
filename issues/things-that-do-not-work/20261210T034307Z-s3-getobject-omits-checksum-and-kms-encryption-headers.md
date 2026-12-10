Issue-Source: trace-sweep-divergence
Issue-Trace: processing-job-script-output-and-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: processing-job-script-output-and-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-crc32c
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-server-side-encryption-aws-kms-key-id
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# S3 GetObject omits checksum and KMS encryption headers for a SageMaker-written object

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
One net-new root cause under the `s3` service heading: a GetObject of an object written by a SageMaker processing job answers 200 but reports the wrong server-side-encryption mode and no checksum.

AWS:      Smithy: GetObject's output binds x-amz-server-side-encryption (ServerSideEncryption enum: AES256, aws:kms, aws:kms:dsse), x-amz-server-side-encryption-aws-kms-key-id (the CMK ARN, @sensitive) and the checksum headers x-amz-checksum-crc32 / -crc32c / -sha1 / -sha256 / -crc64nvme. The recorded response for this object carries x-amz-server-side-encryption: aws:kms together with x-amz-server-side-encryption-aws-kms-key-id, and x-amz-checksum-crc32c for the checksum algorithm the write used. The headers are requirements; the key ARN and the digest value are per-object values filling them.
Emulator: answers 200 with x-amz-server-side-encryption: AES256, no x-amz-server-side-encryption-aws-kms-key-id and no x-amz-checksum-crc32c.
Why:      a client that verifies integrity re-computes the checksum from the response header — with no header it cannot verify the download at all (and the SDK's checksum-validation mode silently degrades). Reporting AES256 where the object is KMS-encrypted also misleads a compliance sweep that asserts CMK encryption and hides which key was used, so key rotation and access review have no handle.
Fix:      the GetObject response serializer / object state must carry the stored server-side-encryption mode and KMS key id through from the write, and must emit the stored checksum header for whichever algorithm the object was written with.
Traces:   processing-job-script-output-and-delete#task#7.

## Evidence
processing-job-script-output-and-delete#task#7, GetObject, 200 vs 200:
  $headers.x-amz-checksum-crc32c expected present ('i94ZVA==' in the recording — a per-object digest filling the header), got None;
  $headers.x-amz-server-side-encryption expected 'aws:kms', got 'AES256';
  $headers.x-amz-server-side-encryption-aws-kms-key-id expected present (shaped), got None.

## Steps to Reproduce
1. Create a bucket whose default encryption is a KMS CMK (SSEAlgorithm aws:kms).
2. Have a SageMaker processing job (or a PutObject with ChecksumAlgorithm CRC32C) write an object into it.
3. GetObject that key and inspect the response headers: x-amz-server-side-encryption must be 'aws:kms', x-amz-server-side-encryption-aws-kms-key-id must name the CMK, and x-amz-checksum-crc32c must carry the object's CRC32C digest.
