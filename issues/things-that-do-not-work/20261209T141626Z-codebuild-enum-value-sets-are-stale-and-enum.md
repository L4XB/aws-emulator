Issue-Source: trace-sweep-divergence
Issue-Trace: build-batch-listing-status-filter-values
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: build-batch-listing-status-filter-values codebuild-report-group-enum-refusals codebuild-start-build-artifacts-namespace-type-enum report-listing-status-filter-values
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|ListBuildBatches|4xx->4xx|$.message
Issue-Key: codebuild|ListBuildBatchesForProject|4xx->4xx|$.message
Issue-Key: codebuild|CreateReportGroup|4xx->4xx|$.message
Issue-Key: codebuild|ListReportGroups|4xx->4xx|$.message
Issue-Key: codebuild|StartBuild|4xx->4xx|$.message
Issue-Key: codebuild|ListReports|4xx->4xx|$.message
Issue-Key: codebuild|ListReportsForReportGroup|4xx->4xx|$.message
Issue-Key: codebuild|ListReportsForReportGroup|2xx->4xx|$.reports
Issue-Key: codebuild|ListReportsForReportGroup|2xx->4xx|status
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild enum value sets are stale and enum refusals use the wrong message style

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBuildBatches

## Description
Two related faults in CodeBuild's enum handling. (a) The emulator's enum value sets are narrower than AWS's current sets — the checked-in Smithy model is behind the service — so it both enumerates the wrong valid values in its refusal message and rejects values AWS accepts. (b) For several enum members the emulator and AWS swap message styles: where AWS emits its own short sentence the emulator emits the generic Smithy constraint report, and where AWS emits the generic constraint report the emulator emits a short sentence. Status (400) and error code (InvalidInputException) are correct throughout except in cause 8, where a valid request is refused outright.

Cause 1 of 8 — ListBuildBatches rejects an invalid filter.status with the generic constraint message.
AWS: Smithy: ListBuildBatches.filter -> BuildBatchFilter.status targets StatusType, values [SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED]; modeled error InvalidInputException. Recorded behavior: 400 InvalidInputException whose message is "Invalid build batch filter status type: " followed by the rejected value from the request — that prefix is the fixed text, the trailing token is the request's filter.status.
Emulator: 400 with "1 validation error detected: Value '<v>' at 'filter.status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED, FAILED]".
Why: a client keying on the documented filter message cannot classify the refusal.
Fix: ListBuildBatches' validation — emit the service's build-batch filter message for an unknown status.
Traces: build-batch-listing-status-filter-values#task#3 (cluster also covers #task#4).

Cause 2 of 8 — ListBuildBatchesForProject, same divergence.
AWS: same model member and the same recorded 400 InvalidInputException "Invalid build batch filter status type: <value>".
Emulator: the same generic constraint sentence as cause 1.
Why: as cause 1.
Fix: ListBuildBatchesForProject's validation.
Traces: build-batch-listing-status-filter-values#task#5 (cluster also covers #task#8).

Cause 3 of 8 — CreateReportGroup's report-type enum set omits SBOM.
AWS: Smithy: CreateReportGroup.type targets ReportType; the checked-in model lists only [TEST, CODE_COVERAGE], while the recording shows AWS enumerating [SBOM, TEST, CODE_COVERAGE] in its refusal — so SBOM is a live value the model lags. Recorded behavior: 400 InvalidInputException "1 validation error detected: Value '<v>' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [SBOM, TEST, CODE_COVERAGE]" (fixed frame, with the rejected value from the request and the full current value set).
Emulator: the same frame but with the set "[TEST, CODE_COVERAGE]".
Why: the message tells a client SBOM is invalid, and by implication a CreateReportGroup with type=SBOM — valid on AWS — would be refused.
Fix: CodeBuild's ReportType enum (the shared enum used by the report-group validation) must carry SBOM.
Traces: codebuild-report-group-enum-refusals#task#2.

Cause 4 of 8 — ListReportGroups rejects an invalid sortBy with a service sentence where AWS uses the generic constraint report.
AWS: Smithy: ListReportGroups.sortBy targets ReportGroupSortByType, values [NAME, CREATED_TIME, LAST_MODIFIED_TIME]. Recorded behavior: 400 InvalidInputException "1 validation error detected: Value '<v>' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_TIME, NAME, LAST_MODIFIED_TIME]" — the rejected value comes from the request, the value set is fixed.
Emulator: 400 with "Invalid sortBy type specified: " followed by the value.
Why: the inverse of causes 1-2: a client parsing the constraint report (member path, value set) gets a sentence with neither.
Fix: ListReportGroups' validation — route the sortBy enum refusal through the constraint reporter.
Traces: codebuild-report-group-enum-refusals#task#6.

