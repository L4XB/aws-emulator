Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-batch-delete-builds-empty-id-element
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-batch-delete-builds-empty-id-element codebuild-batch-get-report-groups-arn-count-bounds codebuild-batch-get-report-groups-arn-member-min-length codebuild-batch-get-reports-list-size-bounds codebuild-report-arn-bounds codebuild-delete-build-batch-id-min-length codebuild-delete-resource-policy-invalid-arn-and-removal codebuild-list-projects-empty-next-token-refused codebuild-project-name-members-length-floor codebuild-report-group-trend-arn-length codebuild-shared-report-groups-list-invalid-input
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|BatchDeleteBuilds|4xx->4xx|$.message
Issue-Key: codebuild|BatchGetReportGroups|4xx->4xx|$.message
Issue-Key: codebuild|BatchGetReports|4xx->4xx|$.message
Issue-Key: codebuild|DeleteBuildBatch|4xx->4xx|$.message
Issue-Key: codebuild|DeleteResourcePolicy|4xx->4xx|$.message
Issue-Key: codebuild|ListProjects|4xx->4xx|$.message
Issue-Key: codebuild|DeleteProject|4xx->4xx|$.message
Issue-Key: codebuild|DeleteReport|4xx->4xx|$.message
Issue-Key: codebuild|GetReportGroupTrend|4xx->4xx|$.message
Issue-Key: codebuild|ListSharedReportGroups|4xx->4xx|$.message
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild serves the generic Smithy constraint message instead of AWS's service-specific InvalidInputException text

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteBuilds

## Description
Ten CodeBuild operations reject an out-of-bound input with the generic Smithy-constraint rendering ("1 validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: ...") where AWS answers the same request with its own short, service-authored InvalidInputException message. In every case the HTTP status (400) and the error code (InvalidInputException) are correct — only the message text diverges, and in each of these the message is AWS's own fixed sentence, not a generated constraint report. The fixed text of each AWS message is given below; the only variable parts are those explicitly noted.

Cause 1 of 10 — BatchDeleteBuilds, empty element in `ids`.
AWS: Smithy: BatchDeleteBuilds.ids targets BuildIds (@length min 1, max 100; member NonEmptyString @length min 1); modeled error InvalidInputException (httpError 400). Recorded behavior: 400 InvalidInputException with the entirely fixed message "Build ID cannot be empty" — no value, member path or constraint phrase is interpolated.
Emulator: 400 InvalidInputException with "1 validation error detected: Value '' at 'ids.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: a client that matches on the service's documented message (log scraping, retry classification, user-facing surfacing of the reason) does not recognise the refusal, and a test asserting AWS's text fails against the emulator even though the request was correctly rejected.
Fix: BatchDeleteBuilds' input validation — the empty-id check must raise the service's own message rather than falling through to the shared Smithy constraint reporter.
Traces: codebuild-batch-delete-builds-empty-id-element#task#2 (cluster also covers #task#3).

Cause 2 of 10 — BatchGetReportGroups, empty `reportGroupArns` list.
AWS: Smithy: BatchGetReportGroups.reportGroupArns targets ReportGroupArns (@length min 1, max 100). Recorded behavior: 400 InvalidInputException, fixed message "The input report group arn list cannot be empty."
Emulator: 400 with "1 validation error detected: Value '[]' at 'reportGroupArns' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: same as cause 1 — the list-empty refusal is not identifiable by its documented text.
Fix: BatchGetReportGroups' input validation.
Traces: codebuild-batch-get-report-groups-arn-count-bounds#task#4 (cluster also covers codebuild-batch-get-report-groups-arn-member-min-length#task#5).

Cause 3 of 10 — BatchGetReports, empty `reportArns` list.
AWS: Smithy: BatchGetReports.reportArns targets ReportArns (@length min 1, max 100). Recorded behavior: 400 InvalidInputException, fixed message "The input report arn list cannot be empty."
Emulator: 400 with "1 validation error detected: Value '[]' at 'reportArns' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as above.
Fix: BatchGetReports' input validation.
Traces: codebuild-batch-get-reports-list-size-bounds#task#1 (cluster also covers codebuild-report-arn-bounds#task#2).

Cause 4 of 10 — DeleteBuildBatch, empty `id`.
AWS: Smithy: DeleteBuildBatch.id is required, targets NonEmptyString (@length min 1); modeled error InvalidInputException. Recorded behavior: 400 InvalidInputException, fixed message "BuildBatch ID cannot be empty".
Emulator: 400 with "1 validation error detected: Value '' at 'id' failed to satisfy constraint: Member must have length greater than or equal to 1".
Fix: DeleteBuildBatch's input validation.
Why: as above.
Traces: codebuild-delete-build-batch-id-min-length#task#5.

