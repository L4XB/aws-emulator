Issue-Source: trace-sweep-divergence
Issue-Trace: athena-notebook-rename-content-and-delete
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-notebook-rename-content-and-delete
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|UpdateNotebookMetadata|4xx->2xx|$
Issue-Key: athena|UpdateNotebookMetadata|4xx->2xx|status
Issue-Key: athena|GetNotebookMetadata|2xx->2xx|$.NotebookMetadata.Name
Issue-Key: athena|ExportNotebook|2xx->2xx|$.NotebookMetadata.Name
Issue-Key: athena|ListNotebookMetadata|2xx->2xx|$.NotebookMetadataList[*]
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# athena: the NotebookName pattern is not enforced on rename, so an invalid name is stored and echoed everywhere

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateNotebookMetadata

## Description
FOUR causes with one root: UpdateNotebookMetadata does not apply the modeled NotebookName pattern, so a rename to a name containing a forbidden character is ACCEPTED with 200 and then persisted. The three downstream causes are the same bad name observed on each read path, and each is a separate replayed step that must be re-run to confirm the fix.

Cause 1 of 4: UpdateNotebookMetadata accepts a Name that violates the NotebookName pattern.
AWS: Smithy: UpdateNotebookMetadata (PATCH /notebooks/{NotebookId}/metadata, 200) has Name required, target NotebookName, @length 1..255 and @pattern ^(?!.*[/:\\])[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]+$ - the leading negative lookahead forbids '/', ':' and '\\' anywhere in the name. Its modeled client refusal is InvalidRequestException (400). The recorded refusal is 400 with __type 'InvalidRequestException', AthenaErrorCode = ErrorCode = 'INVALID_INPUT' and Message in AWS's standard validation form: "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!.*[/:\\])[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]+" - fixed text is the '<n> validation error detected: Value at ... failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>' frame plus the pattern itself; the variable parts are the error count and the member name 'name'.
Emulator: answers 200 with an empty body and performs the rename.
Why: a client that relies on the service to reject an unusable notebook name gets a success, so the invalid name is committed to state; validation that AWS performs server-side is silently skipped and the client has no signal to correct the input.
Fix: the UpdateNotebookMetadata input validation in the athena service crate - apply the NotebookName length and pattern constraints before mutating state, and raise InvalidRequestException (400) with the validation message above.
Traces: athena-notebook-rename-content-and-delete#task#10.

Cause 2 of 4: GetNotebookMetadata echoes the invalid stored name.
AWS: Smithy: NotebookMetadata.Name carries the same NotebookName @pattern, so a name containing '/' can never be observed on this read path - the rename that would have produced it was refused.
Emulator: returns 200 with NotebookMetadata.Name still carrying the forbidden-character suffix the rename should have rejected.
Why: the response violates its own modeled constraint, so a strict client SDK or validating proxy can reject the emulator's response outright.
Fix: fixing cause 1 removes the state this read exposes; no separate change is expected here, but this step must be re-replayed.
Traces: athena-notebook-rename-content-and-delete#task#11.

Cause 3 of 4: ExportNotebook echoes the invalid stored name in NotebookMetadata.Name.
AWS: Smithy: ExportNotebook (GET /notebooks/{NotebookId}/export, 200) returns NotebookMetadata (same constrained Name) and Payload.
Emulator: returns 200 with NotebookMetadata.Name carrying the forbidden-character suffix.
Why: as cause 2, on the export path a client uses to round-trip a notebook.
Fix: as cause 2 - downstream of the missing validation.
Traces: athena-notebook-rename-content-and-delete#task#13.

Cause 4 of 4: ListNotebookMetadata lists the notebook under the invalid name.
AWS: Smithy: ListNotebookMetadata (POST /workgroups/{WorkGroup}/notebooks/list, 200) returns NotebookMetadataList of NotebookMetadata; every Name in it satisfies the NotebookName pattern.
Emulator: returns 200 and the single listed entry's Name carries the forbidden-character suffix (the entry's other members - NotebookId, WorkGroup, Type IPYNB, CreationTime, LastModifiedTime - match; the ids and timestamps are per-run values).
Why: as cause 2, on the listing path.
Fix: as cause 2 - downstream of the missing validation.
Traces: athena-notebook-rename-content-and-delete#task#14.

## Evidence
Cause 1 - athena-notebook-rename-content-and-delete#task#10, UpdateNotebookMetadata: status expected 400, got 200; body expected {'__type': 'InvalidRequestException', 'AthenaErrorCode': 'INVALID_INPUT', 'ErrorCode': 'INVALID_INPUT', 'Message': "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!.*[/:\\])[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]+"}, got {} (empty body).
Cause 2 - athena-notebook-rename-content-and-delete#task#11, GetNotebookMetadata, 200 vs 200: $.NotebookMetadata.Name expected '<notebook-name>', got '<notebook-name>/part' - i.e. the emulator returns the name with the '/'-bearing suffix the rename supplied.
Cause 3 - athena-notebook-rename-content-and-delete#task#13, ExportNotebook, 200 vs 200: $.NotebookMetadata.Name same mismatch, name carries the '/part' suffix.
Cause 4 - athena-notebook-rename-content-and-delete#task#14, ListNotebookMetadata, 200 vs 200: $.NotebookMetadataList[0] differs only in Name, which carries the '/part' suffix; NotebookId, WorkGroup, Type 'IPYNB', CreationTime and LastModifiedTime are otherwise as recorded (those ids/timestamps are per-run values).

## Steps to Reproduce
1. athena:CreateWorkGroup for a Spark-enabled workgroup, then athena:CreateNotebook with a valid Name.
2. athena:UpdateNotebookMetadata on the returned NotebookId with Name set to a string containing '/' (e.g. '<valid-name>/part') - AWS refuses with 400 InvalidRequestException and the 'Value at \'name\' failed to satisfy constraint: Member must satisfy regular expression pattern: ...' message; the emulator answers 200 (cause 1). Repeat with ':' and '\\' - the same pattern forbids them.
3. athena:GetNotebookMetadata on that NotebookId - observe Name returned with the '/' still in it (cause 2).
4. athena:ExportNotebook on it - observe NotebookMetadata.Name likewise (cause 3).
5. athena:ListNotebookMetadata for the workgroup - observe the entry listed under the invalid Name (cause 4).
