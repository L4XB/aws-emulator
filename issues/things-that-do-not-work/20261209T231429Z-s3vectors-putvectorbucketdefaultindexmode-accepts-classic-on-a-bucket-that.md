Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3vectors.put-vector-bucket-default-index-mode-classic-rejected s3vectors.update-index-mode-enhanced-serves-starts-with-prefilter
Issue-Shape-Id: com.amazonaws.s3vectors#S3Vectors
Issue-Key: s3vectors.put-vector-bucket-default-index-mode-classic-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Key: s3vectors|QueryVectors|ValidationException
Issue-Finder-Service: com.amazonaws.s3vectors#S3Vectors
Issue-Trace-Services: com.amazonaws.s3vectors#S3Vectors
Issue-Commit: d34f69eddb80721702c5e2265b4cb6565f5188d8

# s3vectors: PutVectorBucketDefaultIndexMode accepts CLASSIC on a bucket that does not support it, and QueryVectors refuses the $startsWith metadata filter operator

> _Note: this issue was identified against the code base at commit `d34f69eddb80721702c5e2265b4cb6565f5188d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutVectorBucketDefaultIndexMode

## Description
TWO root causes found by the behavioral replay of simparity-behavioral-aws-v1, both on s3vectors. A fixer must close BOTH causes below before submitting.

Model consulted: services/service-com-amazonaws-s3vectors-s3vectors/smithy-model/com-amazonaws-s3vectors-s3vectors.json (S3Vectors, restJson1).

Related open issue, named for context only and NOT treated as covering these checks (the replay did not mark either check OWNED by it): 20261209T111459Z-s3vectors-classic-index-mode-writes-are-not-gated.md was raised from the WIRE corpus and its Cause 1 describes the same ungated CLASSIC bucket-default write as Cause 1 here, keyed on s3vectors|PutVectorBucketDefaultIndexMode|4xx->2xx. Cause 1 here is the BEHAVIORAL grounding of that same defect (check id below); if that issue is fixed first, re-replaying this check should close Cause 1. Cause 2 is net-new and appears in no open issue.

=== Cause 1 of 2: PutVectorBucketDefaultIndexMode accepts defaultIndexMode=CLASSIC on a vector bucket that does not support CLASSIC ===
AWS: Smithy models PutVectorBucketDefaultIndexMode (POST /PutVectorBucketDefaultIndexMode, success 200, @idempotent) with required input member defaultIndexMode targeting the IndexMode enum (CLASSIC | ENHANCED), and ValidationException (errorKind client, httpError 400 [defaulted]) among its modeled errors. CLASSIC is not open to every vector bucket: UpdateIndexModeInput$indexMode documents "You can specify CLASSIC only for a vector index in a vector bucket created before September 30, 2026", and the same support question governs the bucket-level default. Recorded behavior for a vector bucket created now (one that does NOT support CLASSIC): HTTP 400, error code ValidationException, message the fixed sentence "defaultIndexMode cannot be set to CLASSIC because this vector bucket does not support CLASSIC mode". That sentence is ENTIRELY fixed text — it names only the input member (defaultIndexMode) and the bucket's lack of support, and interpolates NO value from the request or the store (no bucket name, no ARN, no date, no mode value). The bucket's stored default is left untouched, so a following GetVectorBucket still reports the default it legitimately holds (ENHANCED for a bucket created after the cutoff), and an index created afterwards inherits that same ENHANCED default.
Emulator: the call SUCCEEDS. Replay detail: "AssertionError: expected a refusal, but the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...'content-length': '2'...}}" — HTTP 200 with an empty JSON body, and the CLASSIC mode is stored on the bucket. The handler resolves the bucket, applies authorization and assigns input.default_index_mode onto the bucket record with no CLASSIC-availability check; the predicate state::index_mode::classic_available that the index-level operation already consults is never called on this path.
Why: a client that asks for a mode this bucket cannot have is told it succeeded. Code that relies on AWS's 400 to fall back to ENHANCED, to surface the error to an operator, or to abort provisioning instead proceeds against a bucket whose recorded default is a mode AWS would never have stored — and every later read of that bucket, and the indexMode of every index minted from it, then disagrees with AWS. A test asserting the refusal passes against AWS and fails here.
Fix: the PutVectorBucketDefaultIndexMode handler's validation, before it mutates the bucket record — gate a CLASSIC default on the same bucket-creation-time availability predicate the index-level operation uses, and refuse with the ValidationException sentence above; the refusal must precede the write so the stored default is unchanged.
Traces: behavioral check s3vectors.put-vector-bucket-default-index-mode-classic-rejected (the check also exercises Cause 2 further down, after the refusal it never got).

=== Cause 2 of 2: QueryVectors refuses the $startsWith metadata filter operator as "Invalid filter" ===
AWS: Smithy models QueryVectors (POST /QueryVectors, success 200, @readonly, @paginated) with filter targeting a free-form Document, documented as "Metadata filter to apply during the query" and pointing at S3 Vectors metadata filtering. Recorded behavior only (the model does not enumerate the filter language): a filter clause of the form {"<metadataKey>": {"$startsWith": "<prefix>"}} is a VALID string-prefix comparison. QueryVectors answers HTTP 200 and returns, nearest-first and capped at topK, exactly those vectors whose metadata value for that key begins with the given prefix. On an ENHANCED index the filter is applied BEFORE the vector search, so a topK=1 prefix query returns the nearest MATCHING vector even when the globally nearest vector does not match the prefix. ValidationException is modeled for QueryVectors (400), but a supported operator is not a validation failure.
Emulator: every $startsWith filter is refused. Replay detail: "botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the QueryVectors operation: Invalid filter" (HTTP 400, code ValidationException, message "Invalid filter"). The operator table in the shared filter helper recognises only $eq, $ne, $gt, $gte, $lt, $lte, $in, $nin and $exists; any other $-prefixed operator name falls through to the catch-all that raises the single opaque "Invalid filter" refusal, so a documented operator is reported as invalid input.
Why: prefix filtering is the way clients scope a vector search to a path, tenant or namespace held in metadata. Every such query is refused outright instead of returning results, so an application that filters by prefix cannot query at all against the emulator — and the pre-filter semantics the operator is used to demonstrate (filter first, then rank) are untestable. A client that treats ValidationException as a permanent client error will not retry; a test asserting the filtered result set passes against AWS and fails here.
Fix: the shared metadata-filter helper in the s3vectors state module — add $startsWith to the operator set (operand kind: string; a non-string operand keeps the existing "Invalid filter" refusal) in BOTH the up-front filter validation and the per-vector evaluation, so the two cannot drift, and make the ENHANCED pre-filter path apply it before the nearest-neighbour ranking rather than after the topK cut.
Traces: behavioral check s3vectors.update-index-mode-enhanced-serves-starts-with-prefilter (errored on the first $startsWith query); the same operator is also exercised at the tail of s3vectors.put-vector-bucket-default-index-mode-classic-rejected, which fails earlier on Cause 1.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 144/153 passed (94.1%), 6 mismatched, 3 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service s3vectors scored 92/94 (98%) with the 2 failures below; the 7 cloudformation__s3vectors failures were all marked OWNED by open issues and are skipped.

Cause 1 — [mismatch] s3vectors.put-vector-bucket-default-index-mode-classic-rejected:
  File "check_s3vectors_put_vector_bucket_default_index_mode_classic_rejected.py", line 93, in run
    got = _refusal(lambda: s3v.put_vector_bucket_default_index_mode(
  line 44, in _refusal: raise AssertionError(f"expected a refusal, but the call returned {result!r}")
  AssertionError: expected a refusal, but the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
  The check asserts got == ("ValidationException", "defaultIndexMode cannot be set to CLASSIC because this vector bucket does not support CLASSIC mode") for PutVectorBucketDefaultIndexMode(vectorBucketName=<fresh bucket>, defaultIndexMode="CLASSIC"), after first confirming that the bucket reports defaultIndexMode ENHANCED and that setting ENHANCED is accepted — so the refusal under test is about CLASSIC alone.

Cause 2 — [error] s3vectors.update-index-mode-enhanced-serves-starts-with-prefilter:
  File "client.py", line 1094, in _make_api_call: raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the QueryVectors operation: Invalid filter
  Raised by query_vectors(indexArn=<index arn>, topK=10, queryVector={"float32": [1.0, 0.0, 0.0]}, filter={"path": {"$startsWith": "manuals/eu/"}}). The check's four stored vectors carry metadata path values reports/2026/q1 (nearest to the probe), manuals/eu/setup, manuals/eu/repair and manuals/us/setup; it expects topK=10 + $startsWith 'manuals/eu/' to return ['mid-wanted', 'far-wanted'] nearest-first, and topK=1 + $startsWith 'manuals/' to return ['mid-wanted'] — the nearest MATCHING key, which only a pre-filter produces.

Source read while grounding these (file/line citations only):
  services/service-com-amazonaws-s3vectors-s3vectors/src/state.rs lines 1473-1523 — INVALID_FILTER = "Invalid filter" and FilterOperator::parse, whose match on the operator name lists $eq/$ne/$gt/$gte/$lt/$lte/$in/$nin/$exists and returns invalid_filter() for anything else (line 1516); lines 1669-1679 document that operator set as the whole filter language.
  services/service-com-amazonaws-s3vectors-s3vectors/src/state.rs lines 1536-1568 — classify_clause, the other half of the same operator resolution.
  services/service-com-amazonaws-s3vectors-s3vectors/src/state/index_mode.rs lines 33-51 — classic_available(bucket_creation_time) and CLASSIC_NOT_SUPPORTED, the availability predicate the bucket-level default write never consults.
  services/service-com-amazonaws-s3vectors-s3vectors/src/ops/put_vector_bucket_default_index_mode.rs — the handler that stores defaultIndexMode without that gate.

Requirement vs per-run values: the requirements are the HTTP statuses (400 for a CLASSIC bucket default on a bucket that does not support CLASSIC, 200 for a $startsWith query), the error code ValidationException, the fixed sentence "defaultIndexMode cannot be set to CLASSIC because this vector bucket does not support CLASSIC mode" (wholly fixed text naming only the defaultIndexMode member; no bucket name, ARN, date or mode value is interpolated), the untouched stored default a refused write leaves behind, and the $startsWith result set rule (vectors whose metadata string value begins with the operand, ranked nearest-first, pre-filtered before the topK cut on an ENHANCED index). The bucket/index names, ARNs, timestamps, coordinate values and request ids in these checks are per-run and are not part of any requirement.

## Steps to Reproduce
0. git_clone, then run_behavioral_suite; re-replay s3vectors.put-vector-bucket-default-index-mode-classic-rejected and s3vectors.update-index-mode-enhanced-serves-starts-with-prefilter to confirm the fix.
1. Cause 1: CreateVectorBucket(vectorBucketName=<fresh lower-case name>) — a bucket created now, i.e. one that does NOT support CLASSIC. Confirm GetVectorBucket reports defaultIndexMode "ENHANCED" and that PutVectorBucketDefaultIndexMode(..., defaultIndexMode="ENHANCED") is accepted.
2. POST /PutVectorBucketDefaultIndexMode with vectorBucketName=<that name> and defaultIndexMode="CLASSIC". Observe HTTP 200 with body {}. Expected: HTTP 400, error code ValidationException, message "defaultIndexMode cannot be set to CLASSIC because this vector bucket does not support CLASSIC mode".
3. Then GetVectorBucket on the same bucket: defaultIndexMode must still read "ENHANCED"; and CreateIndex(indexName=<fresh name>, dataType=float32, dimension=2, distanceMetric=euclidean) followed by GetIndex must report indexMode "ENHANCED".
4. Cause 2: on an ENHANCED index of dimension 3 (distanceMetric cosine), PutVectors with four vectors carrying metadata key "path": near-other [1,0,0] path "reports/2026/q1"; mid-wanted [0.75,0.5,0] path "manuals/eu/setup"; far-wanted [0,0,1] path "manuals/eu/repair"; far-sibling [0,1,0] path "manuals/us/setup".
5. QueryVectors(indexArn=<arn>, topK=10, queryVector={"float32":[1,0,0]}, filter={"path": {"$startsWith": "manuals/eu/"}}). Observe HTTP 400 ValidationException "Invalid filter". Expected HTTP 200 with vectors [mid-wanted, far-wanted] in that order.
6. Repeat with topK=1 and filter {"path": {"$startsWith": "manuals/"}}. Observe the same 400. Expected HTTP 200 with the single nearest MATCHING key [mid-wanted] — note the globally nearest vector (near-other) does not match the prefix, so returning [] or [near-other] is also wrong: the filter is applied before the search.
