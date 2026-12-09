Issue-Source: trace-sweep-divergence
Issue-Trace: glue-job-bookmark-after-tracked-run-and-reset
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-job-bookmark-after-tracked-run-and-reset glue-job-source-control-push-then-pull-restores-definition glue-job-upgrade-analysis-observe-stop glue-job-upgrade-analysis-stop
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.DPUSeconds
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.ExecutionArguments.--SOURCE_PATH
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.ExecutionArguments.--TempDir
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.ExecutionArguments.--job-bookmark-option
Issue-Key: glue|GetJobBookmark|2xx->2xx|$.JobBookmarkEntry.JobBookmark
Issue-Key: glue|GetJobBookmark|2xx->2xx|$.JobBookmarkEntry.Run
Issue-Key: glue|GetJobBookmark|2xx->2xx|$.JobBookmarkEntry.Version
Issue-Key: glue|ResetJobBookmark|4xx->4xx|$.Message
Issue-Key: glue|ResetJobBookmark|2xx->2xx|$.JobBookmarkEntry.Run
Issue-Key: glue|ResetJobBookmark|2xx->2xx|$.JobBookmarkEntry.Version
Issue-Key: glue|GetJob|2xx->2xx|$.Job.Description
Issue-Key: glue|GetJob|2xx->2xx|$.Job.SourceControlDetails.LastCommitId
Issue-Key: glue|GetJob|2xx->2xx|$.Job.SourceControlDetails.LastSyncTimestamp
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.GlueVersion
Issue-Key: glue|GetJobRun|2xx->2xx|$.JobRun.UpgradeAnalysisMetadata
Issue-Key: glue|GetJob|2xx->2xx|$.Job.AutoUpgradeMetadata
Issue-Key: glue|GetJob|2xx->2xx|$.Job.CurrentGlueVersion
Issue-Key: glue|GetJob|2xx->2xx|$.Job.AutoUpgradeMetadata.AnalysisId
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue job run, bookmark, source-control and upgrade-analysis reads omit run metadata

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
Eight causes across the Glue job-run surface: a job run's own arguments and consumption are not reported, the job bookmark does not advance per run, the source-control pull does not restore the pushed definition, and an upgrade analysis never records its metadata on the job or the run.

AWS (general): GetJobRun echoes the run's effective ExecutionArguments (the --key arguments the run was started with, merged with the job's defaults) and reports DPUSeconds for the run. A bookmark-enabled run advances JobBookmarkEntry.Run and .Version by one per tracked run and ResetJobBookmark advances them again. UpdateJobFromSourceControl restores the definition that was pushed, so GetJob reports the pushed Description plus SourceControlDetails.LastCommitId and LastSyncTimestamp. Starting an upgrade analysis records AutoUpgradeMetadata (AnalysisId, SourceVersion, Status, TargetVersion) and CurrentGlueVersion on the job and UpgradeAnalysisMetadata on the run, and the run reports the concrete GlueVersion rather than the literal "auto" the request asked for (Smithy: GlueVersionString pattern ^((\\w+\\.)+\\w+|auto)$ — "auto" is a request-side selector, and the resolved version is what the run reports).

Emulator (general): these members are absent or frozen at their initial values.

Why: a client reading a run cannot see which arguments it ran with or what it cost; a bookmark-driven incremental pipeline reads the same Run/Version forever and so reprocesses or skips data; a source-control round trip silently loses the pushed definition; and the entire auto-upgrade analysis feature is unobservable, so the status a caller polls for never appears.

Fix: the job-run state and GetJobRun serializer (ExecutionArguments, DPUSeconds, resolved GlueVersion, UpgradeAnalysisMetadata), the job-bookmark state (per-run Run/Version advance and the ResetJobBookmark message), the UpdateJobFromSourceControl handler, and the upgrade-analysis state behind GetJob (AutoUpgradeMetadata, CurrentGlueVersion). The open issues 20261209T082855Z-glue-4-net-new-causes-spark-job-runs.md (GlueVersion=auto starts no upgrade analysis) and 20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md describe adjacent job-execution gaps but carry none of these steps' replay keys.

