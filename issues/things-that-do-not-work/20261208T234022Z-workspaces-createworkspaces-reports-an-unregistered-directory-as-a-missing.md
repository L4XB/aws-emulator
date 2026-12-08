Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-and-migrate-workspace-to-new-bundle
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-and-migrate-workspace-to-new-bundle workspaces-create-and-rebuild-workspace workspaces-create-and-restore-workspace workspaces-create-primary-and-standby-workspace-dr workspaces-create-workspaces-batch-start-stop-reboot workspaces-operate-on-terminated-workspace-errors
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Commit: e5ef8e8ff4f753906895e1420b0a83b3c53c2d19

# CreateWorkspaces reports an unregistered directory as a missing bundle: ResourceNotFound.Bundle where AWS answers ResourceNotFound.Directory

> _Note: this issue was identified against the code base at commit `e5ef8e8ff4f753906895e1420b0a83b3c53c2d19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
One net-new root cause, affecting 6 replayed CreateWorkspaces steps across 6 fixtures (one divergence cluster).

Cause 1 of 1: the per-element FailedRequests entry CreateWorkspaces returns for a request whose referenced resources do not resolve names the WRONG resource kind. The emulator resolves BundleId before DirectoryId, so an element whose directory is not registered with WorkSpaces is reported as a missing BUNDLE; AWS reports the missing DIRECTORY.

AWS: Smithy (services/service-com-amazonaws-workspaces-workspacesservice/smithy-model/com-amazonaws-workspaces-workspacesservice.json) models CreateWorkspaces with input Workspaces -> WorkspaceRequestList (@required, @length 1..25) and output FailedRequests -> FailedCreateWorkspaceRequests / PendingRequests -> WorkspaceList; FailedCreateWorkspaceRequest = {WorkspaceRequest, ErrorCode -> ErrorType, ErrorMessage -> Description}. ErrorType is an open string, so the per-item code vocabulary is NOT enumerated in the model and the concrete codes are recorded behavior only. WorkspaceRequest requires DirectoryId (@pattern ^((d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$))$, documented as "the identifier of the Directory Service directory for the WorkSpace") and BundleId (@pattern ^wsb-[0-9a-z]{8,63}$). Modelled errors are only InvalidParameterValuesException and ResourceLimitExceededException (both 400): a missing referenced resource is NOT a top-level error, it is a per-element entry inside a 200. Recorded behavior: AWS resolves the containing DIRECTORY first and reports it when it does not resolve — the entry carries ErrorCode 'ResourceNotFound.Directory' and ErrorMessage 'The specified directory could not be found in the specified region.' — and reports ErrorCode 'ResourceNotFound.Bundle' with ErrorMessage 'The specified bundle could not be found in the specified region.' only for an element whose directory DID resolve and whose bundle did not. Both messages are ENTIRELY FIXED TEXT for their error class: neither interpolates any value from the request or from state (no directory id, no bundle id, no region name appears in them), so the requirement is the sentence verbatim, with the code as the machine-readable half. The requirement being filed is the general precedence rule plus those two fixed sentences — not any recorded identifier, which is a per-run AWS-generated value.

Emulator: the same 6 steps answer 200 (status matches) but the first FailedRequests entry carries the bundle pair instead of the directory pair. Replay reports, on fixture workspaces-create-and-migrate-workspace-to-new-bundle step setup#3: "$.FailedRequests[0].ErrorCode: value_mismatch (expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle')" and "$.FailedRequests[0].ErrorMessage: value_mismatch (expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.')". The emulator's wording for each class matches AWS's; what is wrong is WHICH class it selects. The order is explicit in the code: state.rs tests self.bundle_ids first and returns ERROR_CODE_BUNDLE_NOT_FOUND, and only an element whose bundle resolved is then judged against self.directories for ERROR_CODE_DIRECTORY_NOT_FOUND (see Traces for lines). Hypothesis: for these elements NEITHER reference is held by the emulator's store, so the declaration order alone decides the answer; AWS distinguishes the two classes because the directory in the one recorded bundle-failure element really did exist, so matching AWS needs the directory tested first AND the referenced directory/bundle to be resolvable from state rather than universally absent.

Why: ErrorCode is the only machine-readable signal a batch caller has for which member of the submitted element to correct, and the two codes point at two different remediations. A client told 'ResourceNotFound.Bundle' re-picks a bundle from DescribeWorkspaceBundles (or aborts the batch as a catalog problem) and resubmits with a healthy BundleId, which fails identically forever, while the real fault — a DirectoryId that is not registered with WorkSpaces, fixed by RegisterWorkspaceDirectory — is never surfaced. Error-driven automation and recorded-response comparisons both branch on this code, so the misattribution is silent: HTTP 200, correct entry position, correct echo, wrong diagnosis.

Fix: the per-element reference resolution in the workspaces service crate's state layer — the create_workspace transition that CreateWorkspaces' handler calls. Resolve DirectoryId BEFORE BundleId so an element whose directory is not registered is reported as ResourceNotFound.Directory whatever its bundle resolves to, and report ResourceNotFound.Bundle only for an element whose directory resolved and whose bundle did not; keep each class's fixed message paired with its code. Note that this flips an ordering a previously RESOLVED issue chose deliberately (see below), so the fix must also make the referenced directory and bundle actually resolvable from this service's state for these fixtures, instead of trading one class of recordings for the other.

Related issues, none of which covers this: 20261029T185818Z-workspaces-createworkspaces-failedrequests-entries-diverge-request-echo-drops-workspaceproperties.md is RESOLVED (its Cause 1, the dropped WorkspaceProperties.RecycleMode echo, is fixed and no longer diverges) and it explicitly DECLINED the error-code cause, choosing bundle-before-directory on the strength of a single recording. That choice is what this divergence now reports: 6 recorded steps disagree with it where 1 agreed, and a resolved issue cannot own an open failure. The open issue 20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md owns the only other workspaces divergence in this replay (DescribeWorkspaceBundles NextToken) and says nothing about per-element error codes.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200; 83 steps, 52 passed, 31 mismatched, 2 divergence clusters).

Cluster: service=workspaces | CreateWorkspaces | status=200->200 | keys=$.FailedRequests[0].ErrorCode,$.FailedRequests[0].ErrorMessage
Representative: fixture workspaces-create-and-migrate-workspace-to-new-bundle, step setup#3
  expected_status 200, actual_status 200
  detail:
    $.FailedRequests[0].ErrorCode: value_mismatch (expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle')
    $.FailedRequests[0].ErrorMessage: value_mismatch (expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.')

Same cluster, 6 affected steps in total:
  workspaces-create-and-migrate-workspace-to-new-bundle#setup#3
  workspaces-create-and-rebuild-workspace#task#3
  workspaces-create-and-restore-workspace#setup#3
  workspaces-create-primary-and-standby-workspace-dr#setup#3
  workspaces-create-workspaces-batch-start-stop-reboot#task#3
  workspaces-operate-on-terminated-workspace-errors#setup#3

Expected (recorded AWS), per error class — fixed text, no interpolated values:
  ErrorCode 'ResourceNotFound.Directory' + ErrorMessage 'The specified directory could not be found in the specified region.' when the element's DirectoryId is not registered with WorkSpaces.
  ErrorCode 'ResourceNotFound.Bundle'    + ErrorMessage 'The specified bundle could not be found in the specified region.' only when the directory resolved and the BundleId did not.
  HTTP status 200 in both cases (per-element failure inside the batch; the operation models no missing-resource error).

Actual (emulator): the bundle pair for every element with an unresolvable reference, including all 6 steps above whose recordings carry the directory pair.

Model evidence (smithy_query, services/service-com-amazonaws-workspaces-workspacesservice/smithy-model/com-amazonaws-workspaces-workspacesservice.json):
  CreateWorkspaces: input {Workspaces: WorkspaceRequestList, required, @length 1..25}; output {FailedRequests: FailedCreateWorkspaceRequests, PendingRequests: WorkspaceList}; errors InvalidParameterValuesException (400), ResourceLimitExceededException (400).
  FailedCreateWorkspaceRequest: {WorkspaceRequest, ErrorCode: ErrorType, ErrorMessage: Description}; ErrorType is a bare string (no enum), so the dotted per-item codes are recorded behavior only.
  WorkspaceRequest: DirectoryId required (@pattern ^((d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$))$), UserName required, BundleId required (@pattern ^wsb-[0-9a-z]{8,63}$).

Code evidence (ordering, for the fixer's convenience):
  services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs:178-211 — per-element loop calling state.create_workspace(request) and mapping Err((error_code, error_message)) into a FailedRequests entry.
  services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:1856-1861 — bundle_ids checked FIRST, returns ERROR_CODE_BUNDLE_NOT_FOUND / MESSAGE_BUNDLE_NOT_FOUND.
  services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:1869-1874 — directories checked only afterwards, returns ERROR_CODE_DIRECTORY_NOT_FOUND / MESSAGE_DIRECTORY_NOT_FOUND.
  services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:203-205 — the two code constants.

## Steps to Reproduce
1. git_clone() the repo, build and boot the emulator; confirm /__admin/health answers 200.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Representative step: fixture workspaces-create-and-migrate-workspace-to-new-bundle, step setup#3 — a CreateWorkspaces batch whose element names a DirectoryId that is not registered with WorkSpaces.
4. Read the 200 response body's FailedRequests[0]: the emulator returns ErrorCode 'ResourceNotFound.Bundle' with ErrorMessage 'The specified bundle could not be found in the specified region.', where the recording returns ErrorCode 'ResourceNotFound.Directory' with ErrorMessage 'The specified directory could not be found in the specified region.'. HTTP status is 200 on both sides and the echoed WorkspaceRequest matches.
5. The same mismatch reproduces identically on workspaces-create-and-rebuild-workspace#task#3, workspaces-create-and-restore-workspace#setup#3, workspaces-create-primary-and-standby-workspace-dr#setup#3, workspaces-create-workspaces-batch-start-stop-reboot#task#3 and workspaces-operate-on-terminated-workspace-errors#setup#3.
6. Regression guard for the fix: an element whose DirectoryId IS registered but whose BundleId names no stored bundle must still answer ErrorCode 'ResourceNotFound.Bundle' / 'The specified bundle could not be found in the specified region.' — do not simply invert the two checks and break that case; make both references resolvable from state and apply directory-first precedence.
