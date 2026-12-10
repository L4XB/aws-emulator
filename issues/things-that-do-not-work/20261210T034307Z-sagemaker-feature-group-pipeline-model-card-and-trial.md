Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-feature-group-update-additions-and-online-ttl
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-feature-group-update-additions-and-online-ttl sagemaker-pipeline-update-records-a-new-version sagemaker-model-card-export-job-listing sagemaker-pipeline-callback-failure-retry-relabel-and-success experiment-trial-component-epoch-millisecond-timestamps
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeFeatureGroup|2xx->2xx|$
Issue-Key: sagemaker|DescribeFeatureGroup|2xx->2xx|$.LastUpdateStatus
Issue-Key: sagemaker|DescribeFeatureGroup|2xx->2xx|$.LastUpdateStatus.Status
Issue-Key: sagemaker|DescribePipeline|2xx->2xx|$.PipelineVersionDisplayName
Issue-Key: sagemaker|ListModelCardExportJobs|2xx->2xx|$.ModelCardExportJobSummaries[*].ModelCardVersion
Issue-Key: sagemaker|ListPipelineExecutionSteps|2xx->2xx|$.PipelineExecutionSteps[*].AttemptCount
Issue-Key: sagemaker|DescribeTrial|2xx->2xx|$.DisplayName
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker feature-group, pipeline, model-card and trial responses omit or miscount members

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFeatureGroup

## Description
Six independent net-new root causes under the `sagemaker` service heading: a 200 response omits a declared member or reports a counter/version AWS reports differently. This issue bundles SIX causes (Cause 1 of 6 ... Cause 6 of 6) and ALL SIX must be closed before submitting.

Cause 1 of 6: DescribeFeatureGroup never reports LastUpdateStatus, so an UpdateFeatureGroup can never be confirmed.
AWS:      Smithy: DescribeFeatureGroup's output declares LastUpdateStatus (structure with a required Status enum and an optional FailureReason) — the documented way to learn whether the last update succeeded. Recorded AWS reports LastUpdateStatus={'Status': 'Successful'} after a FeatureAdditions update is applied.
Emulator: the member is absent on every describe, and the fixture's poll for Status=Successful runs out at the 180s cap.
Why:      UpdateFeatureGroup is asynchronous; LastUpdateStatus is the ONLY signal that the addition landed. With the member missing, a client either blocks forever waiting for Successful or proceeds while the group may not yet carry the new features.
Fix:      feature-group state must record the outcome of the last update and DescribeFeatureGroup's serializer must emit LastUpdateStatus.
Traces:   sagemaker-feature-group-update-additions-and-online-ttl#task#4.

Cause 2 of 6: the same member is missing on the post-update describe later in the same flow, where the feature additions themselves are already visible.
AWS:      as Cause 1: LastUpdateStatus={'Status': 'Successful'}.
Emulator: absent, even though the FeatureDefinitions list already shows the added features.
Why:      as Cause 1 — this cluster shows the member is never served, not merely served late, so no amount of polling converges.
Fix:      as Cause 1; separate replay key, must be re-run to confirm.
Traces:   sagemaker-feature-group-update-additions-and-online-ttl#task#9.

Cause 3 of 6: DescribePipeline omits PipelineVersionDisplayName.
AWS:      Smithy: DescribePipeline's output declares PipelineVersionDisplayName (PipelineVersionName, @length 1..82). Recorded AWS reports 'V1' for the first version of a pipeline after an UpdatePipeline records a new version.
Emulator: the member is absent.
Why:      the version display name is how a client (and the console) identifies which pipeline version a describe refers to; without it, versions are indistinguishable except by id and a client cannot tell which version it is looking at.
Fix:      pipeline-version state must assign the default version display name and DescribePipeline's serializer must emit it.
Traces:   sagemaker-pipeline-update-records-a-new-version#task#5.

Cause 4 of 6: ListModelCardExportJobs reports the wrong ModelCardVersion in its summaries.
AWS:      Smithy: ModelCardExportJobSummary carries ModelCardVersion (integer) — the version of the card the export job was created against. Recorded AWS reports 0 for an export job created without an explicit ModelCardVersion, i.e. the "latest/unspecified" sentinel.
Emulator: reports 1, substituting the card's concrete version number.
Why:      a client that correlates export jobs with the card version they were requested for, or that re-requests an export for the same version, keys off this number; the emulator reports a version the request never named, so the correlation is wrong.
Fix:      model-card-export-job state must store the ModelCardVersion as requested (0 when unspecified) and the listing serializer must report it unchanged.
Traces:   sagemaker-model-card-export-job-listing#task#5 (cluster also covers task#6).

