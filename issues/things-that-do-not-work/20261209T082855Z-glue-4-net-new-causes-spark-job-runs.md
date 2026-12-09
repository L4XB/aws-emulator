Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.materialized-view-full-refresh-task-run-succeeds glue.materialized-view-refresh-run-is-listed-for-its-view glue.materialized-view-refresh-run-stopped-on-request glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop glue.stop-upgrade-analysis-named-under-another-job-rejected glue.get-mapping-absent-source-table-rejected glue.data-quality-model-trains-on-row-count-history
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.materialized-view-full-refresh-task-run-succeeds|run#17|AssertionError|assert built["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.materialized-view-refresh-run-is-listed-for-its-view|run#19|AssertionError|assert defined["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.materialized-view-refresh-run-stopped-on-request|run#27|AssertionError|assert build["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop|_wait_for#24|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Key: glue.stop-upgrade-analysis-named-under-another-job-rejected|_analysis_of#23|AssertionError|raise AssertionError(f"job switched to auto reported no analysis id; metadata {meta!r}")
Issue-Key: glue.get-mapping-absent-source-table-rejected|run#14|AssertionError|assert pairs == {("sku", "string", "sku", "string"), ("qty", "long", "qty", "long")}, (
Issue-Key: glue.data-quality-model-trains-on-row-count-history|run#20|AssertionError|assert finished["Status"] == "SUCCEEDED", (
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# glue: 4 net-new causes — Spark job runs never execute (materialized-view flows), GlueVersion=auto starts no upgrade analysis, GetMapping echoes Hive types, DetectAnomalies evaluation run fails

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Four distinct root causes in the Glue surface, each with its own failing check ids. All four must be closed before this issue is done.

Cause 1 of 4: a Glue Spark job run never executes the submitted script, so every materialized-view flow that needs a built Iceberg base table/view reaches no verdict.
AWS: StartJobRun on a `glueetl` job whose Command.ScriptLocation points at a readable S3 script runs that script on a Glue Spark runtime; GetJobRun then reports JobRunState SUCCEEDED and carries no ErrorMessage, and the script's catalog/S3 side effects (here: an Iceberg base table plus an aggregate materialized view over it) are visible afterwards. Smithy: GetJobRun output JobRun.JobRunState (enum JobRunState includes SUCCEEDED/FAILED) and JobRun.ErrorMessage. Recorded behavior pins SUCCEEDED for a valid script.
Emulator: the run settles JobRunState 'FAILED' with the emulator-authored ErrorMessage 'SparkException: this program was given no engine to plan and run a statement on, so none was run' — no script is executed, so no base table, no view and no refresh work ever exist, and the checks' later assertions (refresh run listed for its view, refresh run stopped on request, full-refresh task run) can never be reached.
Why: a client that builds catalog state with a Glue job sees a failed run for a script AWS runs successfully, is handed an error string AWS never emits, and every downstream read (materialized view refresh, view rows) sees nothing.
Fix: the StartJobRun/GetJobRun job-run execution engine and its terminal-state/ErrorMessage bookkeeping (the same family as open issues 20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md and 20261029T185330Z-glue-job-runs-are-recorded-but-never-executed-e42472.md, neither of which carries these materialized-view check ids).
Traces: glue.materialized-view-full-refresh-task-run-succeeds, glue.materialized-view-refresh-run-is-listed-for-its-view, glue.materialized-view-refresh-run-stopped-on-request.

Cause 2 of 4: UpdateJob switching a job to GlueVersion 'auto' enrolls no auto-upgrade analysis, so the job carries no AutoUpgradeMetadata.
AWS: UpdateJob with JobUpdate.GlueVersion = 'auto' puts the job under auto version management; GetJob then reports Job.AutoUpgradeMetadata with AnalysisId of the form ja-<uuid>, Status 'OBSERVING' and SourceVersion equal to the version the job ran before (here the pinned version in the request), and GetJobUpgradeAnalysis(jobName, analysisId) reports that analysis with analysisType 'AUTO_UPGRADE' and a targetVersion later than the source. Smithy: glue#AutoUpgradeMetadata members TargetVersion, SourceVersion, Status (enum AutoUpgradeStatus: OBSERVING, UPGRADING, UPGRADE_SUCCEEDED, UPGRADE_FAILED, STOPPED, WAITING_FOR_CONSENT) and AnalysisId, documented as 'The auto-upgrade assessment information for a job configured with glueVersion=auto'; GlueVersionString pattern ^((\w+\.)+\w+|auto)$ admits 'auto'.
Emulator: UpdateJob is accepted but GetJob returns a Job with no AutoUpgradeMetadata member at all — the checks poll and read {} until their budget expires, so neither the analysis read-back, the stop, nor the cross-job stop refusal ('EntityNotFoundException' / 'AnalysisId for job name is not found') is ever reached.
Why: a client cannot discover the analysis id its own UpdateJob created, so the whole auto-upgrade lifecycle (observe, stop, re-enroll) is unusable and a job pinned back and forth is indistinguishable from one never enrolled.
Fix: the UpdateJob handler's auto-version enrollment (mint the analysis and its AutoUpgradeMetadata in job state) and the GetJob serializer that must emit it; GetJobUpgradeAnalysis/StopJobUpgradeAnalysis then read that state.
Traces: glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop, glue.stop-upgrade-analysis-named-under-another-job-rejected.

