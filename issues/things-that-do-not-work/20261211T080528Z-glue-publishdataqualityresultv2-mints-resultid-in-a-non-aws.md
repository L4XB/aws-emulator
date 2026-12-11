Issue-Source: trace-sweep-divergence
Issue-Trace: glue-publish-data-quality-result-v2-input-rejections
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-publish-data-quality-result-v2-input-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|PublishDataQualityResultV2|2xx->2xx|$.ResultId
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# Glue PublishDataQualityResultV2 mints ResultId in a non-AWS shape

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishDataQualityResultV2

## Description
One cause: the identifier PublishDataQualityResultV2 returns for a successfully published data-quality result does not have the form AWS issues for that member.

Cause 1 of 1: PublishDataQualityResultV2 answers 200 with a ResultId whose issued form fails the recorded shape assertion for that member; the emulator composes it as the literal prefix 'dqresult-' followed by a 32-character lowercase hex digest.

AWS: PublishDataQualityResultV2 returns a single required output member ResultId (Smithy: PublishDataQualityResultV2Response.ResultId targets com.amazonaws.glue#HashString, required, @length min 1 max 255, @pattern '^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$' — a broad printable-character class that states no identifier format). Because the model states no format, this is recorded behavior only: the recording is the statement of the issued form, and the fixture asserts that FORM rather than a literal (the expectation is reported as '<shaped-not-asserted>', i.e. the per-run value is deliberately not compared). The result id that AWS issues here is the same identifier a client then hands to GetDataQualityResultV2 / BatchGetDataQualityResult as resultId, so its issued form is part of the contract between those operations.

Emulator: the handler mints the value from its generic digest allocator — a fixed 'dqresult-' prefix concatenated with a 32-character lowercase hex digest (the replayed step returned 'dqresult-a50fb667310b12766f2d2549ad0debe3'; that exact digest is a per-run value and is NOT the requirement — only the issued form is). The recorded shape rejects that form.

Why: a client that validates, parses or routes on the result identifier it gets back — a tool that checks the id before persisting it, or that derives routing/partitioning from its structure before re-reading the result through GetDataQualityResultV2 — rejects or mis-handles a value AWS would never issue, even though the publish itself reported success. The failure surfaces one call later, at the read, rather than at the publish.

Fix: the ResultId allocator behind the PublishDataQualityResultV2 handler (the data-quality result-id minting used when the published result is recorded into state), not the response serializer's field binding, which is correct.

Related: the open issue 20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md ('Glue mints pagination tokens, run ids, graph node ids and URLs in non-AWS shapes') reports the same underlying fault for GetTables NextToken, StartDataQualityRulesetEvaluationRun RunId ('dqrun-' + 32 hex), GetDashboardUrl Url and GetWorkflow graph node ids. It does NOT carry this step's replay key, so this ResultId cause is filed separately; a fixer closing that issue should expect the same digest-allocator root cause here.

Traces: glue-publish-data-quality-result-v2-input-rejections#task#5.

## Evidence
Replayed step glue-publish-data-quality-result-v2-input-rejections#task#5 (glue PublishDataQualityResultV2):

Status: expected 200, got 200 — the status is correct.
Body: $.ResultId value_mismatch — expected the recorded issued form for that member (reported as '<shaped-not-asserted>', a shape assertion rather than a literal), got 'dqresult-a50fb667310b12766f2d2549ad0debe3' (prefix 'dqresult-' + 32 lowercase hex characters).

No other member of the response diverges, and no error code or message is involved (this is a 200 path). The digest itself is per-run and is not asserted; the divergence is that the form the emulator mints fails the recorded form for ResultId.

Model cited: PublishDataQualityResultV2Response.ResultId -> HashString, required, @length(1,255), @pattern '^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$' (no identifier format stated, hence 'recorded behavior only').

## Steps to Reproduce
1. Replay trace set simparity-wire-aws-v1 against the emulator.
2. Inspect fixture glue-publish-data-quality-result-v2-input-rejections, step task#5 — the PublishDataQualityResultV2 call that is accepted (200) after the fixture's earlier input-rejection steps.
3. Compare the response's $.ResultId against the step's recorded shape assertion for that member: the step asserts the issued FORM of the identifier, not a literal value, so the per-run digest is irrelevant.
4. Observe the emulator returns 'dqresult-' followed by a 32-character lowercase hex digest, which fails that assertion.