Cause 5 of 10 — DeleteResourcePolicy, empty `resourceArn`.
AWS: Smithy: DeleteResourcePolicy.resourceArn is required, targets NonEmptyString (@length min 1). Recorded behavior: 400 InvalidInputException, fixed message "Resource ARN is invalid" — note AWS classifies an empty ARN as an invalid ARN, not as a length violation.
Emulator: 400 with "1 validation error detected: Value '' at 'resourceArn' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: a client distinguishing "malformed ARN" from "missing field" by message is misled.
Fix: DeleteResourcePolicy's input validation — validate the ARN shape (of which emptiness is one failure) and emit the ARN message.
Traces: codebuild-delete-resource-policy-invalid-arn-and-removal#task#3.

Cause 6 of 10 — ListProjects, empty `nextToken`.
AWS: Smithy: ListProjects.nextToken is a String with no length constraint, so the model says nothing here — recorded behavior only: 400 InvalidInputException with the fixed message "Invalid continuation token specified." (trailing period included). AWS treats an empty pagination token as a bad token, not as a short string.
Emulator: 400 with "1 validation error detected: Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1" — it also applies a min-length constraint the model does not carry.
Why: a paginating client that retries or resets on the documented continuation-token message cannot classify the failure, and the emulator asserts a constraint on nextToken that AWS does not model.
Fix: ListProjects' pagination-token validation.
Traces: codebuild-list-projects-empty-next-token-refused#task#1.

Cause 7 of 10 — DeleteProject, empty `name`.
AWS: Smithy: DeleteProject.name is required and targets NonEmptyString (@length min 1). Recorded behavior: 400 InvalidInputException, fixed message "Project name cannot be empty".
Emulator: 400 with "1 validation error detected: Value '' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as above.
Fix: DeleteProject's input validation.
Traces: codebuild-project-name-members-length-floor#task#1.

Cause 8 of 10 — DeleteReport, empty `arn`.
AWS: Smithy: DeleteReport.arn is required and targets NonEmptyString (@length min 1). Recorded behavior: 400 InvalidInputException, fixed message "Invalid report ARN".
Emulator: 400 with "1 validation error detected: Value '' at 'arn' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as above; AWS reports this as an ARN-validity failure.
Fix: DeleteReport's input validation.
Traces: codebuild-report-arn-bounds#task#8.

Cause 9 of 10 — GetReportGroupTrend, empty `reportGroupArn`.
AWS: Smithy: GetReportGroupTrend.reportGroupArn is required and targets NonEmptyString (@length min 1). Recorded behavior: 400 InvalidInputException, fixed message "Invalid report group ARN".
Emulator: 400 with "1 validation error detected: Value '' at 'reportGroupArn' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as above.
Fix: GetReportGroupTrend's input validation.
Traces: codebuild-report-group-trend-arn-length#task#2.

Cause 10 of 10 — ListSharedReportGroups, `maxResults` above the page-size ceiling.
AWS: Smithy: ListSharedReportGroups.maxResults targets PageSize (@range min 1, max 100). Recorded behavior: 400 InvalidInputException whose message is "Invalid maxResults specified: " followed by the rejected value taken from the request — the fixed text is "Invalid maxResults specified: " and the trailing number is the request's maxResults, not a literal.
Emulator: 400 with "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Why: as above — a client reading the documented page-size message does not see it.
Fix: ListSharedReportGroups' input validation / page-size check.
Traces: codebuild-shared-report-groups-list-invalid-input#task#1 (cluster also covers #task#2).

## Evidence
All ten clusters report expected_status 400 / actual_status 400 with the sole diverging key $.message. Representative (cause 1): expected "Build ID cannot be empty", got "1 validation error detected: Value '' at 'ids.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1". The remaining nine expected/actual pairs are quoted per cause in the description. The error code is InvalidInputException in both the recording and the emulator for every cause; only the message body differs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture codebuild-batch-delete-builds-empty-id-element step task#2: BatchDeleteBuilds with ids=["<valid-id>", ""]. Compare $.message to "Build ID cannot be empty".
3. Repeat for each cause's fixture#step listed in trace_ids: BatchGetReportGroups with reportGroupArns=[], BatchGetReports with reportArns=[], DeleteBuildBatch with id="", DeleteResourcePolicy with resourceArn="", ListProjects with nextToken="", DeleteProject with name="", DeleteReport with arn="", GetReportGroupTrend with reportGroupArn="", ListSharedReportGroups with maxResults=101.
4. Each returns 400 InvalidInputException with the generic constraint sentence instead of the service's own message.
