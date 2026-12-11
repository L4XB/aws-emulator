Issue-Source: trace-sweep-divergence
Issue-Trace: s3control-access-point-creation-date-is-utc-iso8601-with-z
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3control-access-point-creation-date-is-utc-iso8601-with-z s3c-batch-copy-new-object-content-length-floor s3c-storage-lens-delete-config-id-dot-refused-underscore-deleted
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|GetAccessPoint|2xx->2xx|$.GetAccessPointResult.CreationDate
Issue-Key: s3control|DescribeJob|2xx->2xx|$.DescribeJobResult.Job.Operation.S3PutObjectCopy.AccessControlGrants
Issue-Key: s3control|DeleteStorageLensConfiguration|2xx->2xx|$headers.content-type
Issue-Related: 20261029T192817Z-s3control-batch-operations-jobs-never-settle-and-refuse.md
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# s3control REST-XML responses drop modeled empty elements, add a content-type to empty answers and over-precise timestamps

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJob

## Description
Three net-new root causes in the s3control emulator, all grounded in replayed wire fixture steps and all in the same component family: the service's REST-XML response serialization. The statuses are right in every case; the serialized answer is not. Each must be closed before this issue is submitted. None of the three is marked owned or stub-blocked by the replay report; the open issue 20261029T192817Z-s3control-batch-operations-jobs-never-settle-and-refuse.md owns the job LIFECYCLE divergences (Status/TerminationDate/FailureReasons content, UpdateJobPriority/UpdateJobStatus refusals, ListJobs), not the omission of empty containers from a DescribeJob answer, and 20261022T213144Z-s3control-access-points-directory-bucket-listing-job-object.md covers missing GetAccessPoint members (Endpoints/BucketAccountId), not the timestamp rendering.

Cause 1 of 3: GetAccessPoint serializes CreationDate with sub-second (microsecond) precision.
AWS: Smithy GetAccessPoint (GET /v20180820/accesspoint/{Name}, 200, hostPrefix '{AccountId}.') output member CreationDate targets com.amazonaws.s3control#CreationDate, a timestamp with no timestampFormat override, so the REST-XML default date-time (ISO-8601/RFC 3339) applies. S3 Control renders it as a UTC instant with a trailing 'Z' at second or millisecond precision — e.g. 2026-12-11T00:17:32Z or 2026-12-11T00:17:32.000Z — and the fixture asserts that shape rather than a literal value.
Emulator: emits 6 fractional digits, e.g. '2026-12-11T00:17:32.900228Z', which fails the recorded shape assertion. Hypothesis: the handler formats the stored instant with Python/Rust default microsecond precision instead of the service's date-time rendering.
Why: a client that parses or compares s3control timestamps with the format AWS actually emits (second/millisecond precision) rejects or mis-parses the value, and any consumer that treats the serialized string as canonical sees an instant AWS would never produce. The instant itself is a per-run value and is not the requirement; the rendering is.
Fix: the timestamp formatting used by the s3control REST-XML serializer (apply it to every timestamp member of the service, not just CreationDate).
Traces: s3control-access-point-creation-date-is-utc-iso8601-with-z#task#3.

Cause 2 of 3: DescribeJob omits modeled container elements when they are empty.
AWS: Smithy DescribeJob (GET /v20180820/jobs/{JobId}, 200) output DescribeJobResult.Job is a JobDescriptor declaring FailureReasons (JobFailureList), ProgressSummary (JobProgressSummary{TotalNumberOfTasks, NumberOfTasksSucceeded, NumberOfTasksFailed, Timers}) and Operation (JobOperation, here S3PutObjectCopy with AccessControlGrants). Recorded behavior: the XML answer always carries these containers — <FailureReasons/> as a present but empty element, a ProgressSummary whose counters are 0 and whose Timers carries ElapsedTimeInActiveSeconds, and <AccessControlGrants/> inside S3PutObjectCopy — even for a job that has run no tasks and failed for no reason. Elsewhere in the same corpus the empty <Filter/> inside ManifestGenerator.S3JobManifestGenerator is likewise present.
Emulator: those keys are absent from the response entirely (FailureReasons: missing, ProgressSummary: missing, Operation.S3PutObjectCopy.AccessControlGrants: missing).
Why: a client that reads job['ProgressSummary']['TotalNumberOfTasks'] to show progress, or iterates job['FailureReasons'], raises a missing-key error instead of reading a modeled member with its zero/empty value — the common 'nothing has happened yet' case is exactly the one that breaks.
Fix: the DescribeJob response serializer (and the job state it reads): emit modeled structure/list containers as present-but-empty elements, and populate ProgressSummary counters and Timers with zeros for a job with no tasks.
Traces: s3c-batch-copy-new-object-content-length-floor#task#7 (also task#9 in the same fixture).

