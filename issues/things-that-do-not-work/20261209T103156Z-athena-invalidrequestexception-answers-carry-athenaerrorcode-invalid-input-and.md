Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-notebook-create-export-and-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-notebook-create-export-and-delete athena-spark-notebook-import-payload-round-trip athena-spark-connect-session-endpoint-and-status-lifecycle batch-get-prepared-statement-invalid-request
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|CreateNotebook|4xx->4xx|$.AthenaErrorCode
Issue-Key: athena|CreateNotebook|4xx->4xx|$.ErrorCode
Issue-Key: athena|CreateNotebook|4xx->4xx|$.Message
Issue-Key: athena|ImportNotebook|4xx->4xx|$.AthenaErrorCode
Issue-Key: athena|ImportNotebook|4xx->4xx|$.ErrorCode
Issue-Key: athena|ImportNotebook|4xx->4xx|$.Message
Issue-Key: athena|GetSessionEndpoint|4xx->4xx|$.AthenaErrorCode
Issue-Key: athena|GetSessionEndpoint|4xx->4xx|$.Message
Issue-Key: athena|BatchGetPreparedStatement|4xx->4xx|$.Message
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# athena: InvalidRequestException answers carry AthenaErrorCode INVALID_INPUT and non-AWS message text

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotebook

## Description
FIVE causes sharing one fault: the emulator's Athena client-refusal path builds InvalidRequestException with its own error-code token and its own message wording. The HTTP status (400) and the exception shape are right everywhere; the AthenaErrorCode/ErrorCode value and the Message text are not. An error code and an error message are requirements, so each of these is a divergence a client branching on them sees.

Smithy: InvalidRequestException is a client error, httpError 400, with members AthenaErrorCode (ErrorCode, @length 1..256) and Message (ErrorMessage). The model does not enumerate the AthenaErrorCode token values, so the token for each refusal class is recorded behavior only - and in every recording below it is INVALID_REQUEST, never INVALID_INPUT.

Cause 1 of 5: CreateNotebook of a name that already exists in the workgroup.
AWS: 400 InvalidRequestException with AthenaErrorCode = ErrorCode = 'INVALID_REQUEST' and Message = 'Notebook already exists.' - that message is entirely FIXED text, with no variable parts: AWS does not interpolate the notebook name or the workgroup name into it.
Emulator: 400 InvalidRequestException with AthenaErrorCode = ErrorCode = 'INVALID_INPUT' and Message = 'Notebook <name> already exists in WorkGroup <workgroup>.' - a different code and a different, interpolated sentence.
Why: a client that retries or falls back on AthenaErrorCode 'INVALID_REQUEST' never matches, and a client that matches the documented duplicate-notebook message never matches because the emulator injects request values into a message AWS keeps constant.
Fix: the CreateNotebook handler's duplicate-name refusal in the athena service crate, plus the shared error constructor that chooses the AthenaErrorCode token.
Traces: athena-spark-notebook-create-export-and-delete#task#8.

Cause 2 of 5: ImportNotebook of a name that already exists in the workgroup.
AWS: identical to cause 1 - 400, AthenaErrorCode = ErrorCode = 'INVALID_REQUEST', Message = 'Notebook already exists.' (all fixed text).
Emulator: 400 with AthenaErrorCode = ErrorCode = 'INVALID_INPUT' and Message = 'Notebook <name> already exists in WorkGroup <workgroup>.'.
Why: as cause 1, on the import path.
Fix: the ImportNotebook handler's duplicate-name refusal in the athena service crate - it should raise the same refusal as CreateNotebook.
Traces: athena-spark-notebook-import-payload-round-trip#task#8.

Cause 3 of 5: ImportNotebook called with neither Payload nor NotebookS3LocationUri.
AWS: Smithy: ImportNotebook requires WorkGroup, Name and Type; Payload (@length 1..10485760) and NotebookS3LocationUri (S3Uri) are both optional members, so the service enforces the one-of between them itself. The recorded refusal is 400 InvalidRequestException with Message = 'Either Payload or NotebookS3LocationUri is required' - fixed text naming the two member names, no values from the request.
Emulator: 400 with Message = 'Either Payload or NotebookS3LocationUri must be specified, but not both.' - different wording, and it additionally asserts the mutual-exclusion half of the rule in a message AWS words as a requirement of presence.
Why: a client that surfaces or matches the service's wording for the missing-source case shows text AWS never sends; the emulator's sentence also mis-describes the rule for the case actually being refused.
Fix: the ImportNotebook input validation in the athena service crate - emit the recorded presence message for the neither-supplied case.
Traces: athena-spark-notebook-import-payload-round-trip#task#7.

