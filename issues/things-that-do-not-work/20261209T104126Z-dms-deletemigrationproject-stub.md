Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.migration-project-delete-refused-while-a-data-migration-uses-it
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.migration-project-delete-refused-while-a-data-migration-uses-it|run#45|AssertionError|assert blocked == expected, (
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Implement dms DeleteMigrationProject: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMigrationProject

## Description
`DeleteMigrationProject` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/delete_migration_project.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DeleteMigrationProject` call, so each one unblocks only when `DeleteMigrationProject` works: `dms.migration-project-delete-refused-while-a-data-migration-uses-it`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/delete_migration_project.rs`. Replaying the corpus, the emulator refused the `DeleteMigrationProject` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_dms_migration_project_delete_refused_while_a_data_migration_uses_it.py", line 444, in run
    assert blocked == expected, (
           ^^^^^^^^^^^^^^^^^^^
AssertionError: deleting a project with a data migration gave ('NotImplemented', 'operation DeleteMigrationProject is scaffolded but not implemented in this emulator'), expected ('InvalidResourceStateFault', "You try to delete a migration project. DMS can't run this operation because the migration project is being used.")

## Steps to Reproduce
Boot the dms emulator
Call DeleteMigrationProject and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
