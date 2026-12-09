Issue-Source: trace-sweep-divergence
Issue-Trace: omics-update-workflow-persists-name-description-and-storage
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-update-workflow-persists-name-description-and-storage omics-update-workflow-version-persists-description-and-storage omics-run-cache-create-update-delete-lifecycle omics-run-cache-update-visible-in-get-and-list omics-run-cache-update-changes-behavior-and-name omics-sequence-store-update-list-and-delete omics-sequence-store-update-renames-and-relists
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflow|2xx->2xx|$.description
Issue-Key: omics|GetWorkflow|2xx->2xx|$.digest
Issue-Key: omics|GetWorkflow|2xx->2xx|$.main
Issue-Key: omics|GetWorkflow|2xx->2xx|$.name
Issue-Key: omics|GetWorkflow|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflow|2xx->2xx|$.storageCapacity
Issue-Key: omics|GetWorkflow|2xx->2xx|$.storageType
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.description
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.main
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.storageCapacity
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.storageType
Issue-Key: omics|GetRunCache|2xx->2xx|$.cacheBehavior
Issue-Key: omics|GetRunCache|2xx->2xx|$.cacheS3Uri
Issue-Key: omics|GetRunCache|2xx->2xx|$.description
Issue-Key: omics|GetRunCache|2xx->2xx|$.name
Issue-Key: omics|ListRunCaches|2xx->2xx|$.items[arn="arn:aws:omics:us-west-2:000000000000:runCache/1750000"].cacheBehavior
Issue-Key: omics|ListRunCaches|2xx->2xx|$.items[arn="arn:aws:omics:us-west-2:000000000000:runCache/1750000"].cacheS3Uri
Issue-Key: omics|ListRunCaches|2xx->2xx|$.items[arn="arn:aws:omics:us-west-2:000000000000:runCache/1750000"].name
Issue-Key: omics|GetSequenceStore|2xx->2xx|$.description
Issue-Key: omics|GetSequenceStore|2xx->2xx|$.name
Issue-Key: omics|GetSequenceStore|2xx->2xx|$.updateTime
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# omics Update operations do not persist changes to the stored resource

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWorkflow

## Description
Every HealthOmics mutation of the Update* family is accepted by the emulator (2xx, empty or echoed body) but changes nothing in state: the subsequent read-back returns the pre-update values. Six distinct causes, one per updating operation/read-back path.

Cause 1 of 6: UpdateWorkflow does not persist name, description, storageType or storageCapacity.
AWS: Smithy: UpdateWorkflow (POST /workflow/{id}) mutates the Workflow resource; GetWorkflow output carries name (WorkflowName), description (WorkflowDescription), storageType (StorageType) and storageCapacity (Integer, range 0..100000). A read after a successful update returns the NEW values, and storageType switches to STATIC when a storageCapacity is set.
Emulator: GetWorkflow after UpdateWorkflow still answers 200 with the pre-update name and description, storageType 'DYNAMIC' and no storageCapacity member at all (expected storageType 'STATIC' with the requested capacity).
Why: a client that renames/resizes a workflow and re-reads it sees its edit silently discarded; infrastructure tooling that reconciles desired vs actual state loops forever.
Fix: the UpdateWorkflow handler / workflow state store - the mutation must write through to the stored workflow record that GetWorkflow and ListWorkflows read.
Traces: omics-update-workflow-persists-name-description-and-storage#task#4 (and #task#6).

Cause 2 of 6: UpdateWorkflowVersion does not persist description, storageType or storageCapacity.
AWS: Smithy: GetWorkflowVersion output carries description (WorkflowVersionDescription), storageType, storageCapacity; a read after UpdateWorkflowVersion returns the updated values.
Emulator: GetWorkflowVersion after the update returns the pre-update description, storageType 'DYNAMIC' and omits storageCapacity.
Why: version-level configuration edits are lost; a run started from the version uses stale storage settings.
Fix: the UpdateWorkflowVersion handler / workflow-version state.
Traces: omics-update-workflow-version-persists-description-and-storage#task#6 (and #task#9).