Cause 1 of 8: GetJobRun omits JobRun.DPUSeconds and the three --SOURCE_PATH / --TempDir / --job-bookmark-option entries of JobRun.ExecutionArguments. Trace: glue-job-bookmark-after-tracked-run-and-reset#task#8.
Cause 2 of 8: GetJobBookmark reports Run 1 / Version 1 after the second tracked run (AWS: 2 / 2) and its JobBookmark payload fails the recorded shape. Trace: glue-job-bookmark-after-tracked-run-and-reset#task#9.
Cause 3 of 8: ResetJobBookmark for a run with no continuation. AWS Message: "Continuation for job JobBookmark for accountId=<accountId>, jobName=<jobName>, runId=<runId> does not exist. not found" — fixed text with the account id, job name and run id from the request. Emulator: "Continuation for job <jobName> not found". Trace: glue-job-bookmark-after-tracked-run-and-reset#task#10.
Cause 4 of 8: ResetJobBookmark's own response reports Run 2 / Version 2 where AWS reports 3 / 3 (the reset is itself a version bump). Trace: glue-job-bookmark-after-tracked-run-and-reset#task#12.
Cause 5 of 8: after UpdateJobFromSourceControl, GetJob still reports the Glue-only Description instead of the pushed one, and omits Job.SourceControlDetails.LastCommitId and .LastSyncTimestamp. Trace: glue-job-source-control-push-then-pull-restores-definition#task#12.
Cause 6 of 8: GetJobRun for an upgrade-analysis run omits JobRun.DPUSeconds and JobRun.UpgradeAnalysisMetadata (AnalysisId, GlueVersion, ScriptLocation) and reports GlueVersion as the literal 'auto' instead of the resolved version. Trace: glue-job-upgrade-analysis-observe-stop#setup#8.
Cause 7 of 8: GetJob omits Job.AutoUpgradeMetadata and Job.CurrentGlueVersion for a job under analysis. Trace: glue-job-upgrade-analysis-observe-stop#task#9.
Cause 8 of 8: the same omission never resolves under polling — Job.AutoUpgradeMetadata.AnalysisId was still absent after 20 polls. Trace: glue-job-upgrade-analysis-stop#task#7.

## Evidence
Cause 1: $.JobRun.DPUSeconds missing; $.JobRun.ExecutionArguments.--TempDir / .--job-bookmark-option / .--SOURCE_PATH all missing.
Cause 2: $.JobBookmarkEntry.Run expected 2 got 1; .Version expected 2 got 1; .JobBookmark failed the recorded shape.
Cause 3: $.Message expected 'Continuation for job JobBookmark for accountId=<acct>, jobName=<job>, runId=<run> does not exist. not found', got 'Continuation for job <job> not found'.
Cause 4: $.JobBookmarkEntry.Run expected 3 got 2; .Version expected 3 got 2.
Cause 5: $.Job.Description expected 'definition pushed to the repository', got 'definition edited in glue only'; $.Job.SourceControlDetails.LastCommitId and .LastSyncTimestamp missing.
Cause 6: $.JobRun.DPUSeconds missing; $.JobRun.GlueVersion expected '4.0', got 'auto'; $.JobRun.UpgradeAnalysisMetadata missing (expected AnalysisId/GlueVersion/ScriptLocation).
Cause 7: $.Job.AutoUpgradeMetadata missing (expected AnalysisId/SourceVersion/Status 'OBSERVING'/TargetVersion); $.Job.CurrentGlueVersion missing (expected '4.0').
Cause 8: same members missing; $.Job.AutoUpgradeMetadata.AnalysisId still absent after 20 poll attempts.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-job-bookmark-after-tracked-run-and-reset#task#8, #task#9, #task#10 and #task#12; glue-job-source-control-push-then-pull-restores-definition#task#12; glue-job-upgrade-analysis-observe-stop#setup#8 and #task#9; glue-job-upgrade-analysis-stop#task#7.
