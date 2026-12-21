Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-template-list-pages-and-filter
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-template-list-pages-and-filter
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|DeleteWorkloadIdentityProvider|4xx->2xx|$.ErrorResponse
Issue-Key: iam|DeleteWorkloadIdentityProvider|4xx->2xx|status
Issue-Key: iam|DeleteWorkloadIdentityProvider|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# iam DeleteWorkloadIdentityProvider deletes a provider a workload identity template still references

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteWorkloadIdentityProvider

## Description
Two net-new causes, the second a direct consequence of the first; both must be closed.

Cause 1 of 2: DeleteWorkloadIdentityProvider does not refuse the delete of a provider that still has subordinate workload identity templates — it succeeds with 200 where AWS refuses with 409 DeleteConflict.
AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json) — DeleteWorkloadIdentityProvider declares DeleteConflictException (errorKind client, httpError 409, awsQueryError code DeleteConflict/409), documented as 'The request was rejected because it attempted to delete a resource that has attached subordinate entities. The error message describes these entities.' A workload identity template created under a provider is such a subordinate entity, so IAM refuses the provider delete until the templates are deleted first. The recorded refusal is HTTP 409 with Error.Type 'Sender', Error.Code 'DeleteConflict' and the fixed Message 'Cannot delete entity, must delete the resources that reference it first.' — the whole sentence is fixed text for this error class with no value interpolated from the request.
Emulator: the delete answers 200 with a normal DeleteWorkloadIdentityProviderResponse and no ErrorResponse at all — the referential check is simply absent, so the provider is destroyed out from under its templates.
Why: this is a destructive-safety guarantee, not a cosmetic one. A client (or an IaC teardown) that relies on IAM refusing to orphan subordinate entities deletes the provider and silently leaves its templates dangling; nothing surfaces the mistake, and the templates' identities can no longer be resolved. Clients that catch DeleteConflict to drive a delete-children-then-retry loop never take that branch.
Fix: the DeleteWorkloadIdentityProvider handler in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ together with the provider/template relationship in that crate's state — before deleting, look up the templates that reference the provider and, if any exist, return DeleteConflictException (409, Type Sender, Code DeleteConflict) with AWS's fixed sentence.
Traces: iam-workload-identity-template-list-pages-and-filter#task#9 (verdict mismatch, expected 409, got 200).

Cause 2 of 2: the fixture's teardown delete of that same provider then 404s, because the delete that should have been refused already removed it.
AWS: Smithy DeleteWorkloadIdentityProvider returns 200 with an optional DeletionTaskId when the provider exists; against AWS the provider is still present at teardown (the earlier delete having been refused with DeleteConflict), so the teardown delete succeeds with 200. NoSuchEntityException (404) is reserved for a provider that genuinely does not exist.
Emulator: status 404 — the provider is gone, so the teardown delete reports NoSuchEntity. The state divergence from Cause 1 is observable one step later as a wrong status on a different step, which is why it clusters separately.
Why: any ordered teardown or cleanup sequence built on AWS's refusal semantics breaks: steps that should succeed report not-found, and a harness that treats 404 at teardown as a failure aborts the run.
Fix: fixing Cause 1 (enforcing the DeleteConflict refusal) restores the state this step depends on; no separate change is expected, but this step must be re-replayed to confirm it.
Traces: iam-workload-identity-template-list-pages-and-filter#teardown#15 (verdict mismatch, expected 200, got 404).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 375 fixtures replayed, 3019 steps, 2737 passed, 242 mismatched, score 90.7%, 37 divergence clusters. Both clusters are reported with stub_path empty and owned_by empty.

Cause 1 — fixture iam-workload-identity-template-list-pages-and-filter, step task#9, service iam, operation DeleteWorkloadIdentityProvider, expected status 409, actual status 200:
  status: expected 409, got 200
  $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'DeleteConflict', 'Message': 'Cannot delete entity, must delete the resources that reference it first.'}, 'RequestId': '<shaped-not-asserted>'}, got None)
  Requirement: HTTP 409, Error.Type 'Sender', Error.Code 'DeleteConflict', and the fixed message 'Cannot delete entity, must delete the resources that reference it first.' (no variable part; RequestId is per-run).

Cause 2 — same fixture, step teardown#15, service iam, operation DeleteWorkloadIdentityProvider, expected status 200, actual status 404:
  status: expected 200, got 404
  (the provider should still exist at teardown because the task#9 delete should have been refused.)

Model grounding: smithy_query query=operation for DeleteWorkloadIdentityProvider and query=shape for DeleteConflictException on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture iam-workload-identity-template-list-pages-and-filter up to step task#9 — create a workload identity provider, create one or more workload identity templates under it, then iam.delete_workload_identity_provider(WorkloadIdentityProviderArn=<the provider's arn>) while the templates still exist. The emulator answers 200; AWS answers 409 DeleteConflict with 'Cannot delete entity, must delete the resources that reference it first.'
4. Cause 2: continue the same fixture to step teardown#15 — delete the same provider again as part of teardown. The emulator answers 404 because task#9 already removed it; against AWS the provider is still there and the delete answers 200.
