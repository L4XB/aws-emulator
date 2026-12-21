Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.find-matches-transform-without-primary-key-rejected glue.import-labels-from-empty-label-file-rejected glue.ml-transform-get-returns-created-members-and-table-schema glue.ml-transform-max-capacity-beside-worker-type-rejected glue.ml-transform-task-run-security-configuration-without-kms-key-rejected glue.update-ml-transform-merges-find-matches-parameters glue.create-workflow-rejects-max-concurrent-runs-below-one glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition glue.create-crawler-new-folders-only-with-table-updates-rejected glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration glue.data-quality-run-on-uncataloged-table-rejected glue.statistic-annotation-batch-across-two-statistics-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.find-matches-transform-without-primary-key-rejected|run#8|AssertionError|assert isinstance(transform_id, str) and re.fullmatch(r"tfm-[0-9a-f]{40}", transform_id), (
Issue-Key: glue.import-labels-from-empty-label-file-rejected|_matcher#9|AssertionError|assert isinstance(transform_id, str) and re.fullmatch(r"tfm-[0-9a-f]{40}", transform_id), (
Issue-Key: glue.ml-transform-get-returns-created-members-and-table-schema|run#22|AssertionError|assert re.fullmatch(r"tfm-[0-9a-f]+", transform_id), (
Issue-Key: glue.ml-transform-max-capacity-beside-worker-type-rejected|run#29|AssertionError|assert re.fullmatch(r"tfm-[0-9a-f]+", control_id or ""), (
Issue-Key: glue.ml-transform-task-run-security-configuration-without-kms-key-rejected|run#38|AssertionError|assert re.fullmatch(r"tfm-[0-9a-f]+", control_id or ""), (
Issue-Key: glue.update-ml-transform-merges-find-matches-parameters|run#6|AssertionError|assert isinstance(transform_id, str) and re.fullmatch(r"tfm-[0-9a-f]{40}", transform_id), (
Issue-Key: glue.create-workflow-rejects-max-concurrent-runs-below-one|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: glue.create-crawler-new-folders-only-with-table-updates-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected the call to be refused, it returned {result!r}")
Issue-Key: glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answered!r}")
Issue-Key: glue.data-quality-run-on-uncataloged-table-rejected|run#20|AssertionError|assert (code, message) == ("InvalidInputException", "Entity Not Found"), (
Issue-Key: glue.statistic-annotation-batch-across-two-statistics-rejected|run#35|AssertionError|assert got == want, f"a batch over two statistics answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue mints malformed MLTransform ids and skips validation on workflows, crawlers and data-quality runs

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMLTransform

## Description
Six causes in the Glue ML-transform, workflow, crawler and data-quality surface.

Cause 1 of 6 — the TransformId CreateMLTransform mints has the wrong shape. AWS: a Glue ML transform id is the literal prefix 'tfm-' followed by 40 lowercase hex digits (Smithy types TransformId as HashString @length 1..255, so the shape is recorded behavior, not a model constraint). Emulator: returns a bare 32-hex-character string with no prefix (e.g. '1f5ff3abad479c3a85f43949e70d099e'). Why: clients and templates that parse, validate or build ARNs from a transform id (and anything matching ^tfm-[0-9a-f]{40}$) reject every id the emulator issues, so the whole ML-transform surface is unusable even though the operations answer 200. Fix: the id minting in the CreateMLTransform handler (and wherever transform ids are generated). Traces: the six check ids below.

Cause 2 of 6 — MaxConcurrentRuns below 1 is accepted. AWS: CreateWorkflow and UpdateWorkflow refuse MaxConcurrentRuns 0 (or negative) with InvalidInputException, and the refused UpdateWorkflow leaves the stored definition untouched. Emulator: both answer HTTP 200 and store the value. Why: a workflow is created in a state AWS forbids, and a client's validation test passes where AWS would have failed. Fix: CreateWorkflow/UpdateWorkflow input validation. Traces: glue.create-workflow-rejects-max-concurrent-runs-below-one, glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition.