Cause 4 of 5: GetSessionEndpoint on a session that is no longer running.
AWS: Smithy: GetSessionEndpoint (GET /sessions/{SessionId}/endpoint) refuses with InvalidRequestException (400). Recorded behavior: AthenaErrorCode 'INVALID_REQUEST' and Message 'Can not generate Session endpoint URL for Session in STOPPED state' - the fixed text is 'Can not generate Session endpoint URL for Session in ' + <state> + ' state', and the state word AWS reports for a session that has been terminated is 'STOPPED'.
Emulator: 400 with AthenaErrorCode 'INVALID_INPUT' and Message 'Can not generate Session endpoint URL for Session in TERMINATED state' - wrong code, and it substitutes its internal SessionState enum value into the variable slot where AWS reports the endpoint-service state word.
Why: a client branching on the error code does not match, and a client parsing the state out of the message reads a different vocabulary than the one AWS uses for this refusal.
Fix: the GetSessionEndpoint handler's non-running-session refusal in the athena service crate - use the INVALID_REQUEST token and map the session's terminal state to the state word the message is recorded with.
Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#9.

Cause 5 of 5: BatchGetPreparedStatement validation message for an out-of-range PreparedStatementNames member.
AWS: Smithy: BatchGetPreparedStatement (POST /workgroups/{WorkGroup}/batch-get-prepared-statements) requires PreparedStatementNames (PreparedStatementNameList) and WorkGroup, and refuses with InvalidRequestException (400). AWS reports the constraint violation in its standard validation form: '<n> validation error detected: Value at \'<memberName>\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_][a-zA-Z0-9_@:]{1,256}]'. Fixed text: the '<n> validation error detected: Value at ... failed to satisfy constraint: Member must satisfy constraint: [...]' frame and the full bracketed constraint SET for the list's member shape. Variable parts: the error count and the member path - and for a list-of-constrained-strings AWS reports the path as the plain list member name ('preparedStatementNames'), not an indexed element path, and lists EVERY constraint on the element shape rather than only the one that failed.
Emulator: 400 with Message = '1 validation error detected: Value at \'preparedStatementNames.2.member\' failed to satisfy constraint: Member must have length less than or equal to 256' - an indexed element path and only the single violated constraint.
Why: a client matching or displaying AWS's validation text sees a different member path and a truncated constraint list; tooling that keys off the reported path to highlight a field points at a path AWS never emits.
Fix: the BatchGetPreparedStatement input validation / the shared constraint-violation message builder in the athena service crate - for a constrained list member, report the list member name and the complete constraint set.
Traces: batch-get-prepared-statement-invalid-request#task#7.

## Evidence
Cause 1 - athena-spark-notebook-create-export-and-delete#task#8, CreateNotebook, 400 vs 400: $.AthenaErrorCode expected 'INVALID_REQUEST', got 'INVALID_INPUT'; $.ErrorCode expected 'INVALID_REQUEST', got 'INVALID_INPUT'; $.Message expected 'Notebook already exists.', got 'Notebook <notebook-name> already exists in WorkGroup <workgroup-name>.' (the names in the recording are per-run values).
Cause 2 - athena-spark-notebook-import-payload-round-trip#task#8, ImportNotebook, 400 vs 400: identical three mismatches.
Cause 3 - athena-spark-notebook-import-payload-round-trip#task#7, ImportNotebook, 400 vs 400: $.Message expected 'Either Payload or NotebookS3LocationUri is required', got 'Either Payload or NotebookS3LocationUri must be specified, but not both.'.
Cause 4 - athena-spark-connect-session-endpoint-and-status-lifecycle#task#9, GetSessionEndpoint, 400 vs 400: $.AthenaErrorCode expected 'INVALID_REQUEST', got 'INVALID_INPUT'; $.Message expected 'Can not generate Session endpoint URL for Session in STOPPED state', got '... in TERMINATED state'.
Cause 5 - batch-get-prepared-statement-invalid-request#task#7, BatchGetPreparedStatement, 400 vs 400: $.Message expected "1 validation error detected: Value at 'preparedStatementNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_][a-zA-Z0-9_@:]{1,256}]", got "1 validation error detected: Value at 'preparedStatementNames.2.member' failed to satisfy constraint: Member must have length less than or equal to 256".

## Steps to Reproduce
1. athena:CreateWorkGroup for a Spark-enabled workgroup.
2. athena:CreateNotebook with some Name, then athena:CreateNotebook again with the SAME Name in the same workgroup - observe 400 with AthenaErrorCode/ErrorCode 'INVALID_INPUT' and an interpolated message, where AWS sends 'INVALID_REQUEST' and 'Notebook already exists.' (cause 1).
3. athena:ImportNotebook with that same Name, Type IPYNB and a Payload - observe the same wrong code and interpolated message (cause 2).
4. athena:ImportNotebook with WorkGroup, Name and Type IPYNB but NEITHER Payload nor NotebookS3LocationUri - observe the message 'Either Payload or NotebookS3LocationUri must be specified, but not both.' where AWS sends 'Either Payload or NotebookS3LocationUri is required' (cause 3).
5. athena:StartSession, athena:TerminateSession, then athena:GetSessionEndpoint on that session - observe AthenaErrorCode 'INVALID_INPUT' and '... in TERMINATED state' where AWS sends 'INVALID_REQUEST' and '... in STOPPED state' (cause 4).
6. athena:BatchGetPreparedStatement with PreparedStatementNames containing an element longer than 256 characters - observe the indexed member path and single-constraint message instead of AWS's 'preparedStatementNames' path with the full bracketed constraint set (cause 5).