Cause 3 of 6: UpdateRunCache does not persist cacheBehavior, description or name (GetRunCache read-back).
AWS: Smithy: UpdateRunCache (POST /runCache/{id}, 202) takes cacheBehavior (CacheBehavior), description (UserCustomDescription) and name (UserCustomName); GetRunCache returns those members with the updated values.
Emulator: GetRunCache after the update still returns the creation-time cacheBehavior, description and name.
Why: a client cannot change a run cache's behaviour; runs keep caching under the old policy.
Fix: the UpdateRunCache handler / run-cache state. (The cacheS3Uri divergence on the same step is a separate defect, filed as the omics storage-response issue.)
Traces: omics-run-cache-create-update-delete-lifecycle#task#5.

Cause 4 of 6: UpdateRunCache no-op observed on a second fixture (rename + behaviour change).
AWS: as cause 3 - the renamed cache is returned by GetRunCache.
Emulator: GetRunCache returns the original name, description and cacheBehavior 'CACHE_ON_FAILURE' where the update requested 'CACHE_ALWAYS'.
Why: same as cause 3.
Fix: the UpdateRunCache handler / run-cache state.
Traces: omics-run-cache-update-changes-behavior-and-name#task#5.

Cause 5 of 6: the stale run cache is also served by ListRunCaches.
AWS: Smithy: ListRunCaches items carry the same members as GetRunCache, so an updated cache is listed with its new name/behaviour.
Emulator: the listed item for the updated cache ARN still carries the pre-update name and cacheBehavior.
Why: list-then-reconcile clients never observe the update.
Fix: the run-cache state read path shared by GetRunCache and ListRunCaches.
Traces: omics-run-cache-update-visible-in-get-and-list#task#6.

Cause 6 of 6: UpdateSequenceStore does not persist name/description and never sets updateTime.
AWS: Smithy: UpdateSequenceStore (PATCH /sequencestore/{id}) takes name and description; GetSequenceStore output carries name, description and updateTime (Timestamp, date-time) - updateTime is present once the store has been updated.
Emulator: GetSequenceStore returns the original name and description and omits updateTime entirely.
Why: renames are lost and a client cannot tell whether a store was ever modified.
Fix: the UpdateSequenceStore handler / sequence-store state (set updateTime on mutation).
Traces: omics-sequence-store-update-list-and-delete#task#4 (and omics-sequence-store-update-renames-and-relists#task#4).

## Evidence
Cause 1: GetWorkflow 200 - expected description 'tally workflow after update', got 'tally workflow before update'; expected name '<renamed>', got '<original>'; expected storageType 'STATIC' + storageCapacity 1200, got 'DYNAMIC' and no storageCapacity.
Cause 2: GetWorkflowVersion 200 - expected description 'version after update', got 'version before update'; storageType expected 'STATIC', got 'DYNAMIC'; storageCapacity 1200 missing.
Cause 3/4: GetRunCache 200 - cacheBehavior expected 'CACHE_ALWAYS', got 'CACHE_ON_FAILURE'; description/name still the pre-update values.
Cause 5: ListRunCaches 200 - items[arn=...runCache/<id>].cacheBehavior expected 'CACHE_ALWAYS', got 'CACHE_ON_FAILURE'; .name still the pre-update name.
Cause 6: GetSequenceStore 200 - description expected 'updated description', got 'original description'; name still the pre-update name; updateTime missing.

## Steps to Reproduce
1. Replay fixture omics-update-workflow-persists-name-description-and-storage and compare step task#4 (GetWorkflow after UpdateWorkflow).
2. Replay omics-update-workflow-version-persists-description-and-storage step task#6, omics-run-cache-create-update-delete-lifecycle step task#5, omics-run-cache-update-changes-behavior-and-name step task#5, omics-run-cache-update-visible-in-get-and-list step task#6, omics-sequence-store-update-list-and-delete step task#4.
3. Each read-back returns the pre-update values; AWS returns the updated ones.
