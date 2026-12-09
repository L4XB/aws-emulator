Issue-Source: trace-sweep-divergence
Issue-Trace: omics-private-workflow-and-version-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-private-workflow-and-version-lifecycle omics-run-batch-processed-then-deleted omics-run-cancel-then-delete-removes-run omics-update-workflow-persists-name-description-and-storage omics-update-workflow-version-persists-description-and-storage omics-workflow-run-completes-and-deletes omics-workflow-version-lifecycle
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflow|2xx->2xx|$.parameterTemplate
Issue-Key: omics|ListWorkflows|2xx->2xx|$.items[*].digest
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.parameterTemplate
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.tags
Issue-Key: omics|CreateWorkflowVersion|2xx->2xx|$.tags
Issue-Key: omics|GetWorkflow|2xx->2xx|$.tags
Issue-Related: 20261209T095419Z-omics-update-operations-do-not-persist-changes-to.md
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# Workflow reads omit modeled members and return the digest without its sha256 prefix

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflow

## Description
The workflow read model is incomplete across GetWorkflow, GetWorkflowVersion, ListWorkflows, CreateWorkflowVersion: members AWS always returns for a private WDL workflow are absent, and the workflow digest is serialized without the algorithm prefix. Ten causes, one per diverging step.

Cause 1 of 10: GetWorkflow omits main, parameterTemplate, statusMessage and storageType, and returns a bare hex digest.
AWS: Smithy: GetWorkflowResponse members digest (WorkflowDigest, length 1..64), main (WorkflowMain), parameterTemplate (WorkflowParameterTemplate map), statusMessage (WorkflowStatusMessage), storageType (StorageType). Recorded AWS values: digest is the prefixed form 'sha256:<64 hex chars>'; main is the entry-point file name taken from the uploaded definition ('main.wdl'); parameterTemplate is derived from the definition's inputs, one entry per parameter with members description and optional; statusMessage is the engine's parse report for the definition; storageType defaults to 'DYNAMIC'.
Emulator: returns the digest as the bare hex string with no 'sha256:' prefix and omits main, parameterTemplate, statusMessage and storageType.
Why: a client comparing the digest it computed ('sha256:...') against the one the service reports never matches, and clients that build a run's parameters from parameterTemplate see no parameters at all.
Fix: the GetWorkflow serializer / workflow state - store and emit the prefixed digest and populate main, parameterTemplate, statusMessage, storageType when the definition is ingested.
Traces: omics-private-workflow-and-version-lifecycle#task#2.

Cause 2 of 10: ListWorkflows items carry the same unprefixed digest.
AWS: Smithy: ListWorkflows items (WorkflowListItem) carry digest (WorkflowDigest); recorded value is 'sha256:<hex>'.
Emulator: items[0].digest is the bare hex string.
Why: list and get disagree with the client-computed digest, breaking digest-based workflow identity checks.
Fix: the shared workflow digest formatting used by the list serializer.
Traces: omics-private-workflow-and-version-lifecycle#task#3.

Cause 3 of 10: GetWorkflowVersion omits main, parameterTemplate, statusMessage, storageType and tags.
AWS: Smithy: GetWorkflowVersionResponse models main, parameterTemplate, statusMessage, storageType and tags (TagMap). Recorded: main 'main.wdl', parameterTemplate derived from the definition, storageType 'DYNAMIC', tags present (empty map when the version carries no tags).
Emulator: all five members are absent from the 200 body.
Why: a version read cannot be used to construct a run or to enumerate tags; absent is not the same as empty for tags.
Fix: the GetWorkflowVersion serializer / workflow-version state.
Traces: omics-private-workflow-and-version-lifecycle#task#6.

Cause 4 of 10: CreateWorkflowVersion omits the tags map.
AWS: Smithy: CreateWorkflowVersionResponse models tags (TagMap). AWS returns tags as an empty object when the request carried no tags.
Emulator: the 201 body has no tags member.
Why: SDK callers that read response.tags get null instead of an empty map.
Fix: the CreateWorkflowVersion serializer - always emit the tags map.
Traces: omics-private-workflow-and-version-lifecycle#task#5.