Cause 5 of 8 — StartBuild rejects an invalid artifactsOverride.namespaceType with the generic constraint message.
AWS: Smithy: StartBuild.artifactsOverride -> ProjectArtifacts.namespaceType targets ArtifactNamespace, values [NONE, BUILD_ID]. Recorded behavior: 400 InvalidInputException with the entirely fixed message "Invalid type provided: Artifact namespace type" — no value or member path is interpolated.
Emulator: 400 with "1 validation error detected: Value '<v>' at 'artifactsOverride.namespaceType' failed to satisfy constraint: Member must satisfy enum value set: [BUILD_ID, NONE]".
Why: as causes 1-2.
Fix: StartBuild's validation of artifactsOverride.
Traces: codebuild-start-build-artifacts-namespace-type-enum#task#5 (cluster also covers #task#6).

Cause 6 of 8 — ListReports' report-status enum set omits COMPLETE.
AWS: Smithy: ListReports.filter -> ReportFilter.status targets ReportStatusType; the checked-in model lists [GENERATING, SUCCEEDED, FAILED, INCOMPLETE, DELETING], while the recording shows AWS enumerating [SUCCEEDED, DELETING, GENERATING, COMPLETE, FAILED, INCOMPLETE] — COMPLETE is a live value the model lags. Recorded behavior: 400 InvalidInputException "1 validation error detected: Value '<v>' at 'filter.status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, DELETING, GENERATING, COMPLETE, FAILED, INCOMPLETE]".
Emulator: the same frame with the set "[SUCCEEDED, DELETING, GENERATING, FAILED, INCOMPLETE]".
Why: the advertised value set is wrong, so a client cannot discover COMPLETE from the error.
Fix: CodeBuild's ReportStatusType enum used by the report-filter validation.
Traces: report-listing-status-filter-values#task#2 (cluster also covers #task#3).

Cause 7 of 8 — ListReportsForReportGroup, same stale set.
AWS: as cause 6, same member and same recorded message.
Emulator: the same truncated value set.
Fix: ListReportsForReportGroup's filter validation (same enum).
Why: as cause 6.
Traces: report-listing-status-filter-values#task#4 (cluster also covers #task#8).

Cause 8 of 8 — ListReportsForReportGroup refuses a filter status AWS accepts.
AWS: Smithy: ReportFilter.status targets ReportStatusType; with the live value set (cause 6) the status is valid, and the recording shows 200 with an empty `reports` list.
Emulator: 400 — the request is rejected because the emulator's enum set lacks the value, and $.reports is absent.
Why: this is the functional consequence of the stale enum: a legitimate filtered listing fails outright, so a client that filters reports by that status gets an error where AWS returns a (possibly empty) page. Severity of the bundle is set by this cause.
Fix: the same ReportStatusType enum plus ListReportsForReportGroup's filter handling, which must accept every live value and return an empty list when nothing matches.
Traces: report-listing-status-filter-values#task#6.

## Evidence
Cluster 4/5: expected $.message 'Invalid build batch filter status type: COMPLETED', got "1 validation error detected: Value 'COMPLETED' at 'filter.status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED, FAILED]". Cluster 27: expected value set [SBOM, TEST, CODE_COVERAGE], got [TEST, CODE_COVERAGE]. Cluster 28: expected the generic constraint report with set [CREATED_TIME, NAME, LAST_MODIFIED_TIME], got 'Invalid sortBy type specified: MODIFIED_TIME'. Cluster 35: expected 'Invalid type provided: Artifact namespace type', got the generic enum report for 'artifactsOverride.namespaceType'. Clusters 38/39: expected set [SUCCEEDED, DELETING, GENERATING, COMPLETE, FAILED, INCOMPLETE], got the same set without COMPLETE. Cluster 40: expected_status 200 with $.reports [], actual_status 400 with $.reports missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. ListBuildBatches / ListBuildBatchesForProject with filter.status set to a value outside StatusType (build-batch-listing-status-filter-values#task#3, #task#5) and compare $.message to 'Invalid build batch filter status type: <value>'.
3. CreateReportGroup with an invalid type (codebuild-report-group-enum-refusals#task#2) and check the enumerated value set contains SBOM.
4. ListReportGroups with an invalid sortBy (codebuild-report-group-enum-refusals#task#6) and check the message is the generic constraint report.
5. StartBuild with artifactsOverride.namespaceType outside ArtifactNamespace (codebuild-start-build-artifacts-namespace-type-enum#task#5).
6. ListReports / ListReportsForReportGroup with an invalid filter.status (report-listing-status-filter-values#task#2, #task#4) and check COMPLETE appears in the value set; then ListReportsForReportGroup with filter.status=COMPLETE (report-listing-status-filter-values#task#6), which must answer 200 with reports: [].
