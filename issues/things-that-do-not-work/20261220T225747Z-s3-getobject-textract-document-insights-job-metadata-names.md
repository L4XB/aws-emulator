Issue-Source: trace-sweep-divergence
Issue-Trace: textract-document-insights-job-start-and-status
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-document-insights-job-start-and-status
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: s3|GetObject|2xx->2xx|$.output_metadata[*].segment_metadata[*].custom_path
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06

# s3 GetObject: Textract document-insights job metadata names a custom_output/<n> result path instead of the per-segment <segment>/custom/<n> layout

> _Note: this issue was identified against the code base at commit `ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
One cause. A GetObject read of the job-metadata object a Textract document-insights job writes into its OutputConfiguration bucket returns a document whose per-segment result pointer uses the wrong S3 key layout.

AWS: Smithy says nothing about the body of the objects a document-insights job writes (textract StartDocumentInsights takes an OutputConfiguration S3 location; GetDocumentInsights reports Status; the written objects are plain S3 objects read back with s3 GetObject, which is modeled only as a byte stream) — so recorded behavior only. The recording shows the job-metadata object at the output prefix carrying output_metadata[0].segment_metadata[0].custom_path, and that value is an s3:// URI whose key is <output-prefix>/<jobId>/<segmentIndex>/custom/<blueprintIndex>/result.json — i.e. the per-SEGMENT index comes first, then the literal path element 'custom', then the per-blueprint index, then result.json. The bucket name, the output prefix, the job id and the indices are all values taken from the request and from the job; the fixed text of the template is the ordering and the literal element 'custom'.

Emulator: the same read returns custom_path with the key <output-prefix>/<jobId>/custom_output/<blueprintIndex>/result.json — the segment index is dropped entirely and the literal element is 'custom_output' instead of 'custom'. In the replayed step the expected value was 's3://<bucket>/out/<jobId>/0/custom/0/result.json' and the emulator returned 's3://<bucket>/out/<jobId>/custom_output/0/result.json' (HTTP 200 in both cases; only the document body diverges).

Why: a client reads the job-metadata object and then follows custom_path to fetch the extracted result for each segment. Because the emulator both renames the path element and collapses the per-segment dimension, a client that constructs or validates the expected key itself (the documented per-segment layout) gets a 404 for every segment, and a multi-segment job has no way to address segments past the first — all segments would map onto one key. Any tooling that lists the output prefix and parses the segment index out of the key also mis-attributes results.

Fix: the document-insights job runner's output writer / the serializer that builds the job-metadata document — the key template used both to WRITE the per-segment result object and to fill output_metadata[].segment_metadata[].custom_path must be the per-segment '<jobId>/<segment>/custom/<n>/result.json' form, and both sides must stay consistent. No open issue covers this: 20261220T050546Z-textract-document-insights-and-analyzedocument-diverge-deleted-blueprint.md covers the inference_result contents reached THROUGH custom_path (not the path itself), and 20261219T203304Z-s3-getobject-medical-coding-codes-document-omits-description.md is a different service-written document.

Traces: textract-document-insights-job-start-and-status#task#6 (s3 GetObject, status 200 vs 200, $.output_metadata[0].segment_metadata[0].custom_path value_mismatch).

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator (118/129 steps passed, 3 divergence clusters).

Cluster service=s3|GetObject|status=200->200|keys=$.output_metadata[0].segment_metadata[0].custom_path — fixture textract-document-insights-job-start-and-status, step task#6, verdict mismatch, expected_status 200, actual_status 200.

detail: $.output_metadata[0].segment_metadata[0].custom_path: value_mismatch (expected 's3://sim2real-probe-textract-txi-e16cab2c/out/7109c2a513a4d4bb844aab4c6c675e31/0/custom/0/result.json', got 's3://sim2real-probe-textract-txi-e16cab2c/out/7109c2a513a4d4bb844aab4c6c675e31/custom_output/0/result.json'). The bucket name and the 32-hex job id are per-run values; the requirement is the key SHAPE — '<prefix>/<jobId>/<segmentIndex>/custom/<blueprintIndex>/result.json' versus the emulator's '<prefix>/<jobId>/custom_output/<blueprintIndex>/result.json'.

Smithy consulted: textract StartDocumentInsights / GetDocumentInsights (OutputConfiguration S3 location, Status) — neither models the written document body, hence 'recorded behavior only'.

## Steps to Reproduce
1. Create an S3 input bucket and an output bucket/prefix, put a one-page document into the input bucket.
2. Create a Textract blueprint and call StartDocumentInsights with that blueprint and OutputConfiguration pointing at s3://<bucket>/out/.
3. Poll GetDocumentInsights until Status=SUCCEEDED.
4. GetObject the job-metadata object under the output prefix and read $.output_metadata[0].segment_metadata[0].custom_path — the emulator returns a key of the form <prefix>/<jobId>/custom_output/0/result.json where AWS returns <prefix>/<jobId>/0/custom/0/result.json.
5. Replay fixture textract-document-insights-job-start-and-status, step task#6, to confirm.
