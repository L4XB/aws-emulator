Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Commit: b03be0c8acebc54b0dbb0db25597150e4346a746

# CreateWorkspaces per-item failure names the directory as unresolved where AWS names the bundle

> _Note: this issue was identified against the code base at commit `b03be0c8acebc54b0dbb0db25597150e4346a746`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: a CreateWorkspaces batch element that cannot be satisfied is reported in FailedRequests with the WRONG resource named in ErrorCode/ErrorMessage — the emulator blames the directory where AWS blames the bundle.

AWS: Smithy (com.amazonaws.workspaces#CreateWorkspaces) — input Workspaces (WorkspaceRequestList, @length 1..25, required); output FailedRequests (FailedCreateWorkspaceRequests) whose member FailedCreateWorkspaceRequest carries WorkspaceRequest, ErrorCode (ErrorType) "The error code that is returned if the WorkSpace cannot be created" and ErrorMessage (Description). The operation models only InvalidParameterValuesException and ResourceLimitExceededException, so an unresolvable per-element resource is NOT an HTTP error: the call is 200 and the element is reported in FailedRequests. The model does not enumerate the ErrorType token set or the precedence between WorkspaceRequest$DirectoryId and WorkspaceRequest$BundleId, so for the token and the sentence this is recorded behavior only: for the element at FailedRequests index 1 AWS answers 200 with ErrorCode "ResourceNotFound.Bundle" and ErrorMessage "The specified bundle could not be found in the specified region." That message is entirely FIXED text for this error class — it interpolates nothing from the request or from state (no bundle id, no region literal), so it must be reproduced verbatim; the only request-derived part of the entry is the echoed WorkspaceRequest beside it. The sibling entry at index 0 in the same response matched, so the recording pins the per-element shape and only the resource attribution differs.

Emulator: the same step answers 200 but reports, for that element, ErrorCode "ResourceNotFound.Directory" and ErrorMessage "The specified directory could not be found in the specified region." — i.e. the directory error class instead of the bundle one, with that class's own fixed sentence.

Hypothesis: the per-element judgement resolves DirectoryId strictly BEFORE BundleId and returns on the first miss, so whenever an element's directory does not resolve the bundle is never consulted and the entry is attributed to the directory — which is the precedence the handler's own documentation asserts AWS uses. The recording shows AWS attributing the same element to the bundle, so either the attribution order is inverted for this case or the emulator's directory registry fails to resolve a directory the recorded run treats as registered. Either way the emulator's attribution rule is the defect; the status (200) and the response shape are already correct.

Why: ErrorCode is the only machine-readable field a client has to decide what to repair before retrying the batch. A client told "ResourceNotFound.Directory" will re-register or re-point the directory and resubmit the identical element, which fails again forever, while the actually-missing bundle is never looked at. Automation that routes per-element failures by ErrorCode (retry vs. surface-to-user, directory remediation vs. bundle remediation) takes the wrong branch, and any assertion on the fixed sentence fails too.

Fix: the per-item resource attribution in CreateWorkspaces' state transition — the resolution order and first-miss return that pick which ErrorType/message pair a refused element carries — not the operation handler's response assembly, which already emits 200 with FailedRequests in submission order.

Traces: workspaces-create-workspaces-batch-start-stop-reboot#task#3 ($.FailedRequests[1].ErrorCode, $.FailedRequests[1].ErrorMessage).

Note: the other open workspaces wire issue, 20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md (DescribeWorkspaceBundles NextToken), is a different operation and does not cover this.

## Evidence
Fixture workspaces-create-workspaces-batch-start-stop-reboot, step task#3, operation CreateWorkspaces (service workspaces). Expected status 200, actual status 200 — the divergence is in the body:

  $.FailedRequests[1].ErrorCode
    expected: "ResourceNotFound.Bundle"
    actual:   "ResourceNotFound.Directory"

  $.FailedRequests[1].ErrorMessage
    expected: "The specified bundle could not be found in the specified region."
    actual:   "The specified directory could not be found in the specified region."

Message anatomy: both sentences are 100% fixed text for their error class; neither carries a request- or state-derived value, so no per-run substitution explains the difference. $.FailedRequests[0] and the surrounding members (including the echoed WorkspaceRequest) matched, so only the resource attribution for element 1 diverges.

Code: services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs:178-211 pushes the (error_code, error_message) pair returned by state.create_workspace verbatim; services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:1851-1856 returns ERROR_CODE_DIRECTORY_NOT_FOUND / MESSAGE_DIRECTORY_NOT_FOUND and only then, at :1864-1869, considers ERROR_CODE_BUNDLE_NOT_FOUND / MESSAGE_BUNDLE_NOT_FOUND — the doc comment at :1821-1827 states this directory-first precedence is "what AWS answers for an element where neither resolves", which the recording contradicts.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture workspaces-create-workspaces-batch-start-stop-reboot and stop at step task#3 (CreateWorkspaces), the batch whose elements include one that cannot be satisfied.
3. Read the 200 response body and compare $.FailedRequests[1].ErrorCode and $.FailedRequests[1].ErrorMessage against the recording.
4. Observe ErrorCode "ResourceNotFound.Directory" / "The specified directory could not be found in the specified region." where the recording has "ResourceNotFound.Bundle" / "The specified bundle could not be found in the specified region."; $.FailedRequests[0] matches, so the per-element attribution rule is what differs.
