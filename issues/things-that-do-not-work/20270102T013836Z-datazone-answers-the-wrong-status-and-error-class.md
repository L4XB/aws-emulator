Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-data-source-without-environment-or-connection-rejected
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-data-source-without-environment-or-connection-rejected datazone-update-designation-edits-user-created-designation
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListDataSourceRuns|2xx->4xx|$.items
Issue-Key: datazone|ListDataSourceRuns|2xx->4xx|status
Issue-Key: datazone|ListDataSourceRunActivities|2xx->4xx|$.items
Issue-Key: datazone|ListDataSourceRunActivities|2xx->4xx|status
Issue-Key: datazone|DeleteDesignation|4xx->4xx|$.message
Issue-Key: datazone|DeleteDesignation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|DeleteDesignation|4xx->4xx|status
Issue-Key: datazone|UpdateDesignation|4xx->4xx|$.message
Issue-Key: datazone|UpdateDesignation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|UpdateDesignation|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 1dd0424b040370acb01f7ae7f3639e24d14389c1

# datazone answers the wrong status and error class: empty-page run listings 404 and designation refusals misclassified

> _Note: this issue was identified against the code base at commit `1dd0424b040370acb01f7ae7f3639e24d14389c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataSourceRuns

## Description
Four net-new wire divergences in the datazone emulator, all of them the handler choosing the wrong HTTP status and error class for a condition AWS answers differently. This issue bundles 4 causes; each must be closed before submitting.

Cause 1 of 4: ListDataSourceRuns answers 404 ResourceNotFoundException instead of a 200 empty page.
AWS: Smithy: ListDataSourceRuns http {method GET, uri /v2/domains/{domainIdentifier}/data-sources/{dataSourceIdentifier}/runs}, success 200, output member items (DataSourceRunSummaries) @required. The model documents ResourceNotFoundException only as an available error and does not say the data-source identifier is resolved before the listing; recorded behavior only: in this fixture the data source carries no runs and AWS answers HTTP 200 with items: []. The requirement is the status and the presence of the required empty items list.
Emulator: answers HTTP 404 with ResourceNotFoundException; $.items is absent entirely. The handler resolves the data source first (services/service-com-amazonaws-datazone-datazone/src/ops/list_data_source_runs.rs lines 246-261: live_domain(...) then domain.data_sources.contains_key(...) -> ResourceNotFoundException with data_source_not_found_message) and only then reads the runs, so a listing that should be an empty page becomes a miss.
Why: a client paginating a data source's runs gets a thrown ResourceNotFoundException instead of an empty result set, so "this data source has no runs yet" is indistinguishable from "this data source is gone" — polling loops and SDK paginators abort instead of completing with zero items.
Fix: the ListDataSourceRuns handler's pre-listing existence check (the contains_key refusal above) — the listing must answer the empty page AWS answers for this case rather than converting it to a miss.
Traces: datazone-data-source-without-environment-or-connection-rejected#task#7.

Cause 2 of 4: ListDataSourceRunActivities answers 404 ResourceNotFoundException instead of a 200 empty page.
AWS: Smithy: ListDataSourceRunActivities http {method GET, uri /v2/domains/{domainIdentifier}/data-source-runs/{identifier}/activities}, success 200, output member items (DataSourceRunActivities) @required. Recorded behavior only: AWS answers HTTP 200 with items: [] for the run addressed by this step.
Emulator: answers HTTP 404 ResourceNotFoundException and omits $.items — the same resolve-then-list ordering as Cause 1, applied to the run id.
Why: identical client impact to Cause 1, one level down: enumerating a run's activities throws instead of reporting that there are none.
Fix: the ListDataSourceRunActivities handler's pre-listing existence check.
Traces: datazone-data-source-without-environment-or-connection-rejected#task#9.

Cause 3 of 4: DeleteDesignation refuses a deletion-protected designation with 409 ConflictException instead of 400 ValidationException, with a different message.
AWS: Smithy: DeleteDesignation, doc "Deletes a user-created designation. Managed designations cannot be deleted. The call fails if the designation has deletionProtection enabled or if any project member still holds it." The recorded refusal is HTTP 400 with message "This designation has deletion protection enabled and cannot be deleted. Disable deletion protection via UpdateDesignation before deleting." — that whole sentence is FIXED text for this error class; it carries no value taken from the request or from state (the designation id appears nowhere in it). ValidationException is modeled at httpError 400.
Emulator: answers HTTP 409 with x-amzn-errortype ConflictException and message "Designation can't be deleted while deletion protection is enabled" (services/service-com-amazonaws-datazone-datazone/src/ops/delete_designation.rs lines 198-205, DESIGNATION_DELETION_PROTECTED_MESSAGE).
Why: a client retries or branches on the error class — a 409 ConflictException reads as a transient state conflict worth retrying, whereas AWS's 400 ValidationException tells the caller the request itself is wrong and names the remedy (clear deletionProtection via UpdateDesignation). Error-code matching in client code therefore takes the wrong branch, and the guidance text AWS returns is lost.
Fix: the DeleteDesignation handler's deletion-protection refusal — error class, status and the fixed message text.
Traces: datazone-update-designation-edits-user-created-designation#task#8.

Cause 4 of 4: UpdateDesignation on a built-in (MANAGED) designation answers 404 ResourceNotFoundException "Designation not found" instead of 400 "Built-in designations cannot be modified".
AWS: Smithy: UpdateDesignation, doc "Updates an existing user-created designation. Managed designations cannot be modified."; DesignationType enum values MANAGED ("System-defined designation that cannot be modified or deleted") and USER_CREATED. The recorded refusal is HTTP 400 with message "Built-in designations cannot be modified" — fixed text for this error class, with no request or state values interpolated. ValidationException is modeled at httpError 400.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "Designation not found". Root cause is in state, not just the handler: services/service-com-amazonaws-datazone-datazone/src/ops/update_designation.rs lines 222-229 refuse any identifier the domain's designations map does not hold, and the comment at lines 262-264 records that the store holds only USER_CREATED designations, so a domain's built-in MANAGED designations simply do not exist and every reference to one is reported as absent.
Why: a caller that legitimately addresses a built-in designation is told it does not exist, so it cannot distinguish "this id is wrong" from "this designation is system-defined and immutable", and any flow that enumerates or references managed designations finds none at all.
Fix: the designation store must seed each domain's built-in MANAGED designations, and the UpdateDesignation handler must refuse a MANAGED designation with the 400 ValidationException and the message above rather than falling through to the not-found path. DeleteDesignation documents the same MANAGED restriction and should be checked alongside it.
Traces: datazone-update-designation-edits-user-created-designation#task#9.

Note: the open issues 20261224T202645Z-datazone-getnotebook-updatenotebook-on-a-notebook-id-the.md and 20261231T180110Z-datazone-startdatasourcerun-accepts-a-run-on-a-disabled.md describe neighbouring status/error-selection defects on other operations; neither covers the four causes above, which reproduce on their own steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (50 fixtures, 818 steps, 718 passed, score 87.8%).

Cause 1 — fixture datazone-data-source-without-environment-or-connection-rejected step task#7, ListDataSourceRuns: status: expected 200, got 404; $.items: missing (expected [], got None).

Cause 2 — same fixture step task#9, ListDataSourceRunActivities: status: expected 200, got 404; $.items: missing (expected [], got None).

Cause 3 — fixture datazone-update-designation-edits-user-created-designation step task#8, DeleteDesignation: status: expected 400, got 409; $.message: value_mismatch (expected 'This designation has deletion protection enabled and cannot be deleted. Disable deletion protection via UpdateDesignation before deleting.', got "Designation can't be deleted while deletion protection is enabled"); $headers.x-amzn-errortype: got 'ConflictException'.

Cause 4 — same fixture step task#9, UpdateDesignation: status: expected 400, got 404; $.message: value_mismatch (expected 'Built-in designations cannot be modified', got 'Designation not found'); $headers.x-amzn-errortype: got 'ResourceNotFoundException'.

Model/source corroboration: smithy_query(query="operation") shows ListDataSourceRuns and ListDataSourceRunActivities with success 200 and a @required items member, and ValidationException modeled at httpError 400 on both designation operations; smithy_query(query="doc", shape="DeleteDesignation"/"UpdateDesignation") states that managed designations cannot be deleted or modified and that a deletionProtection-enabled designation fails to delete.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay datazone-data-source-without-environment-or-connection-rejected through step task#7 — GET /v2/domains/{domainId}/data-sources/{dataSourceId}/runs for a data source with no runs; observe HTTP 404 ResourceNotFoundException instead of 200 {"items": []}.
3. Cause 2: continue the same fixture to task#9 — GET /v2/domains/{domainId}/data-source-runs/{runId}/activities; observe HTTP 404 instead of 200 {"items": []}.
4. Cause 3: replay datazone-update-designation-edits-user-created-designation to task#8 — create a designation with deletionProtection enabled, then DELETE /v2/domains/{domainId}/designations/{id}; observe 409 ConflictException "Designation can't be deleted while deletion protection is enabled" instead of 400 with AWS's deletion-protection message.
5. Cause 4: continue to task#9 — PATCH /v2/domains/{domainId}/designations/{builtInDesignationId} for a built-in MANAGED designation; observe 404 ResourceNotFoundException "Designation not found" instead of 400 "Built-in designations cannot be modified".