Cause 3 of 4: GetMapping reports the catalog column's Hive type verbatim instead of the Glue field type.
AWS: GetMapping maps each source column onto the sink and reports MappingEntry.SourceType/TargetType in Glue's field-type vocabulary, so a column declared in the Data Catalog with Hive type 'bigint' is reported as 'long' (a 'string' column stays 'string'). Smithy: GetMapping output Mapping is a MappingList of MappingEntry {SourceTable, SourcePath, SourceType, TargetPath, TargetType}, each type targeting FieldType; the vocabulary itself is prose-only, so this is recorded behavior only — the recording pins 'long' for a 'bigint' column.
Emulator: the entry for the 'bigint' column comes back with SourceType 'bigint' and TargetType 'bigint' (recorded pairs [('qty','bigint','qty','bigint'), ('sku','string','sku','string')]), i.e. the Hive type is echoed unmapped.
Why: a client generating an ETL script from GetMapping emits a cast to a type name Glue's DynamicFrame ApplyMapping does not use, so the generated mapping is wrong for every integral column.
Fix: the GetMapping handler's column-type projection (Hive catalog type -> Glue FieldType) in the mapping builder.
Traces: glue.get-mapping-absent-source-table-rejected.

Cause 4 of 4: a data-quality ruleset containing a DetectAnomalies rule makes the evaluation run FAIL instead of evaluating it and recording the statistic.
AWS: StartDataQualityRulesetEvaluationRun over a ruleset such as 'Rules = [ RowCount > 0, DetectAnomalies "RowCount" ]' reaches Status SUCCEEDED, publishes ResultIds whose result carries a ProfileId of the form dqprofile-<id>, and records the run's RowCount anomaly statistic in that profile (so the model trained on the statistic history reports SUCCEEDED). Smithy: GetDataQualityRulesetEvaluationRun output Status (TaskStatusType) and ErrorString; GetDataQualityResult output ProfileId; anomaly statistics are read through ListDataQualityStatistics/GetDataQualityModel. Recorded behavior pins SUCCEEDED for this ruleset.
Emulator: the run settles Status 'FAILED' with the emulator-authored ErrorString 'The rule DetectAnomalies "RowCount" was not evaluated, so this run produced no result.' — an error class and wording AWS never emits — so no profile, no statistic and no model history is ever produced.
Why: a client that uses Glue Data Quality anomaly detection gets a hard failure for a ruleset AWS evaluates, and the whole anomaly/statistics/model surface is unreachable.
Fix: the StartDataQualityRulesetEvaluationRun evaluation engine — evaluate DetectAnomalies rules (record the statistic into the run's profile) instead of terminating the run FAILED; the run's terminal-state/ErrorString bookkeeping belongs there too.
Traces: glue.data-quality-model-trains-on-row-count-history.

## Evidence
Cause 1: AssertionError: "the job building the view ended 'FAILED': 'SparkException: this program was given no engine to plan and run a statement on, so none was run'" (also "job defining the view ended 'FAILED': ..." and "the build job ended 'FAILED': ..."); expected JobRunState 'SUCCEEDED' with no ErrorMessage.
Cause 2: AssertionError: "an analysis id on the job switched to auto did not hold within 15s; last read {}" and "job switched to auto reported no analysis id; metadata {}"; expected Job.AutoUpgradeMetadata {AnalysisId: 'ja-<uuid>', Status: 'OBSERVING', SourceVersion: the previously pinned version}.
Cause 3: AssertionError: "GetMapping of the table onto its twin gave [('qty', 'bigint', 'qty', 'bigint'), ('sku', 'string', 'sku', 'string')]"; expected {('sku','string','sku','string'), ('qty','long','qty','long')} — fixed part: the column names and paths come from the request's catalog table, the diverging value is the type name mapping ('bigint' echoed where AWS reports 'long').
Cause 4: AssertionError: "evaluation run over 4 rows ended 'FAILED': 'The rule DetectAnomalies \"RowCount\" was not evaluated, so this run produced no result.'"; expected Status 'SUCCEEDED' and a dqprofile-<id> ProfileId on the result. The quoted ErrorString is entirely emulator-authored; the rule text inside it is taken from the request's Ruleset.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. Cause 1: CreateJob a glueetl job with a script in S3, StartJobRun, then poll GetJobRun for a terminal JobRunState and read ErrorMessage.
3. Cause 2: CreateJob with GlueVersion '4.0', then UpdateJob with JobUpdate.GlueVersion='auto' and poll GetJob for Job.AutoUpgradeMetadata; then GetJobUpgradeAnalysis/StopJobUpgradeAnalysis with the reported AnalysisId.
4. Cause 3: CreateDatabase, CreateTable with columns [{sku,string},{qty,bigint}] twice, then GetMapping(Source=table, Sinks=[twin]) and read each MappingEntry SourceType/TargetType.
5. Cause 4: CreateDataQualityRuleset with 'Rules = [ RowCount > 0, DetectAnomalies "RowCount" ]' over a Glue table, StartDataQualityRulesetEvaluationRun, then poll GetDataQualityRulesetEvaluationRun for its terminal Status and ErrorString.
