Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns|run#41|AssertionError|assert got == malformed, f"{op} on a pattern-fitting ARN AWS never issued answered {got!r}"
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 1e70392e0f97ef1e9f344149e4208bde8c8469fe

# Implement backup-external StartResourceProviderSync: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1e70392e0f97ef1e9f344149e4208bde8c8469fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceProviderSync

## Description
`StartResourceProviderSync` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-backupexternal-backupexternal/src/ops/start_resource_provider_sync.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StartResourceProviderSync` call, so each one unblocks only when `StartResourceProviderSync` works: `backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-backupexternal-backupexternal/src/ops/start_resource_provider_sync.rs`. Replaying the corpus, the emulator refused the `StartResourceProviderSync` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_backup_external_pending_appliance_refuses_unknown_nodes_and_unissued_provider_arns.py", line 262, in run
    assert got == malformed, f"{op} on a pattern-fitting ARN AWS never issued answered {got!r}"
           ^^^^^^^^^^^^^^^^
AssertionError: StartResourceProviderSync on a pattern-fitting ARN AWS never issued answered (501, 'NotImplemented', 'operation StartResourceProviderSync is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the backup-external emulator
Call StartResourceProviderSync and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
