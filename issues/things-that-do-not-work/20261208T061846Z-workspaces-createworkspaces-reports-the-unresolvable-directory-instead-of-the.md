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
Issue-Commit: 385a7f107c41511ac90e6de26b3c561dae0ee6ab

# CreateWorkspaces reports the unresolvable directory instead of the unresolvable bundle for a failed batch element

> _Note: this issue was identified against the code base at commit `385a7f107c41511ac90e6de26b3c561dae0ee6ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: the per-item resource-resolution precedence inside CreateWorkspaces' FailedRequests is inverted, so a batch element that resolves neither of the resources it names is reported against the wrong one.

AWS: recorded behavior only for the precedence. Smithy (services/service-com-amazonaws-workspaces-workspacesservice/smithy-model): CreateWorkspaces returns 200 with FailedRequests (FailedCreateWorkspaceRequests); FailedCreateWorkspaceRequest$ErrorCode targets ErrorType ("The error code that is returned if the WorkSpace cannot be created") and ErrorMessage targets Description -- ErrorType is a free-form string with NO enum, so the model fixes neither the code vocabulary nor which resource wins when an element names more than one unresolvable resource. WorkspaceRequest requires DirectoryId, UserName and BundleId. The recorded AWS response for a batch element whose BundleId names no bundle available to the account reports that element as ErrorCode 'ResourceNotFound.Bundle' with ErrorMessage 'The specified bundle could not be found in the specified region.' -- the whole sentence is FIXED text for this error class, it interpolates nothing from the request or from state (the offending BundleId is carried in the echoed FailedRequests[n].WorkspaceRequest, not in the message). The sibling class is spelled the same way: 'ResourceNotFound.Directory' with the fixed sentence 'The specified directory could not be found in the specified region.' The response stays 200 either way; the operation models only InvalidParameterValuesException (400) and ResourceLimitExceededException (400), neither of which applies to a per-item miss.

Emulator: for the same element it answers 200 with FailedRequests[1].ErrorCode 'ResourceNotFound.Directory' and FailedRequests[1].ErrorMessage 'The specified directory could not be found in the specified region.' -- the directory class instead of the bundle class. Everything else about the step matches (status 200, PendingRequests, FailedRequests[0], and the echoed WorkspaceRequest of the failing element), so only the classification of this element diverges.

Hypothesis: the handler delegates per-item judgement to the state store's create_workspace, which tests the directory registry BEFORE the bundle store and returns on the first miss, deliberately reporting the directory 'whatever its BundleId resolves to'. For the recorded element -- which resolves neither the directory nor the bundle -- AWS reports the BUNDLE, so that documented precedence is backwards: the resource the element is built FROM is reported ahead of the container it is created IN.

Why: a client reads FailedRequests[n].ErrorCode to decide what to repair before resubmitting that element. Told 'ResourceNotFound.Directory' it re-resolves or re-registers the directory and resubmits the same unavailable BundleId, so the retry fails identically and never converges; automation that branches on the dotted ErrorCode vocabulary (ResourceNotFound.Bundle vs ResourceNotFound.Directory) routes the failure to the wrong remediation, and anything surfacing ErrorMessage shows an operator a cause that is not the cause.

Fix: the per-element resource-resolution order in the CreateWorkspaces per-item validation that lives in the service's state store (the create_workspace judgement shared by the batch operations), not in the serializer -- the code/message constants themselves are already both present and correctly spelled. Swap the precedence so an element whose BundleId resolves to nothing is reported as ResourceNotFound.Bundle with the bundle sentence even when its DirectoryId also resolves to nothing, and keep ResourceNotFound.Directory for an element whose bundle resolves and whose directory does not.

Traces: fixture workspaces-create-workspaces-batch-start-stop-reboot step task#3 (CreateWorkspaces), divergence key service=workspaces|CreateWorkspaces|status=200->200|keys=$.FailedRequests[1].ErrorCode,$.FailedRequests[1].ErrorMessage. Component: services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs handle() -> state.create_workspace(), implemented in services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1851-1869 (directory check at 1851, bundle check at 1864), with the constants ERROR_CODE_DIRECTORY_NOT_FOUND / ERROR_CODE_BUNDLE_NOT_FOUND at lines 203-205 and the precedence asserted in the doc comment at lines 1821-1827. No existing open workspaces issue covers this: the only other open workspaces replay finding, '20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md', is about DescribeWorkspaceBundles pagination tokens.

## Evidence
Replay of fixture workspaces-create-workspaces-batch-start-stop-reboot, step task#3, operation CreateWorkspaces.
Expected status 200, actual status 200 (status agrees).
Body divergence, verdict=mismatch:
  $.FailedRequests[1].ErrorCode: expected 'ResourceNotFound.Bundle', got 'ResourceNotFound.Directory'
  $.FailedRequests[1].ErrorMessage: expected 'The specified bundle could not be found in the specified region.', got 'The specified directory could not be found in the specified region.'
Fixed vs variable parts of the message: both sentences are entirely FIXED text belonging to their error class; neither interpolates any request value or state value, so no per-run value is being asserted here. The failing identifier travels in the echoed $.FailedRequests[1].WorkspaceRequest, which matched.
The rest of the response matched, including $.PendingRequests and $.FailedRequests[0], so the emulator's batch handling and echo are right and only this element's classification is wrong.
Emulator source showing the inverted order: state.rs:1851 tests self.directories.contains_key(&request.directory_id) and returns ERROR_CODE_DIRECTORY_NOT_FOUND; only if that passes does state.rs:1864 test self.bundle_ids.contains_key(&request.bundle_id) and return ERROR_CODE_BUNDLE_NOT_FOUND.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay wire fixture 'workspaces-create-workspaces-batch-start-stop-reboot' against it and stop at step 'task#3'.
3. That step calls CreateWorkspaces with a batch in which one element names a BundleId that is not in the account's available bundles (and whose DirectoryId is likewise not registered).
4. Read the 200 response body at $.FailedRequests[1].
5. Observed: ErrorCode 'ResourceNotFound.Directory' / ErrorMessage 'The specified directory could not be found in the specified region.'
6. Expected (recorded AWS): ErrorCode 'ResourceNotFound.Bundle' / ErrorMessage 'The specified bundle could not be found in the specified region.'
7. Generalized check: submit a CreateWorkspaces batch element whose DirectoryId and BundleId both resolve to nothing -- AWS reports the bundle, the emulator reports the directory. An element whose directory resolves and whose bundle does not is reported as ResourceNotFound.Bundle by both and is NOT affected.
