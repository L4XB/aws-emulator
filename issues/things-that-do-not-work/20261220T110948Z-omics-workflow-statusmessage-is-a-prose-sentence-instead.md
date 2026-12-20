Issue-Source: trace-sweep-divergence
Issue-Trace: omics-private-workflow-and-version-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-private-workflow-and-version-lifecycle omics-update-workflow-persists-name-description-and-storage omics-update-workflow-version-persists-description-and-storage omics-workflow-version-lifecycle
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflow|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.statusMessage
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 28cb03d2676ca974ee0f9e780542fdba73a8dd70

# omics workflow statusMessage is a prose sentence instead of AWS's definition summary lines

> _Note: this issue was identified against the code base at commit `28cb03d2676ca974ee0f9e780542fdba73a8dd70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflow

## Description
When a workflow (or a workflow version) is created from a definition archive, the emulator fills the record's `statusMessage` with an English prose sentence of its own composition instead of the structured, newline-separated definition summary AWS returns. The same wrong string is then served by every read of that record, so both GetWorkflow and GetWorkflowVersion diverge, and so do the Get* reads that follow an UpdateWorkflow / UpdateWorkflowVersion.

Both causes have ONE origin: `crate::state::read_definition(...)` composes `reading.status_message` (services/service-com-amazonaws-omics-omics/src/ops/create_workflow.rs:332-336 and :435 store it on the record), and the handlers merely echo `workflow.status_message` (services/service-com-amazonaws-omics-omics/src/ops/get_workflow.rs:299). A fixer must close BOTH causes below (2 in total) - the two read paths are listed separately because they are separately replayed - before submitting.

Cause 1 of 2: GetWorkflow returns a prose statusMessage.
AWS: Smithy: GetWorkflow, GET /workflow/{id}, success code 200, @readonly, endpoint hostPrefix workflows-; output member statusMessage targets WorkflowStatusMessage (documented only as "The workflow's status message", pattern ^[\p{L}||\p{M}||\p{Z}||\p{S}||\p{N}||\p{P}]+$, @cfnExcludeProperty). The model does not state the format, so: recorded behavior only. The recorded 200 body's statusMessage is a newline-separated SUMMARY OF THE PARSED DEFINITION, not a sentence: the first line is the main definition file's name, and each workflow declaration found in that file follows on its own line, indented by four spaces, with the whole value terminated by a newline. In the recording that is "main.wdl\n    workflow passthrough\n". The FIXED parts of that template are the structure: no prose, one entry per line, four-space indent before the "workflow <name>" line, trailing newline. The VARIABLE parts are the file name (taken from the request's `main`, or the entry point the archive reading selected) and the workflow name (parsed out of the definition). "main.wdl" and "passthrough" are that one recording's values filling the template, not part of it. Status 200; no error code or error message is involved.
Emulator: the 200 body returns statusMessage = "Parsed the workflow passthrough from main.wdl. Input parameters: label." - an invented English sentence that restates the same facts in prose, reorders them, and appends an input-parameter clause AWS does not put in this member at all.
Why: statusMessage is the member a client reads to learn what HealthOmics made of the definition it uploaded. Tooling that parses it - splitting on newlines to recover the main file and the declared entry points, which is what the recorded format invites - gets a single prose line it cannot parse, so the entry point and main file become unreadable; anything that diffs or asserts on the value sees a mismatch on every workflow.
Fix: `crate::state::read_definition` in services/service-com-amazonaws-omics-omics/src/state.rs, where `reading.status_message` is composed - build the newline-separated main-file + indented "workflow <name>" summary instead of a prose sentence, and drop the input-parameter clause (the parsed inputs already surface through `parameterTemplate`). The Get* handlers need no change; they already echo the stored value.
Traces: omics-private-workflow-and-version-lifecycle#task#2; also omics-update-workflow-persists-name-description-and-storage#task#2, #task#4 and #task#6 (the same wrong value is re-read after each UpdateWorkflow).

Cause 2 of 2: GetWorkflowVersion returns the same prose statusMessage.
AWS: Smithy: GetWorkflowVersion, GET /workflow/{workflowId}/version/{versionName}, success code 200, @readonly, hostPrefix workflows-; output member statusMessage targets the same WorkflowStatusMessage shape, same documentation and pattern. Recorded behavior only: the recorded 200 body's statusMessage uses the identical definition-summary format described in Cause 1 - main definition file name on the first line, each declared workflow on its own four-space-indented line, trailing newline (recorded as "main.wdl\n    workflow passthrough\n"). Status 200, no error code, no message.
Emulator: the 200 body returns "Parsed the workflow passthrough from main.wdl. Input parameters: label.", the same invented sentence, both on a freshly created version and on every read after an UpdateWorkflowVersion.
Why: same consequence as Cause 1, on the per-version read a client uses to confirm which definition a version pinned - the version's own definition summary is unparseable, so a caller cannot tell from the API which entry point the version runs.
Fix: same origin - `crate::state::read_definition` in services/service-com-amazonaws-omics-omics/src/state.rs, which also supplies the version record's status_message on CreateWorkflowVersion. Fix the composed format once; both read paths follow.
Traces: omics-private-workflow-and-version-lifecycle#task#6; also omics-update-workflow-version-persists-description-and-storage#task#4, #task#6, #task#9 and omics-workflow-version-lifecycle#task#4.

## Evidence
Both causes were produced by replaying trace set simparity-wire-aws-v1 against the emulator built from this checkout (517 steps, 484 passed, score 93.6%).

Cause 1 - GetWorkflow, fixture omics-private-workflow-and-version-lifecycle step task#2: expected status 200, actual 200; body diff `$.statusMessage: value_mismatch (expected 'main.wdl\n    workflow passthrough\n', got 'Parsed the workflow passthrough from main.wdl. Input parameters: label.')`. The cluster covers 4 steps: omics-private-workflow-and-version-lifecycle#task#2, omics-update-workflow-persists-name-description-and-storage#task#2, #task#4, #task#6.

Cause 2 - GetWorkflowVersion, fixture omics-private-workflow-and-version-lifecycle step task#6: expected status 200, actual 200; body diff `$.statusMessage: value_mismatch (expected 'main.wdl\n    workflow passthrough\n', got 'Parsed the workflow passthrough from main.wdl. Input parameters: label.')`. The cluster covers 5 steps: omics-private-workflow-and-version-lifecycle#task#6, omics-update-workflow-version-persists-description-and-storage#task#4, #task#6, #task#9, omics-workflow-version-lifecycle#task#4.

Expected shape of the value: line 1 = the main definition file name; line 2..n = one four-space-indented "workflow <name>" line per workflow declared in that file; trailing newline. Got: one prose sentence with no newlines, plus an "Input parameters: ..." clause that has no counterpart in the recorded value. The particular file name (main.wdl), workflow name (passthrough) and parameter name (label) are this recording's values, not requirements - the requirement is the structure and the absence of prose.

Source corroboration for the single origin: services/service-com-amazonaws-omics-omics/src/ops/create_workflow.rs:332-336 calls `crate::state::read_definition(engine, &definition_content, main)` and :435 stores `status_message: reading.status_message` on the record; services/service-com-amazonaws-omics-omics/src/ops/get_workflow.rs:299 returns `status_message: workflow.status_message.clone()` verbatim. No status or error-code divergence is involved in either cause.

## Steps to Reproduce
1. CreateWorkflow with a definitionZip whose archive contains a single WDL file declaring one workflow, and with main set to that file name. Wait for the workflow to settle to ACTIVE.
2. GetWorkflow(id=<that id>) and read statusMessage: the emulator returns the prose sentence "Parsed the workflow <name> from <file>. Input parameters: <params>." Expected: "<file>\n    workflow <name>\n".
3. CreateWorkflowVersion on that workflow with the same archive, then GetWorkflowVersion(workflowId=..., versionName=...) and read statusMessage: the same prose sentence is returned. Expected: the same "<file>\n    workflow <name>\n" summary.
4. UpdateWorkflow (name/description/storage) and UpdateWorkflowVersion (description/storage), then re-read with GetWorkflow / GetWorkflowVersion: statusMessage still carries the prose sentence.
5. Re-replay fixture omics-private-workflow-and-version-lifecycle steps task#2 and task#6 to confirm the fix; both diverge today on exactly the $.statusMessage diff quoted under Evidence.
