Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudextensions.list-extensions-items-agree-with-get-extension-and-version-history cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|ListExtensionVersions|NotImplemented
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 8e17d3fe758235348f03ef93cbf92fb1965da516

# Implement cloudextensions ListExtensionVersions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8e17d3fe758235348f03ef93cbf92fb1965da516`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListExtensionVersions

## Description
`ListExtensionVersions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cloudextensions-controlplane/src/ops/list_extension_versions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListExtensionVersions` call, so each one unblocks only when `ListExtensionVersions` works: `cloudextensions.list-extensions-items-agree-with-get-extension-and-version-history`, `cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cloudextensions-controlplane/src/ops/list_extension_versions.rs`. Replaying the corpus, the emulator refused the `ListExtensionVersions` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListExtensionVersions operation: operation ListExtensionVersions is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the cloudextensions emulator
Call ListExtensionVersions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
