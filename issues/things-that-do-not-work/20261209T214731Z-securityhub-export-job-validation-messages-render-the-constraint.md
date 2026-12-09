Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-cancel-export-job-v2-malformed-id
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-cancel-export-job-v2-malformed-id securityhub-get-export-job-v2-malformed-id securityhub-list-export-jobs-v2-invalid-query
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|CancelExportJobV2|4xx->4xx|$.message
Issue-Key: securityhub|GetExportJobV2|4xx->4xx|$.message
Issue-Key: securityhub|ListExportJobsV2|4xx->4xx|$.message
Issue-Commit: 10a0108f33a542c71a7b8058b06b381a8c3e956a

# securityhub export-job validation messages render the constraint wrongly: anchored pattern and reordered enum set

> _Note: this issue was identified against the code base at commit `10a0108f33a542c71a7b8058b06b381a8c3e956a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelExportJobV2

## Description
This issue bundles 3 causes that share one root fault: the emulator's framework-style validation message prints the constraint from the Smithy model verbatim rather than as AWS renders it. The status (400) and the error class are right; the 'failed to satisfy constraint:' clause is wrong, so the message a client shows its user does not match AWS.

Cause 1 of 3: CancelExportJobV2 with a malformed ExportJobId - AWS strips the regex anchors.
AWS: Smithy (com-amazonaws-securityhub-securityhubapiservice) CancelExportJobV2, POST /exportjobsv2/{ExportJobId}/cancel, input member ExportJobId @httpLabel @required targeting ExportJobId (string, @length min 1 max 64, @pattern "^[a-z0-9]+$"); modeled error ValidationException (400). The recorded refusal is status 400 with message "1 validation error detected: Value 'export-job-1' at 'exportJobId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+" - AWS renders the pattern WITHOUT the leading ^ and trailing $ anchors. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value and the member name, both from the request, and the pattern, from the member's @pattern with the anchors removed. ('export-job-1' is this recording's input filling the template, not part of it.)
Emulator: status 400 with the same template but the constraint rendered as "^[a-z0-9]+$" - the model's anchored pattern copied through unchanged.
Why: the message is the only thing a caller can show a user or assert on. Clients and test suites that compare the validation message against the documented AWS text (and users who copy the pattern out of the message to build a valid id) see a pattern that is not the one AWS reports; an emulator-targeted test that pins AWS's message fails against AWS and vice versa.
Fix: the securityhub (shared) constraint-violation message renderer for @pattern - it must emit the pattern with the ^/$ anchors stripped when building the 'Member must satisfy regular expression pattern:' clause, for every member that carries an anchored @pattern, not just these ids.
Traces: fixture securityhub-cancel-export-job-v2-malformed-id, step task#1.

Cause 2 of 3: GetExportJobV2 with an uppercase ExportJobId - same anchored-pattern rendering.
AWS: Smithy GetExportJobV2, GET /exportjobsv2/{ExportJobId}, ExportJobId @httpLabel @required, @length 1..64, @pattern "^[a-z0-9]+$"; modeled error ValidationException (400). Recorded: 400, message "1 validation error detected: Value 'EXPORTJOBUPPER' at 'exportJobId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+". Same fixed/variable split as cause 1.
Emulator: same message but with "^[a-z0-9]+$".
Why: as cause 1.
Fix: same renderer.
Traces: fixture securityhub-get-export-job-v2-malformed-id, step task#1.

Cause 3 of 3: ListExportJobsV2 with an off-enum Status - the enum value set is rendered in the wrong order.
AWS: Smithy ListExportJobsV2, GET /exportjobsv2, input member Status @httpQuery targeting ExportStatus (enum; the model declares the values in the order RUNNING, SUCCEEDED, FAILED, CANCELLED); modeled error ValidationException (400). Recorded: 400, message "1 validation error detected: Value 'PENDING' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, CANCELLED, FAILED, RUNNING]" - AWS lists the set in that order, which is NOT the model's declaration order. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]" plus the value list as AWS orders it. Variable: the rejected value and the member name from the request.
Emulator: 400 with the same template but the set rendered in model-declaration order, "[RUNNING, SUCCEEDED, FAILED, CANCELLED]".
Why: as cause 1 - the enumerated set is the actionable part of the message, and a client or test comparing it against AWS's text sees a different string. The order is stable service-owned text, not a per-run value.
Fix: the same constraint-violation message renderer - the enum value set must be emitted in the order AWS reports for the target enum rather than the model's member order.
Traces: fixture securityhub-list-export-jobs-v2-invalid-query, step task#3.

Not covered by an open issue: the open securityhub issues concern mutation read-back (20261029T180317Z) and the ListSecurityControlDefinitions catalog (20261119T005715Z); neither concerns validation-message rendering.

## Evidence
Cluster service=securityhub|CancelExportJobV2|status=400->400|keys=$.message - fixture securityhub-cancel-export-job-v2-malformed-id, step task#1, verdict mismatch, expected_status 400, actual_status 400. Detail: "$.message: value_mismatch (expected \"1 validation error detected: Value 'export-job-1' at 'exportJobId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+\", got \"1 validation error detected: Value 'export-job-1' at 'exportJobId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]+$\")".

Cluster service=securityhub|GetExportJobV2|status=400->400|keys=$.message - fixture securityhub-get-export-job-v2-malformed-id, step task#1: expected "...Value 'EXPORTJOBUPPER' at 'exportJobId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+", got the same text ending "^[a-z0-9]+$".

Cluster service=securityhub|ListExportJobsV2|status=400->400|keys=$.message - fixture securityhub-list-export-jobs-v2-invalid-query, step task#3: expected "...Value 'PENDING' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, CANCELLED, FAILED, RUNNING]", got "...[RUNNING, SUCCEEDED, FAILED, CANCELLED]".

Smithy: ExportJobId = string @length{min:1,max:64} @pattern "^[a-z0-9]+$"; ExportStatus = enum values [RUNNING, SUCCEEDED, FAILED, CANCELLED] - i.e. the emulator is printing the model's own spelling/order, while the recorded AWS message strips the pattern anchors and orders the enum set differently. Status and the lowercase $.message envelope match in all three clusters; only the constraint clause diverges. No request id, timestamp or generated id is involved.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture securityhub-cancel-export-job-v2-malformed-id.
2. At step task#1 the fixture issues POST /exportjobsv2/export-job-1/cancel (CancelExportJobV2) with an ExportJobId that violates @pattern.
3. Read $.message in the 400 response: the constraint clause ends with '^[a-z0-9]+$' where the recording has '[a-z0-9]+'.
4. Replay securityhub-get-export-job-v2-malformed-id step task#1 (GET /exportjobsv2/EXPORTJOBUPPER): same anchored-pattern divergence.
5. Replay securityhub-list-export-jobs-v2-invalid-query step task#3 (GET /exportjobsv2?Status=PENDING): the message lists the enum set as '[RUNNING, SUCCEEDED, FAILED, CANCELLED]' where the recording has '[SUCCEEDED, CANCELLED, FAILED, RUNNING]'.