Cause 5 of 10: GetWorkflow omits parameterTemplate, storageType and tags and reports a digest the recording does not pin.
AWS: as cause 1/3 - parameterTemplate, storageType 'DYNAMIC' and tags (empty map) are present.
Emulator: those three members are absent; the digest value also differs from the recorded one (recording does not assert the exact digest, only its presence/shape).
Why: same as causes 1 and 4.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-run-batch-processed-then-deleted#task#5.

Cause 6 of 10: GetWorkflow omits main and storageType and returns an unprefixed digest.
AWS: as cause 1.
Emulator: digest bare hex, main and storageType absent.
Why: as cause 1.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-run-cancel-then-delete-removes-run#task#5.

Cause 7 of 10: GetWorkflow omits main and statusMessage and returns an unprefixed digest.
AWS: as cause 1; recorded statusMessage is the engine's definition-parse report, which for a definition without declared inputs begins with the fixed sentence 'No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters.' followed by the parsed definition outline.
Emulator: statusMessage and main absent; digest unprefixed.
Why: a client cannot tell why a workflow exposes no parameters.
Fix: the GetWorkflow serializer / workflow ingest that produces statusMessage.
Traces: omics-update-workflow-persists-name-description-and-storage#task#2.

Cause 8 of 10: GetWorkflowVersion omits main and statusMessage.
AWS: as causes 3 and 7.
Emulator: both members absent from the 200 body.
Why: as cause 7.
Fix: the GetWorkflowVersion serializer / workflow-version ingest.
Traces: omics-update-workflow-version-persists-description-and-storage#task#4.

Cause 9 of 10: GetWorkflow omits parameterTemplate, statusMessage and tags and returns an unprefixed digest.
AWS: as causes 1, 3 and 4.
Emulator: digest bare hex; parameterTemplate, statusMessage and tags absent.
Why: as cause 1.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-workflow-run-completes-and-deletes#task#5.

Cause 10 of 10: GetWorkflowVersion omits main, parameterTemplate and statusMessage.
AWS: as causes 3 and 7; the recorded statusMessage also reports container-image findings for the parsed definition.
Emulator: all three members absent.
Why: as causes 3 and 7.
Fix: the GetWorkflowVersion serializer / workflow-version ingest.
Traces: omics-workflow-version-lifecycle#task#4.

## Evidence
Cause 1: GetWorkflow 200 - digest expected 'sha256:c9cc2b03...e5660', got 'c9cc2b03...e5660'; main 'main.wdl', parameterTemplate {'label': {...}}, statusMessage and storageType 'DYNAMIC' all missing.
Cause 2: ListWorkflows 200 - items[0].digest expected 'sha256:...', got bare hex.
Cause 3: GetWorkflowVersion 200 - main, parameterTemplate, statusMessage, storageType, tags missing.
Cause 4: CreateWorkflowVersion 201 - tags expected {}, got None.
Cause 5: GetWorkflow 200 - parameterTemplate, storageType, tags missing; digest not the recorded shape.
Cause 6: GetWorkflow 200 - digest unprefixed; main, storageType missing.
Cause 7: GetWorkflow 200 - digest unprefixed; main, statusMessage missing.
Cause 8: GetWorkflowVersion 200 - main, statusMessage missing.
Cause 9: GetWorkflow 200 - digest unprefixed; parameterTemplate, statusMessage, tags missing.
Cause 10: GetWorkflowVersion 200 - main, parameterTemplate, statusMessage missing.

## Steps to Reproduce
1. Replay omics-private-workflow-and-version-lifecycle and inspect steps task#2 (GetWorkflow), task#3 (ListWorkflows), task#5 (CreateWorkflowVersion), task#6 (GetWorkflowVersion).
2. Replay omics-run-batch-processed-then-deleted#task#5, omics-run-cancel-then-delete-removes-run#task#5, omics-update-workflow-persists-name-description-and-storage#task#2, omics-update-workflow-version-persists-description-and-storage#task#4, omics-workflow-run-completes-and-deletes#task#5, omics-workflow-version-lifecycle#task#4.
3. Each 200 body misses the modeled members listed above and the digest lacks the 'sha256:' prefix.
