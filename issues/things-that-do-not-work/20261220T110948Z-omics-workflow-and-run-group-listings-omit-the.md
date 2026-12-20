Issue-Source: trace-sweep-divergence
Issue-Trace: omics-private-workflow-and-version-lifecycle
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-private-workflow-and-version-lifecycle omics-run-batch-operations-on-unknown-batch-not-found omics-run-group-limits-round-trip-and-removal omics-workflow-version-lifecycle
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListWorkflows|2xx->2xx|$.items
Issue-Key: omics|ListBatch|2xx->2xx|$.items
Issue-Key: omics|ListRunGroups|2xx->2xx|$.items
Issue-Key: omics|ListWorkflowVersions|2xx->2xx|$.items
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 28cb03d2676ca974ee0f9e780542fdba73a8dd70

# omics workflow and run-group listings omit the empty items array where AWS returns []

> _Note: this issue was identified against the code base at commit `28cb03d2676ca974ee0f9e780542fdba73a8dd70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkflows

## Description
Four omics @paginated listings answer 200 with the modeled item-list member ABSENT from the JSON body whenever the page they return is empty; the same operation does emit the member on a non-empty page. The handlers themselves all build the list and return it present-but-empty (ListWorkflows returns `items: Some(items)` at services/service-com-amazonaws-omics-omics/src/ops/list_workflows.rs:262-265 even when the Vec is empty), so the member is being dropped on the way out, in the restJson1 output-serialization path for these response shapes, not in the handler bodies.

A fixer must close ALL FOUR causes below (4 in total) before submitting; each names its own fixture and step.

NOTE on an already-open issue: 20261219T111611Z-omics-list-responses-drop-the-item-list-member.md reports the same class of defect for ListMultipartReadSetUploads, ListReadSetUploadParts, ListWorkflowVersions, ListRunCaches and ListBatch, grounded in the BEHAVIORAL suite. It does not carry the wire replay keys of the fixture steps below, and it does not name ListWorkflows or ListRunGroups at all, so it does not cover these causes. Also note that several other open omics issues (20261215T193636Z-omics-list-responses-diverge-from-aws-empty-item.md, 20261213T221935Z-omics-sequence-store-job-listings-emit-an-empty.md, 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md) require the OPPOSITE convention on OTHER operations, where the recorded AWS body omits the empty collection. The convention is therefore PER OPERATION: a blanket "always emit []" or "always skip empty" rule in the shared serializer cannot satisfy both sets, so the fix must be scoped to the four response shapes named here.

Cause 1 of 4: ListWorkflows omits `items` when no workflow matches.
AWS: Smithy: ListWorkflows, GET /workflow, success code 200, @readonly, endpoint hostPrefix workflows-; output shape ListWorkflowsResponse models items (WorkflowList, type list) and nextToken (WorkflowListToken, @length 1..128); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxResults, items: items}. The model does not state presence-on-empty, so: recorded behavior only - the recorded 200 body carries `items` as the empty array [] when the account/filter holds no workflow. Status 200; no error code and no error message are involved - presence of the modeled member is the whole requirement.
Emulator: the 200 body carries NO `items` key at all for an empty result (replay reports `$.items: type_mismatch (expected [], got None)`), while the same call with workflows present does carry it.
Why: a client enumerating workflows - including the documented "list to confirm the delete took effect" sequence - cannot read the empty page. Every SDK consumer doing `resp["items"]` or `page["items"]` over the @paginated items member raises KeyError instead of observing zero workflows, so "there are none" becomes indistinguishable from a malformed response.
Fix: the restJson1 output serialization of ListWorkflowsResponse, reached from the handler at services/service-com-amazonaws-omics-omics/src/ops/list_workflows.rs - emit `items` as [] for an empty page, the way a non-empty page already emits it.
Traces: omics-private-workflow-and-version-lifecycle#task#12.

Cause 2 of 4: ListBatch omits `items` when the filter matches no run batch.
AWS: Smithy: ListBatch, GET /runBatch, success code 200, @readonly, hostPrefix workflows-; input filters maxItems/startingToken/status/name/runGroupId, all @httpQuery; output shape ListBatchResponse models items (BatchList, type list) and nextToken (ListToken, @length 1..128); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxItems, items: items}. Recorded behavior only: the recorded 200 body carries `items` as [] for a lookup that matches no batch. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key for the non-matching lookup (`$.items: type_mismatch (expected [], got None)`).
Why: a filtered listing that matches nothing is the normal negative answer here - it is how a client proves a batch does not exist without relying on an error. Dropping the member makes that answer unreadable and breaks every paginator loop over a filtered ListBatch.
Fix: the restJson1 output serialization of ListBatchResponse, reached from services/service-com-amazonaws-omics-omics/src/ops/list_batch.rs - emit `items` as [] for an empty or filtered-out page.
Traces: omics-run-batch-operations-on-unknown-batch-not-found#task#1.

Cause 3 of 4: ListRunGroups omits `items` when the account holds no run group.
AWS: Smithy: ListRunGroups, GET /runGroup, success code 200, @readonly, hostPrefix workflows-; output shape ListRunGroupsResponse models items (RunGroupList, type list) and nextToken (RunGroupListToken, @length 1..128); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxResults, items: items}. Recorded behavior only: the recorded 200 body carries `items` as [] after the account's last run group is removed. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key once the listing is empty (`$.items: type_mismatch (expected [], got None)`).
Why: ListRunGroups is the account-level enumeration a client polls to confirm a DeleteRunGroup took effect; with the member absent that confirmation raises instead of returning zero groups.
Fix: the restJson1 output serialization of ListRunGroupsResponse, reached from services/service-com-amazonaws-omics-omics/src/ops/list_run_groups.rs - emit `items` as [] for an empty page.
Traces: omics-run-group-limits-round-trip-and-removal#task#9.

Cause 4 of 4: ListWorkflowVersions omits `items` when the workflow has no versions left.
AWS: Smithy: ListWorkflowVersions, GET /workflow/{workflowId}/version, success code 200, @readonly, hostPrefix workflows-; input requires workflowId (WorkflowId, @httpLabel, @length 1..18, pattern ^[0-9]+$); output shape ListWorkflowVersionsResponse models items (WorkflowVersionList, type list) and nextToken (WorkflowVersionListToken, @length 1..256); @paginated items = items. Recorded behavior only: the recorded 200 body carries `items` as [] after the workflow's last version is deleted. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key once the workflow has no versions (`$.items: type_mismatch (expected [], got None)`).
Why: a caller polling ListWorkflowVersions to learn that the version it deleted is gone - the precondition HealthOmics requires before DeleteWorkflow is accepted - cannot read that answer, so the documented delete-the-versions-then-delete-the-workflow sequence cannot be driven through the emulator.
Fix: the restJson1 output serialization of ListWorkflowVersionsResponse, reached from services/service-com-amazonaws-omics-omics/src/ops/list_workflow_versions.rs - emit `items` as [] for an empty page.
Traces: omics-workflow-version-lifecycle#task#9.

## Evidence
All four causes were produced by replaying trace set simparity-wire-aws-v1 against the emulator built from this checkout (517 steps, 484 passed, score 93.6%).

Cause 1 - ListWorkflows, fixture omics-private-workflow-and-version-lifecycle step task#12: expected status 200, actual 200; body diff `$.items: type_mismatch (expected [], got None)`. Expected: 200 with "items": []. Got: 200 with no "items" member.

Cause 2 - ListBatch, fixture omics-run-batch-operations-on-unknown-batch-not-found step task#1: expected status 200, actual 200; `$.items: type_mismatch (expected [], got None)`. Expected: 200 with "items": []. Got: 200 with no "items" member.

Cause 3 - ListRunGroups, fixture omics-run-group-limits-round-trip-and-removal step task#9: expected status 200, actual 200; `$.items: type_mismatch (expected [], got None)`. Expected: 200 with "items": []. Got: 200 with no "items" member.

Cause 4 - ListWorkflowVersions, fixture omics-workflow-version-lifecycle step task#9: expected status 200, actual 200; `$.items: type_mismatch (expected [], got None)`. Expected: 200 with "items": []. Got: 200 with no "items" member.

In every case the status is correct (200) and no error code or error message is involved; the divergence is purely the presence of the modeled @paginated items member. Corroborating source evidence that the drop is in serialization rather than the handler: services/service-com-amazonaws-omics-omics/src/ops/list_workflows.rs:224 builds the Vec and :262-265 returns `items: Some(items)` unconditionally, so an empty page leaves the handler with the member PRESENT and empty. The workflow ids, run-group ids and batch names in any one replay are per-run values, not requirements.

## Steps to Reproduce
1. ListWorkflows: against a store holding no workflow (or after deleting every workflow), call GET /workflow. The 200 body has no "items" key; an SDK read of resp["items"] raises KeyError. Expected: "items": [].
2. ListBatch: call GET /runBatch with a name=/status=/runGroupId= filter that matches no run batch (or with no batch created at all). The 200 body has no "items" key, while the same call that does match a batch carries it. Expected: "items": [].
3. ListRunGroups: CreateRunGroup, then DeleteRunGroup, then call GET /runGroup. The 200 body has no "items" key. Expected: "items": [].
4. ListWorkflowVersions: CreateWorkflow, CreateWorkflowVersion, DeleteWorkflowVersion, then call GET /workflow/{workflowId}/version. The 200 body has no "items" key. Expected: "items": [].
5. Re-replay fixture omics-private-workflow-and-version-lifecycle step task#12, omics-run-batch-operations-on-unknown-batch-not-found step task#1, omics-run-group-limits-round-trip-and-removal step task#9 and omics-workflow-version-lifecycle step task#9 to confirm the fix; each diverges today on exactly the diff quoted under Evidence.
