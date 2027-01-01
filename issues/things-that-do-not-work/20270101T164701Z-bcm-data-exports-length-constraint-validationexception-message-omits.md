Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-data-exports-export-and-execution-reads-reject-malformed-input
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-data-exports-export-and-execution-reads-reject-malformed-input
Issue-Shape-Id: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Key: bcm-data-exports|GetExecution|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Trace-Services: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Commit: f2430e00e219f93afb1916d3b7f5348da0aa01b6

# bcm-data-exports length-constraint ValidationException message omits the offending value

> _Note: this issue was identified against the code base at commit `f2430e00e219f93afb1916d3b7f5348da0aa01b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExecution

## Description
Cause 1 of 1: GetExecution rejects an over-long ExecutionId with the right status and exception type but with a truncated validation message that drops the rejected value.

AWS: GetExecution's input member ExecutionId targets GenericString with @length min 0 / max 1024 and pattern ^[\S\s]*$ (Smithy: GetExecutionRequest.ExecutionId -> GenericString, @length max 1024); violating it yields ValidationException, httpError 400 (Smithy: GetExecution errors = InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). AWS's framework constraint message for a length violation on a non-sensitive string member has the fixed form "<N> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". Its FIXED text is "validation error detected: Value", "at", "failed to satisfy constraint: Member must have length less than or equal to"; its VARIABLE parts are the error count N, the rejected value as supplied in the request (<value>), the lowerCamel wire name of the member (executionId, from the request), and the modeled maximum (1024, from the model). The recorded response confirms this shape: status 400 with message "1 validation error detected: Value '<the over-long executionId>' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 1024".

Emulator: the emulator returns status 400 with the value segment missing entirely: "1 validation error detected: Value at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 1024". The count, the member name, the constraint clause and the limit are all correct; only the quoted rejected value (the "'<value>' " token after "Value") is dropped, which also leaves the sentence ungrammatical ("Value at 'executionId'").

Why: clients and SDK error-handling code parse or surface this message to identify WHICH value was rejected — AWS CLI/SDK users, retry wrappers and test assertions match on the quoted value. A message lacking it cannot be matched by any consumer that asserts on AWS's wording, and callers validating several members cannot tell which submitted value was at fault, so an emulator-passing client breaks against real AWS.

Fix: the shared constraint-validation message formatter used by bcm-data-exports input validation (the GetExecution handler's input-validation path) must interpolate the rejected value, single-quoted, between "Value" and "at '<member>'", taking the value verbatim from the request and the limit from the model. The same formatter is used for every length-constrained member of this service, so the fix applies service-wide, not just to executionId.

Traces: bcm-data-exports-export-and-execution-reads-reject-malformed-input#task#5 (GetExecution, expected 400 / actual 400, $.message value_mismatch).

Note: the other divergence in this corpus (GetTable column descriptions, bcm-data-exports-catalog-get-table#task#3) is already owned by open issue 20261124T090000Z-bcm-data-exports-gettable-forty-cost-and-usage-column-descriptions-still-the-emulators-own-text.md and is not re-filed here.

## Evidence
Replay step bcm-data-exports-export-and-execution-reads-reject-malformed-input#task#5, operation GetExecution, verdict mismatch, expected_status 400, actual_status 400.

$.message expected (AWS/recorded): "1 validation error detected: Value 'eeee...e' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 1024" (the 'eeee...e' run is the over-long ExecutionId the request supplied — a variable part, not fixed text).

$.message actual (emulator): "1 validation error detected: Value at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 1024".

Delta: the "'<rejected value>' " token immediately after "Value" is absent. Status (400), exception type (ValidationException), member name (executionId) and limit (1024) all match.

Model support: Smithy GetExecutionRequest.ExecutionId -> GenericString with @length {min: 0, max: 1024}, required; GetExecution declares ValidationException with httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture bcm-data-exports-export-and-execution-reads-reject-malformed-input.
2. At step task#5, call bcm-data-exports GetExecution with a valid ExportArn and an ExecutionId longer than 1024 characters.
3. Observe HTTP 400 ValidationException (correct) and compare the JSON body's $.message against the recorded response: the emulator emits "1 validation error detected: Value at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 1024", with the single-quoted rejected value missing after "Value".
