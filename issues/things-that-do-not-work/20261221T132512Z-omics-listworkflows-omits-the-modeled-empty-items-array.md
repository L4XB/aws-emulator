Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: omics.create-workflow-storage-capacity-refused-for-dynamic-only
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics.create-workflow-storage-capacity-refused-for-dynamic-only|_named#11|KeyError|return [item["id"] for page in pages for item in page["items"] if item["name"] == name]
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: b7c3723826ff6389767c70bbd2f1e4dbaf5535bf

# omics ListWorkflows omits the modeled empty items array, so a name filter matching no workflow raises KeyError instead of returning an empty page

> _Note: this issue was identified against the code base at commit `b7c3723826ff6389767c70bbd2f1e4dbaf5535bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkflows

## Description
Cause 1 of 1: ListWorkflows answers 200 with the modeled @paginated items member ABSENT from the JSON body whenever the page it returns is empty (here a name= filter that matches no workflow, because the CreateWorkflow it names was correctly refused). The same operation does emit the member on a non-empty page.

AWS: Smithy (services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json): ListWorkflows, GET /workflow, success code 200, @readonly, endpoint hostPrefix workflows-; input filters type/name/startingToken/maxResults, all @httpQuery (name -> WorkflowName, @length 1..128); output shape ListWorkflowsResponse models items (WorkflowList, type list) and nextToken (WorkflowListToken, @length 1..128); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxResults, items: items}. The model does not state presence-on-empty, so: recorded behavior only - the recorded 200 body carries `items` as the empty array [] when the filter matches no workflow. Status 200; no error code and no error message are involved - presence of the modeled member is the whole requirement.
Emulator: the 200 body for a name= filter that matches nothing carries NO `items` key at all. Paginating ListWorkflows and reading page["items"] raises `KeyError: 'items'` (check_omics_create_workflow_storage_capacity_refused_for_dynamic_only.py:103, `return [item["id"] for page in pages for item in page["items"] if item["name"] == name]`). The refusal under test (CreateWorkflow with storageType=DYNAMIC plus storageCapacity -> ValidationException "You cannot set the storage capacity for workflows that use DYNAMIC run storage type. The system automatically adjusts the storage size as required during the run.") was answered correctly; the check dies only on the listing that follows it.
Why: a client enumerating workflows by name - the documented way to confirm that a refused CreateWorkflow left nothing behind, and the normal negative answer of a filtered listing - cannot read the empty page at all. Every SDK/paginator consumer doing resp["items"] or page["items"] over the @paginated items member raises instead of observing zero workflows, so "there is no such workflow" is indistinguishable from a malformed response.
Fix: the restJson1 output serialization of ListWorkflowsResponse, reached from the ListWorkflows handler - emit `items` as [] for an empty or filtered-out page, the way a non-empty page already emits it. The handler itself already returns the member present-but-empty, so the drop is in the serialization path for this response shape.
Traces: omics.create-workflow-storage-capacity-refused-for-dynamic-only.

Related open issues that do NOT cover this cause as a behavioral finding: 20261219T111611Z-omics-list-responses-drop-the-item-list-member.md reports the same class of defect for ListMultipartReadSetUploads, ListReadSetUploadParts, ListWorkflowVersions, ListRunCaches and ListBatch but does not name ListWorkflows; 20261220T110948Z-omics-workflow-and-run-group-listings-omit-the.md names ListWorkflows but carries only WIRE replay keys (fixture omics-private-workflow-and-version-lifecycle#task#12) and not this check's replay key, so this behavioral check is not re-replayed by it. Note also that several other open omics issues (20261215T193636Z, 20261213T221935Z, 20261212T104607Z) require the OPPOSITE convention on OTHER operations where the recorded AWS body omits the empty collection: the convention is PER OPERATION, so a blanket "always emit []" rule in the shared serializer would re-break those.

## Evidence
Produced by replaying suite simparity-behavioral-aws-v1 against the emulator built from this checkout (61/74 checks passed; omics 57/66).

Failing check omics.create-workflow-storage-capacity-refused-for-dynamic-only:
  File "check_omics_create_workflow_storage_capacity_refused_for_dynamic_only.py", line 129, in run
    listed = _named(omics, refused_name)
  File "check_omics_create_workflow_storage_capacity_refused_for_dynamic_only.py", line 103, in _named
    return [item["id"] for page in pages for item in page["items"] if item["name"] == name]
  KeyError: 'items'

The check reached line 129, i.e. the preceding assertion on the DYNAMIC+storageCapacity refusal (ValidationException with the message quoted in the description) already passed. The failing call is `omics.get_paginator("list_workflows").paginate(name=<a name no workflow carries>)`.

Expected: 200 with "items": [] (and no nextToken). Got: 200 with no "items" member at all. The workflow name in any one replay is a per-run value (ctx.unique_name("sim2real-behav-dyncap-")), not a requirement; the requirement is that the modeled items member is present and empty.

## Steps to Reproduce
1. Call CreateWorkflow(name=<N>, engine="WDL", definitionZip=..., storageType="DYNAMIC", storageCapacity=1200) and observe it is refused (ValidationException) - no workflow named <N> exists.
2. Call ListWorkflows(name=<N>) (or paginate it with get_paginator("list_workflows").paginate(name=<N>)). The 200 body has no "items" key and an SDK read of page["items"] raises KeyError: 'items'. Expected: 200 with "items": [].
3. Create a workflow named <N> and repeat the same listing: "items" is now present with the one entry, confirming only the empty/filtered-out page diverges.
4. Re-replay check omics.create-workflow-storage-capacity-refused-for-dynamic-only to confirm the fix.
