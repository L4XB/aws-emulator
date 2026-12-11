Issue-Source: trace-sweep-divergence
Issue-Trace: glue-publish-data-quality-result-v2-input-rejections
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-publish-data-quality-result-v2-input-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|PublishDataQualityResultV2|2xx->2xx|$.ResultId
Issue-Commit: 42544c740ade885a4ed3975de42e56ceadf12512

# glue PublishDataQualityResultV2 still mints a ResultId in an emulator-authored dqresult-<hex> form

> _Note: this issue was identified against the code base at commit `42544c740ade885a4ed3975de42e56ceadf12512`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishDataQualityResultV2

## Description
One net-new cause in the glue emulator's data-quality publish path. REOPENS the resolved issue 20261206T015351Z-glue-publishdataqualityresultv2-mints-a-resultid-whose-form-is.md: that issue was moved to issues/things-that-now-work/, but this replay still reports the same cluster (verdict=mismatch, stub_path empty, owned_by empty), so the defect it described is not actually closed and no open issue carries this replay key. A resolved issue cannot own a still-failing step, hence this filing.

Cause 1 of 1: PublishDataQualityResultV2 answers HTTP 200 whose ResultId is not an identifier of the form the service mints.
AWS: recorded behavior only for the identifier's form. Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): PublishDataQualityResultV2 -> PublishDataQualityResultV2Response.ResultId, target glue#HashString, @required, @length min 1 max 255, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$ (printable charset only), documented as the ID of the result; the operation is @idempotent and takes an @idempotencyToken ClientToken (ClientTokenString, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$). The same HashString id is GetDataQualityResult's @required input ResultId, so it is the client-visible handle for the published result. The model constrains only length and charset and pins no prefix or format, and the recording deliberately does not assert the id's bytes - they are minted per publish and are a per-run value - it asserts the id's FORM ('<shaped-not-asserted>'). The requirement is therefore: the 200 body carries an opaque, service-form result handle, minted per publish (distinct per publish unless the caller's idempotency token says otherwise) and re-presentable to GetDataQualityResult. The literal characters of any one run are NOT the requirement.
Emulator: answers HTTP 200 whose $.ResultId is the fixed literal text 'dqresult-' followed by a 32-character lowercase hex digest, which the replay's shape check classifies as a different kind of value than the recorded handle. In that value the only fixed text the emulator authors is the 'dqresult-' prefix and the 32-hex envelope after it; the digest characters observed in this run are a per-run value derived from the request and are not themselves the divergence. Hypothesis: the handler derives the id by hashing the publish request and wrapping that digest in its own 'dqresult-' envelope rather than minting an opaque per-publish identifier. No status or error code diverges here - the status is 200 both sides and the operation returns no error - so the divergence is confined to the response member's form.
Why: ResultId is the only handle a publish returns, and it is the input to GetDataQualityResult and the key by which ListDataQualityResults / ListDataQualityResultsV2 entries are correlated. A client that validates, pattern-matches, length-checks or round-trips the handle through its own store using assumptions taken from AWS accepts it against AWS and rejects or mangles it against the emulator. Worse, because the id is a digest of the request rather than a per-publish handle, two publishes of identical content collide on one id where AWS hands back distinct handles, so a client keying its records by ResultId silently overwrites one result with another and loses a published result.
Fix: the PublishDataQualityResultV2 handler's result-id minting in the glue service crate (the operation's id-generation/state component) plus its output serializer - mint an opaque identifier in the service's form, persist it as the key GetDataQualityResult resolves, and stop wrapping a request digest in an emulator-authored 'dqresult-' envelope. Derive repetition from the caller's ClientToken idempotency, not from request content.
Traces: glue-publish-data-quality-result-v2-input-rejections#task#5.

Related open issues that discuss the same family (an emulator-minted opaque value of the wrong form) but do NOT own this cluster, so a fix closed against them would never re-run this step: 20261207T003427Z-glue-gettables-paging-and-getworkflow-graph-ids-diverge.md (GetTables NextToken form, GetWorkflow node/edge ids) and 20261207T190432Z-glue-200-reads-answer-emulator-authored-document-text.md (emulator-authored document text on 200 reads). Neither carries an Issue-Key or trace for PublishDataQualityResultV2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 232 fixtures replayed, 1709 steps total, 1609 passed, 99 mismatched, 1 blocked, 10 divergence clusters, score 94.1%.

This is the ONLY cluster in the whole corpus with an empty owned_by and an empty stub_path; the other nine are owned by open glue issues.

Cluster: service=glue, operation=PublishDataQualityResultV2, verdict=mismatch, affected_count=1,
fixture glue-publish-data-quality-result-v2-input-rejections step task#5,
divergence key service=glue|PublishDataQualityResultV2|status=200->200|keys=$.ResultId,
expected status 200, actual status 200, stub_path "", owned_by [].
  detail: "$.ResultId: value_mismatch (expected '<shaped-not-asserted>', got 'dqresult-328ec687cf03fa2a1a447f8c7170708e')"

Expected: HTTP 200 whose ResultId is an opaque, service-form data-quality result handle. The corpus reports the recorded value as '<shaped-not-asserted>' - it asserts the id's form and deliberately not its bytes, because the id is minted per publish - and the replay verdict is value_mismatch against that form.

Actual: HTTP 200 whose ResultId is the literal text 'dqresult-' followed by a 32-character lowercase hex digest. The digest shown ('328ec687cf03fa2a1a447f8c7170708e') is this run's per-run value and is NOT the requirement; the divergence is the 'dqresult-<32 hex>' envelope, which is fixed text the emulator authors on every publish. No error code or error message is involved: both sides return 200.

Model evidence (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json, read via smithy_query operation=PublishDataQualityResultV2): output { ResultId -> HashString, required=true, length 1..255, pattern printable-charset-only }; operation is idempotent with ClientToken @idempotencyToken (length 1..64, pattern ^[a-zA-Z0-9_-]+$); modeled errors IdempotentParameterMismatchException/InvalidInputException/OperationTimeoutException/ResourceNumberLimitExceededException (400) and InternalServiceException (500). No modeled prefix or format trait pins the id's form, which is why the AWS requirement for the form is recorded behavior only.

Regression context: 20261206T015351Z-glue-publishdataqualityresultv2-mints-a-resultid-whose-form-is.md is listed as [fixed] and describes exactly this 'dqresult-' + 32-hex envelope, yet the current replay still returns that envelope - so either the fix did not land in the published path or it regressed.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout (do not replay before the clone completes).
2. Replay the simparity-wire-aws-v1 wire corpus against it (replay_wire_corpus). Observe 10 divergence clusters, of which only the PublishDataQualityResultV2 one has an empty owned_by.
3. Replay fixture glue-publish-data-quality-result-v2-input-rejections and run it through to step task#5 - the step that issues a VALID PublishDataQualityResultV2 (required Dimensions, Score, RuleResults and EvaluationContext all present) after the fixture's earlier input-rejection steps.
4. Read the 200 response body's ResultId and compare its FORM - not its literal characters - with the recorded handle's form: the emulator returns the fixed text 'dqresult-' followed by a 32-character lowercase hex digest.
5. Confirm the id is a request digest rather than a per-publish handle: publish twice with identical content and no ClientToken, and observe the SAME id comes back instead of two distinct handles.
6. Feed the returned id to GetDataQualityResult to confirm the emulator resolves only its own envelope form.
