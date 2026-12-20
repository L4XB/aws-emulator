Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-build-batch-listing-page-size-ceiling
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-build-batch-listing-page-size-ceiling codebuild-list-build-batches-max-results-ceiling codebuild-report-listing-page-size-ceiling codebuild-test-case-page-size-ceiling list-report-groups-page-size-ceiling list-reports-for-report-group-page-size-ceiling codebuild-build-deletion-batch-size-ceiling
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|ListBuildBatchesForProject|4xx->4xx|$.message
Issue-Key: codebuild|ListBuildBatches|4xx->4xx|$.message
Issue-Key: codebuild|ListReports|4xx->4xx|$.message
Issue-Key: codebuild|DescribeTestCases|4xx->4xx|$.message
Issue-Key: codebuild|ListReportGroups|4xx->4xx|$.message
Issue-Key: codebuild|ListReportsForReportGroup|4xx->4xx|$.message
Issue-Key: codebuild|BatchDeleteBuilds|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da

# CodeBuild list-size and page-size ceiling refusals carry the wrong InvalidInputException message text

> _Note: this issue was identified against the code base at commit `3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBuildBatchesForProject

## Description
When a CodeBuild request exceeds a modeled size ceiling - a `maxResults` page size above the modeled maximum on a paginated read, or an `ids` list longer than the modeled maximum on BatchDeleteBuilds - the emulator refuses it with the right HTTP status (400) and the right error code (InvalidInputException) but with emulator-authored message text instead of the text AWS words for that check. The message is a requirement, so every one of these is a wire divergence even though status and __type already match.

Two spellings of the same defect appear. On the six paginated reads AWS reports the ceiling with the Java-rendered constraint sentence whose fixed text is "1 validation error detected: Value '<v>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to <max>" - the variable parts are <v>, the value taken verbatim from the request, and <max>, the member's modeled maximum (100 for PageSize); the emulator substitutes its own sentence "Invalid maxResults specified: <v>". On BatchDeleteBuilds the direction is inverted: AWS words a build-ID-specific sentence and the emulator answers with a generic resource-shaped one. Both come from the same place - the emulator does not use CodeBuild's message vocabulary for ceiling refusals.

An open issue, 20261216T233226Z-codebuild-validation-errors-carry-the-wrong-invalidinputexception-message.md, owns this family for BatchGetBuilds, DescribeCodeCoverages, ListSharedProjects, UpdateProjectVisibility, PutResourcePolicy, CreateReportGroup, RetryBuild, StartBuild and StartBuildBatch, and a second one is cited there for BatchDeleteBuilds/BatchGetReportGroups/BatchGetReports/DeleteResourcePolicy/ListProjects/ListSharedReportGroups; NEITHER carries the replay keys of the seven causes below, so they are filed as net-new and each must be closed and re-replayed on its own fixture step.

7 causes.

Cause 1 of 7: ListBuildBatchesForProject with maxResults above the ceiling.
AWS: Smithy (com-amazonaws-codebuild-codebuild-20161006): ListBuildBatchesForProject.maxResults -> PageSize with @range min 1 max 100; modeled error InvalidInputException (httpError 400). Recorded behavior: 400 / InvalidInputException with the message "1 validation error detected: Value '<v>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" - fixed text apart from <v> (the submitted value, 101 in the recording) and the limit 100 (the modeled maximum).
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Why: a client or test pinned to AWS's constraint sentence (which names the member path and the limit, and is what every AWS SDK surfaces for this rejection) cannot match or parse the emulator's text, and tooling that extracts the offending member from the message gets nothing.
Fix: ListBuildBatchesForProject input validation / the shared CodeBuild page-size validator - emit the modeled constraint rendering rather than a hand-written sentence.
Traces: codebuild-build-batch-listing-page-size-ceiling#task#1 (cluster also covers #task#3).

Cause 2 of 7: ListBuildBatches with maxResults above the ceiling.
AWS: Smithy: ListBuildBatches.maxResults -> PageSize @range 1..100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / the same constraint sentence naming 'maxResults' and the limit 100.
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Why: same as cause 1 - the refusal is correct but unrecognizable.
Fix: ListBuildBatches input validation.
Traces: codebuild-list-build-batches-max-results-ceiling#task#2.

Cause 3 of 7: ListReports with maxResults above the ceiling.
AWS: Smithy: ListReports.maxResults -> PageSize @range 1..100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / the constraint sentence naming 'maxResults' and the limit 100.
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Fix: ListReports input validation.
Traces: codebuild-report-listing-page-size-ceiling#task#1.

Cause 4 of 7: DescribeTestCases with maxResults above the ceiling.
AWS: Smithy: DescribeTestCases.maxResults -> PageSize @range 1..100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / the constraint sentence naming 'maxResults' and the limit 100.
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Fix: DescribeTestCases input validation.
Traces: codebuild-test-case-page-size-ceiling#task#9 (cluster also covers #task#10).

Cause 5 of 7: ListReportGroups with maxResults above the ceiling.
AWS: Smithy: ListReportGroups.maxResults -> PageSize @range 1..100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / the constraint sentence naming 'maxResults' and the limit 100.
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Fix: ListReportGroups input validation.
Traces: list-report-groups-page-size-ceiling#task#3.

Cause 6 of 7: ListReportsForReportGroup with maxResults above the ceiling.
AWS: Smithy: ListReportsForReportGroup.maxResults -> PageSize @range 1..100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / the constraint sentence naming 'maxResults' and the limit 100.
Emulator: 400 / InvalidInputException with "Invalid maxResults specified: 101".
Fix: ListReportsForReportGroup input validation.
Traces: list-reports-for-report-group-page-size-ceiling#task#3.

Cause 7 of 7: BatchDeleteBuilds with an ids list longer than the ceiling - the inverse spelling.
AWS: Smithy: BatchDeleteBuilds.ids -> BuildIds, @required, @length min 1 max 100; error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException with the build-ID-specific sentence "The maximum length of input build ID list is <max> but input build ID list with size <n> is found." - the fixed text includes the words "build ID list" twice and the trailing period; <max> is the modeled maximum (100) and <n> is the number of ids actually submitted.
Emulator: 400 / InvalidInputException with the resource-generic "The maximum length of input resource list is 100 but input list with size 101 is found." - it has the right shape but drops the "build ID" wording AWS uses for this operation.
Why: a caller that matches CodeBuild's documented wording, or that distinguishes which input list was over the limit from the message, is told only that "a resource list" was too long; taken with causes 1-6 this shows the emulator's ceiling messages are authored independently of CodeBuild's vocabulary in both directions.
Fix: BatchDeleteBuilds input validation - use the operation's own list-size message instead of the shared generic one.
Traces: codebuild-build-deletion-batch-size-ceiling#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 93 fixtures replayed, 674 steps, 587 passed, 87 mismatched, score 87.1%). All seven causes are mismatch clusters whose expected_status and actual_status are both 400 and whose only diverging key is $.message; no cluster carries a stub_path or an owned_by.

Expected -> actual, per cause:
- ListBuildBatchesForProject (codebuild-build-batch-listing-page-size-ceiling#task#1, cluster size 2): "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" -> 'Invalid maxResults specified: 101'
- ListBuildBatches (codebuild-list-build-batches-max-results-ceiling#task#2): same expected sentence -> 'Invalid maxResults specified: 101'
- ListReports (codebuild-report-listing-page-size-ceiling#task#1): same expected sentence -> 'Invalid maxResults specified: 101'
- DescribeTestCases (codebuild-test-case-page-size-ceiling#task#9, cluster size 2): same expected sentence -> 'Invalid maxResults specified: 101'
- ListReportGroups (list-report-groups-page-size-ceiling#task#3): same expected sentence -> 'Invalid maxResults specified: 101'
- ListReportsForReportGroup (list-reports-for-report-group-page-size-ceiling#task#3): same expected sentence -> 'Invalid maxResults specified: 101'
- BatchDeleteBuilds (codebuild-build-deletion-batch-size-ceiling#task#1): 'The maximum length of input build ID list is 100 but input build ID list with size 101 is found.' -> 'The maximum length of input resource list is 100 but input list with size 101 is found.'

Model evidence: smithy_query query=operation on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json confirms maxResults targets PageSize with range {min:1,max:100} on ListBuildBatches, ListBuildBatchesForProject, ListReports, ListReportGroups, ListReportsForReportGroup and DescribeTestCases, that BatchDeleteBuilds.ids targets BuildIds with length {min:1,max:100}, and that every one of these operations models InvalidInputException with httpError 400. The 100/101 figures above are the modeled limit and the recording's submitted size; the requirement is the message template, not those literals.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay fixture codebuild-build-batch-listing-page-size-ceiling, step task#1: call ListBuildBatchesForProject with maxResults one above the modeled maximum (101). Observe HTTP 400 and __type InvalidInputException (both correct) but $.message = 'Invalid maxResults specified: 101' instead of "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
3. Repeat for the other page-size causes: codebuild-list-build-batches-max-results-ceiling#task#2 (ListBuildBatches), codebuild-report-listing-page-size-ceiling#task#1 (ListReports), codebuild-test-case-page-size-ceiling#task#9 (DescribeTestCases), list-report-groups-page-size-ceiling#task#3 (ListReportGroups), list-reports-for-report-group-page-size-ceiling#task#3 (ListReportsForReportGroup) - each answers the same emulator-authored sentence.
4. Replay codebuild-build-deletion-batch-size-ceiling, step task#1: call BatchDeleteBuilds with 101 build ids and compare $.message against 'The maximum length of input build ID list is 100 but input build ID list with size 101 is found.'
5. In every case compare only $.message - the status and $.__type already match.
