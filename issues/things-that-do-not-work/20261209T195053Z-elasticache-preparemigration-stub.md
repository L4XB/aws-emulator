Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.prepare-migration-dual-stack-target-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.prepare-migration-dual-stack-target-rejected|run#22|AssertionError|assert refused == (
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# Implement elasticache PrepareMigration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PrepareMigration

## Description
`PrepareMigration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/prepare_migration.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `PrepareMigration` call, so each one unblocks only when `PrepareMigration` works: `elasticache.prepare-migration-dual-stack-target-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/prepare_migration.rs`. Replaying the corpus, the emulator refused the `PrepareMigration` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_elasticache_prepare_migration_dual_stack_target_rejected.py", line 188, in run
    assert refused == (
           ^^^^^^^^^^^^
AssertionError: PrepareMigration on a dual-stack target answered ('NotImplemented', 'operation PrepareMigration is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the elasticache emulator
Call PrepareMigration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
