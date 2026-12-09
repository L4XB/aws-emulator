Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: inspector2.get-sbom-export-report-id-not-lowercase-uuid-rejected
Issue-Shape-Id: com.amazonaws.inspector2#Inspector2
Issue-Key: inspector2.get-sbom-export-report-id-not-lowercase-uuid-rejected|run#5|AssertionError|assert got == ("ResourceNotFoundException", _UNKNOWN_REPORT), (
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# Implement inspector2 GetSbomExport: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSbomExport

## Description
`GetSbomExport` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-inspector2-inspector2/src/ops/get_sbom_export.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetSbomExport` call, so each one unblocks only when `GetSbomExport` works: `inspector2.get-sbom-export-report-id-not-lowercase-uuid-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-inspector2-inspector2/src/ops/get_sbom_export.rs`. Replaying the corpus, the emulator refused the `GetSbomExport` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_inspector2_get_sbom_export_report_id_not_lowercase_uuid_rejected.py", line 46, in run
    assert got == ("ResourceNotFoundException", _UNKNOWN_REPORT), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: an unknown lowercase report id answered ('NotImplemented', 'operation GetSbomExport is scaffolded but not implemented in this emulator'), expected ('ResourceNotFoundException', 'No sbom record was found with that ID in this account')

## Steps to Reproduce
Boot the inspector2 emulator
Call GetSbomExport and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