Cause 3 of 3: DeleteStorageLensConfiguration's empty success answer carries a Content-Type header.
AWS: Smithy DeleteStorageLensConfiguration — DELETE /v20180820/storagelens/{ConfigId}, hostPrefix '{AccountId}.', input ConfigId (httpLabel, pattern ^[a-zA-Z0-9\-\_]+$) and AccountId, output shape Unit. Recorded behavior: the success answer is a bodyless response (recorded status 204) with NO Content-Type header, because there is no payload to describe.
Emulator: returns the correct 204 but adds 'content-type: application/xml' to a response with no body.
Why: a client or proxy that trusts Content-Type and attempts to parse the (zero-byte) body as XML gets a parse error on a successful delete, and the response does not match what AWS puts on the wire for a Unit-output operation.
Fix: the s3control response serializer / handler return path for Unit-output operations — do not attach a body content type when no body is emitted.
Traces: s3c-storage-lens-delete-config-id-dot-refused-underscore-deleted#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (score 91.6%, 32 mismatched steps of 380). Three net-new divergence clusters, none carrying stub_path or owned_by:

Cause 1 — GetAccessPoint, fixture s3control-access-point-creation-date-is-utc-iso8601-with-z, step task#3, status 200 on both sides: $.GetAccessPointResult.CreationDate: value_mismatch (expected '<shaped-not-asserted>' — i.e. the recorded UTC ISO-8601 'Z' shape — got '2026-12-11T00:17:32.900228Z'). Model: GetAccessPointResult.CreationDate -> com.amazonaws.s3control#CreationDate (timestamp, no timestampFormat override; restXml default date-time).

Cause 2 — DescribeJob, fixture s3c-batch-copy-new-object-content-length-floor, steps task#7 and task#9 (2 affected), status 200 on both sides: $.DescribeJobResult.Job.FailureReasons: missing (expected '' i.e. an empty element, got None); $.DescribeJobResult.Job.ProgressSummary: missing (expected {'NumberOfTasksFailed': '0', 'NumberOfTasksSucceeded': '0', 'Timers': {'ElapsedTimeInActiveSeconds': '0'}, 'TotalNumberOfTasks': '1'}, got None); $.DescribeJobResult.Job.Operation.S3PutObjectCopy.AccessControlGrants: missing (expected '', got None). Model: JobDescriptor declares FailureReasons (JobFailureList), ProgressSummary (JobProgressSummary{TotalNumberOfTasks, NumberOfTasksSucceeded, NumberOfTasksFailed, Timers}), Operation (JobOperation).

Cause 3 — DeleteStorageLensConfiguration, fixture s3c-storage-lens-delete-config-id-dot-refused-underscore-deleted, step task#4, status 204 on both sides: $headers.content-type: unexpected_present (expected None, got 'application/xml'). Model: DeleteStorageLensConfiguration DELETE /v20180820/storagelens/{ConfigId}, output shape Unit (no payload).

## Steps to Reproduce
Replay the three fixture steps named in the issue from trace set simparity-wire-aws-v1 (representative: s3control-access-point-creation-date-is-utc-iso8601-with-z#task#3; plus s3c-batch-copy-new-object-content-length-floor#task#7 and s3c-storage-lens-delete-config-id-dot-refused-underscore-deleted#task#4). By hand, against the s3control endpoint with the {AccountId}. host prefix and x-amz-account-id:

1. Cause 1 — create a bucket, PUT /v20180820/accesspoint/<name> over it, then GET /v20180820/accesspoint/<name> and inspect <CreationDate>: it must be a UTC ISO-8601 instant ending in 'Z' at second or millisecond precision, not a 6-digit microsecond fraction.
2. Cause 2 — create an S3 Batch Operations job whose Operation is S3PutObjectCopy, then GET /v20180820/jobs/<JobId> and inspect DescribeJobResult.Job: <FailureReasons/>, <ProgressSummary> (with TotalNumberOfTasks / NumberOfTasksSucceeded / NumberOfTasksFailed and Timers.ElapsedTimeInActiveSeconds) and <AccessControlGrants/> inside Operation.S3PutObjectCopy must all be present, empty or zero-valued rather than omitted.
3. Cause 3 — PUT a Storage Lens configuration, then DELETE /v20180820/storagelens/<ConfigId>; the answer must be an empty 204 with NO content-type header (the emulator sends content-type: application/xml).