Cause 5 of 6: ListPipelineExecutionSteps reports an inflated AttemptCount.
AWS:      Smithy: PipelineExecutionStep carries AttemptCount (integer). Recorded AWS reports AttemptCount=1 for a callback step that failed once and was retried by re-sending the callback — i.e. AWS counts attempts the way the recording shows, not once per callback message.
Emulator: reports 2 for the same step.
Why:      AttemptCount drives retry dashboards and "has this step been retried too often" guards; an off-by-one inflation trips those guards early and misreports reliability.
Fix:      pipeline-execution-step state must increment AttemptCount only on an actual step attempt, matching the recorded counting rule.
Traces:   sagemaker-pipeline-callback-failure-retry-relabel-and-success#task#12 (cluster also covers task#18).

Cause 6 of 6: DescribeTrial omits DisplayName.
AWS:      Smithy: DescribeTrial's output declares DisplayName; recorded AWS reports it — defaulted to the TrialName when CreateTrial supplies no explicit display name.
Emulator: the member is absent.
Why:      experiment tooling renders trials by DisplayName; with the member missing a client has nothing to show and cannot tell a defaulted display name from an unset one.
Fix:      trial state must default DisplayName to TrialName at create time and DescribeTrial's serializer must emit it.
Traces:   experiment-trial-component-epoch-millisecond-timestamps#task#6.

## Evidence
Cause 1 — sagemaker-feature-group-update-additions-and-online-ttl#task#4, DescribeFeatureGroup, 200 vs 200:
  $.LastUpdateStatus expected {'Status': 'Successful'}, got None; poll for LastUpdateStatus.Status in ['Successful'] capped at 180s. The rest of the body (FeatureDefinitions, Description, OnlineStoreConfig, ThroughputConfig, FeatureGroupStatus=Created) matched.

Cause 2 — sagemaker-feature-group-update-additions-and-online-ttl#task#9, DescribeFeatureGroup, 200 vs 200:
  $.LastUpdateStatus expected {'Status': 'Successful'}, got None.

Cause 3 — sagemaker-pipeline-update-records-a-new-version#task#5, DescribePipeline, 200 vs 200:
  $.PipelineVersionDisplayName expected 'V1', got None.

Cause 4 — sagemaker-model-card-export-job-listing#task#5 (and #task#6), ListModelCardExportJobs, 200 vs 200:
  $.ModelCardExportJobSummaries[0].ModelCardVersion expected 0, got 1.

Cause 5 — sagemaker-pipeline-callback-failure-retry-relabel-and-success#task#12 (and #task#18), ListPipelineExecutionSteps, 200 vs 200:
  $.PipelineExecutionSteps[0].AttemptCount expected 1, got 2.

Cause 6 — experiment-trial-component-epoch-millisecond-timestamps#task#6, DescribeTrial, 200 vs 200:
  $.DisplayName expected the trial's name, got None (the trial name itself is a per-run value; the requirement is that DisplayName is present and defaults to TrialName).

## Steps to Reproduce
Cause 1/2: CreateFeatureGroup (online store enabled), wait Created, UpdateFeatureGroup(FeatureAdditions=[...]), then poll DescribeFeatureGroup — LastUpdateStatus.Status must reach 'Successful'; a later describe must still report it.
Cause 3: CreatePipeline, UpdatePipeline with a new definition, DescribePipeline — PipelineVersionDisplayName must be present ('V1' for the first version).
Cause 4: CreateModelCard, CreateModelCardExportJob without ModelCardVersion, ListModelCardExportJobs — the summary's ModelCardVersion must be 0.
Cause 5: run a pipeline with a callback step, fail the callback once, re-send it to success, then ListPipelineExecutionSteps — AttemptCount must be 1.
Cause 6: CreateExperiment, CreateTrial(TrialName=T) with no DisplayName, DescribeTrial — DisplayName must be present and equal to T.
