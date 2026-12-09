Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.create-segment-snapshot-rejects-a-role-that-does-not-trust-the-service customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.create-segment-snapshot-rejects-a-role-that-does-not-trust-the-service|run#24|AssertionError|assert got == _REFUSAL, f"a role trusting only another service gave {got!r}, expected {_REFUSAL!r}"
Issue-Key: customer-profiles|CreateSegmentSnapshot|NotImplemented
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# Implement customer-profiles CreateSegmentSnapshot: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSegmentSnapshot

## Description
`CreateSegmentSnapshot` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/create_segment_snapshot.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `CreateSegmentSnapshot` call, so each one unblocks only when `CreateSegmentSnapshot` works: `customer-profiles.create-segment-snapshot-rejects-a-role-that-does-not-trust-the-service`, `customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/create_segment_snapshot.rs`. Replaying the corpus, the emulator refused the `CreateSegmentSnapshot` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_customer_profiles_create_segment_snapshot_rejects_a_role_that_does_not_trust_the_service.py", line 124, in run
    assert got == _REFUSAL, f"a role trusting only another service gave {got!r}, expected {_REFUSAL!r}"
           ^^^^^^^^^^^^^^^
AssertionError: a role trusting only another service gave ('NotImplemented', 'operation CreateSegmentSnapshot is scaffolded but not implemented in this emulator'), expected ('BadRequestException', 'Failed to assume the provided role')

## Steps to Reproduce
Boot the customer-profiles emulator
Call CreateSegmentSnapshot and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
