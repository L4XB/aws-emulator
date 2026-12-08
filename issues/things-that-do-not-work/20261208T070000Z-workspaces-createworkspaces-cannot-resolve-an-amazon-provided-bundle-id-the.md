Issue-Source: fixer-filed-followup
Issue-Trace: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService

# CreateWorkspaces cannot resolve an Amazon-provided BundleId, because the store seeds a catalog of ids it mints itself

## Operation
CreateWorkspaces

## Description
Filed by the fixer of `20261208T061846Z-workspaces-createworkspaces-reports-the-unresolvable-directory-instead-of-the.md`, which fixed the per-element resolution order (the resource an element would be built FROM is resolved before the container it would live in, so an element whose `BundleId` resolves to nothing is reported as `ResourceNotFound.Bundle` whatever its `DirectoryId` resolves to). This is the remaining, separate cause of the same step.

A `CreateWorkspaces` element names a `BundleId`; the model documents it as "the identifier of the bundle for the WorkSpace. You can use DescribeWorkspaceBundles to list the available bundles", which for the Amazon-provided catalog are bundles AWS publishes in the account's Region. This emulator seeds that catalog with ids it derives itself, one per `Compute` enum value (`seed_amazon_bundle_catalog` in `services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs`), so a client that names an Amazon-provided bundle id as AWS spells it resolves nothing: the element is refused with `ResourceNotFound.Bundle` where AWS creates the WorkSpace, or — when the element's directory is also unregistered — is attributed to the bundle where AWS attributes it to the directory.

The recorded step `workspaces-create-workspaces-batch-start-stop-reboot#task#3` shows the second form: its `FailedRequests[0]` element names an unregistered directory and a bundle AWS resolved, so AWS answers `ResourceNotFound.Directory`, while the emulator resolves neither and answers `ResourceNotFound.Bundle`.

Why this is not simply "seed the recorded id": the opaque ids AWS mints for its own per-Region catalog follow no rule this emulator can reproduce, and writing one run's recorded bundle id into the seed would fit that instance rather than implement a rule. A fix therefore needs a principled way for the catalog a create resolves against to cover the bundles a client can legitimately name — for example a published catalog whose membership and id form come from a documented source, applied consistently to `DescribeWorkspaceBundles`, `CreateWorkspaces` and `MigrateWorkspace`.

## Evidence
Replay of fixture `workspaces-create-workspaces-batch-start-stop-reboot`, step `task#3`, operation `CreateWorkspaces`, expected status 200 / actual status 200:
  $.FailedRequests[0].ErrorCode: expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle'
  $.FailedRequests[0].ErrorMessage: expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.'
Both sentences are fixed text for their error class and interpolate nothing from the request or from state; the element's own identifiers travel in the echoed `$.FailedRequests[0].WorkspaceRequest`, which matches. `$.FailedRequests[1]` and `$.PendingRequests` match.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Call `DescribeWorkspaceBundles` with `Owner: AMAZON` and observe the catalog ids the store seeds.
3. Call `CreateWorkspaces` with an element naming any other `BundleId` inside the model's `^wsb-[0-9a-z]{8,63}$` — including an Amazon-provided id AWS serves in the Region — and observe the 200 whose `FailedRequests` entry reports `ResourceNotFound.Bundle`.
4. Replay fixture `workspaces-create-workspaces-batch-start-stop-reboot`, step `task#3`, and read `$.FailedRequests[0]`.