Cause 3 of 6 — an incompatible crawler configuration is accepted. AWS: CreateCrawler combining the CRAWL_NEW_FOLDERS_ONLY recrawl behaviour with a schema-change policy that updates tables is refused with InvalidInputException; the two settings are mutually exclusive. Emulator: answers HTTP 200 with an empty body. Why: the crawler is created in a combination AWS rejects and its later behaviour is undefined. Fix: CreateCrawler input validation. Traces: glue.create-crawler-new-folders-only-with-table-updates-rejected.

Cause 4 of 6 — CreateDataQualityRuleset accepts an unencrypted security configuration. AWS: a data-quality ruleset that names a security configuration without encryption enabled is refused. Emulator: answers 200 and creates the ruleset. Why: a client believes its results are encrypted at rest when AWS would have refused the configuration outright. Fix: CreateDataQualityRuleset input validation. Traces: glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration.

Cause 5 of 6 — the refusal for a run over an uncataloged table. AWS: StartDataQualityRulesetEvaluationRun whose GlueTable data source names a table that is not in the catalog is refused with `InvalidInputException` and the message exactly "Entity Not Found" (fixed text, no table name), and no run is left for the table. Emulator: refuses with `EntityNotFoundException` and "Table <name> not found.". Why: the code a caller branches on is wrong — EntityNotFoundException reads as "the ruleset/run is gone" rather than "your request named a table that is not cataloged". Fix: the StartDataQualityRulesetEvaluationRun handler's data-source resolution refusal. Traces: glue.data-quality-run-on-uncataloged-table-rejected.

Cause 6 of 6 — the multi-statistic annotation refusal message. AWS: BatchPutDataQualityStatisticAnnotation requires every datapoint to name a single StatisticId and refuses a batch spanning two with InvalidInputException "Operation requires a sinlge statisticId across all datapoints. <n> statisticIds provided" — AWS's fixed text (including its 'sinlge' typo) with the count as the only variable part. Emulator: "Invalid InclusionAnnotations: the list must refer to a single StatisticId across multiple ProfileIds". Why: a caller matching the documented sentence does not recognise the refusal. Fix: the BatchPutDataQualityStatisticAnnotation handler's refusal message. Traces: glue.statistic-annotation-batch-across-two-statistics-rejected.

## Evidence
Cause 1: glue.ml-transform-max-capacity-beside-worker-type-rejected — "TransformId has an unexpected shape: '1f5ff3abad479c3a85f43949e70d099e'"; glue.find-matches-transform-without-primary-key-rejected / glue.import-labels-from-empty-label-file-rejected / glue.update-ml-transform-merges-find-matches-parameters — "CreateMLTransform returned a TransformId of 32 characters, not tfm- and 40 hex digits"; glue.ml-transform-get-returns-created-members-and-table-schema — "TransformId has an unexpected shape (length 32)".
Cause 2: glue.create-workflow-rejects-max-concurrent-runs-below-one — 200 {'Name': 'sim2real-wf-zero-...'}; glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition — 200.
Cause 3: glue.create-crawler-new-folders-only-with-table-updates-rejected — 200 with an empty body.
Cause 4: glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration — 200 {'Name': 'sim2real-dqenc-rules-...'}.
Cause 5: glue.data-quality-run-on-uncataloged-table-rejected — got ('EntityNotFoundException', 'Table orders not found.'), expected ('InvalidInputException', 'Entity Not Found').
Cause 6: glue.statistic-annotation-batch-across-two-statistics-rejected — got 'Invalid InclusionAnnotations: the list must refer to a single StatisticId across multiple ProfileIds', expected 'Operation requires a sinlge statisticId across all datapoints. 2 statisticIds provided'.

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros: glue.create_ml_transform(...) and inspect TransformId — it is 32 hex characters, AWS returns 'tfm-' + 40 hex; glue.create_workflow(Name='w', MaxConcurrentRuns=0) — expect InvalidInputException, emulator answers 200; start a data-quality ruleset evaluation run over a table that is not cataloged and compare the error code and message.
