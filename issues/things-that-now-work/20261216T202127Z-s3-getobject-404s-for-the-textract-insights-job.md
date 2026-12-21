Issue-Source: trace-sweep-divergence
Issue-Trace: textract-document-insights-job-start-and-status
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-document-insights-job-start-and-status
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: s3|GetObject|2xx->4xx|$.job_id
Issue-Key: s3|GetObject|2xx->4xx|$.job_status
Issue-Key: s3|GetObject|2xx->4xx|$.output_metadata
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# s3 GetObject 404s for the Textract insights job metadata object the job was supposed to write

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: a GetObject for a completed document insights job's output object is answered 404 with an XML error body instead of the object.
AWS: recorded behavior only for the object's content (S3's GetObject is modeled generically). Once a document insights job reports a terminal status, its output objects exist under the destination bucket and prefix the job was started with, so GetObject of the job's metadata key answers HTTP 200 with the metadata JSON document (job_id, job_status and an output_metadata array describing each asset's input path and per-segment custom paths and statuses) and with S3's object response headers: content-type binary/octet-stream, accept-ranges bytes, last-modified, etag, x-amz-checksum-crc32, x-amz-checksum-type FULL_OBJECT and x-amz-server-side-encryption AES256. The key is structural — <output-prefix>/<jobId>/job_metadata.json under the bucket the request named — not a literal from any one run.
Emulator: HTTP 404 with content-type application/xml (an S3 NoSuchKey error document) and no object body or object headers at all: no such key was ever created, because the Textract insights job writes no output objects into the destination bucket.
Why: this is the only way a client retrieves the results of an asynchronous insights job. A caller that polls to a terminal status and then fetches the output it was pointed at gets a 404, so the whole async pipeline yields nothing — and because the failure is a plain NoSuchKey, the client cannot tell it apart from a wrong-key bug of its own.
Fix: the insights job's completion path must materialize the job's output objects (the job_metadata.json document and the per-asset/per-segment custom result objects) into the S3 bucket's object state when the job reaches a terminal status, so a GetObject of that key is served from stored object state with the normal object response headers. The companion GetDocumentInsights divergence (textract-document-insights-job-start-and-status#task#5, filed as a textract issue) reports the location of the same missing object, so the key the job writes and the URI it reports must agree.
Traces: textract-document-insights-job-start-and-status#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, cluster service=s3|GetObject|status=200->404 (textract-document-insights-job-start-and-status#task#6): status expected 200, got 404; $.job_id missing (expected the started job's id), $.job_status missing (expected 'PROCESSED'), $.output_metadata missing (expected one entry per asset, each with asset_id, asset_input_path {s3_bucket, s3_key} and segment_metadata entries carrying custom_path and custom_status 'MATCH'); $headers.content-type value_mismatch (expected 'binary/octet-stream', got 'application/xml'); $headers.accept-ranges ('bytes'), last-modified, etag, x-amz-checksum-crc32, x-amz-checksum-type ('FULL_OBJECT') and x-amz-server-side-encryption ('AES256') all missing. The bucket name, prefix and job id in the recorded key are this run's values; the requirement is that the job's output object exists at the key the job wrote.

## Steps to Reproduce
1. Replay textract-document-insights-job-start-and-status. Steps task#3/task#4 start a document insights job with an S3 output destination and poll it to a terminal status.
2. Step task#6 issues GetObject for the job's metadata key under that bucket (<output-prefix>/<jobId>/job_metadata.json).
3. The emulator answers HTTP 404 with an application/xml NoSuchKey body; the recording serves HTTP 200 with the job metadata JSON and S3's object headers.
