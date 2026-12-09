Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.approved-glue-migration-commits-the-source-rows s3tables.reviewed-glue-migration-holds-for-review-then-cancels s3tables.approving-a-cancelled-migration-is-rejected s3tables.migration-into-an-existing-table-name-is-rejected
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables.approved-glue-migration-commits-the-source-rows|run#51|KeyError|stats = (done["migrationStats"]["objectsMigrated"], done["migrationStats"]["objectsFailedMigration"],
Issue-Key: s3tables.reviewed-glue-migration-holds-for-review-then-cancels|run#50|KeyError|assert held["planningStats"]["objectsPlanned"] == 1, f"planningStats were {held['planningStats']!r}"
Issue-Key: s3tables.approving-a-cancelled-migration-is-rejected|run#49|AssertionError|assert got == (
Issue-Key: s3tables.migration-into-an-existing-table-name-is-rejected|run#41|AssertionError|assert got == (
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# s3tables table migration: GetTableMigration omits planningStats/migrationStats, and UpdateTableMigration/StartTableMigration refuse with the wrong error class and message (4 causes)

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMigration

## Description
Four distinct root causes in the s3tables table-migration surface (GetTableMigration statistics, and the refusal classification of UpdateTableMigration and StartTableMigration). All four must be closed before this issue is submitted.

Cause 1 of 4: GetTableMigration omits migrationStats on a migration that reached the succeeded state.
AWS: Smithy: s3tables GetTableMigrationResponse member migrationStats -> MigrationStats {objectsMigrated, objectsFailedMigration, objectsPendingMigration}, documented as "The number of source objects that migrated, failed or are pending ... The counts are set when planning finishes and updated when the migration ends." So once a start migration driven through pendingReview -> queued -> succeeded ends, GetTableMigration carries migrationStats with objectsMigrated equal to the number of source objects the plan covered, objectsFailedMigration 0 and objectsPendingMigration 0.
Emulator: GetTableMigration answers 200 with state "succeeded" (and satisfies hasValidPlan/tableARN/migrationOutput assertions), but the response body has no migrationStats member at all; the client read raises KeyError: 'migrationStats'.
Why: a client cannot tell how much of its table actually migrated or failed, so it cannot gate a cutover on the migration's own report — a migration that moved nothing is indistinguishable from one that moved every object.
Fix: the migration engine's per-migration statistics state (populated at the end of planning, updated when the migration ends) and the GetTableMigration serializer that must emit migrationStats.
Related: open issue 20261209T082855Z-glue-s3-s3tables-gettablemigration-omits-migrationstats-on-a.md reports the same missing member under the glue__s3__s3tables suite (SyncTableMigration leg); it does not carry this check's replay key, so this cause is filed here as well.
Traces: s3tables.approved-glue-migration-commits-the-source-rows (KeyError: 'migrationStats' on done["migrationStats"]["objectsMigrated"] after state == "succeeded").

Cause 2 of 4: GetTableMigration omits planningStats on a migration held in pendingReview.
AWS: Smithy: s3tables GetTableMigrationResponse member planningStats -> PlanningStats {objectsScanned, objectsPlanned, partitionCount}, documented as "Statistics about the source and the partitions in a migration"; objectsPlanned is "The number of source objects in the migration" and partitionCount "is returned when planning produces a valid plan". StartTableMigration docs: with reviewMigrationPlan true the migration waits in pendingReview so the operator can review the reports. A migration whose planning produced a valid plan (hasValidPlan true) therefore reports planningStats, with objectsPlanned equal to the number of source objects the plan covers.
Emulator: GetTableMigration answers 200 with state "pendingReview" and hasValidPlan true, but there is no planningStats member in the body; the client read raises KeyError: 'planningStats'.
Why: the whole point of the pendingReview hold is a reviewable plan; with no planningStats a client cannot see how many objects/partitions the plan covers and cannot decide whether to approve it, so the review gate is unusable programmatically.
Fix: the migration planner's state (statistics recorded when planning completes) and the GetTableMigration serializer that must emit planningStats.
Traces: s3tables.reviewed-glue-migration-holds-for-review-then-cancels (KeyError: 'planningStats' on held["planningStats"]["objectsPlanned"] after state == "pendingReview" and hasValidPlan is True).

Cause 3 of 4: UpdateTableMigration(requestedState=queued) on an already-cancelled migration is refused with the wrong error class and message.
AWS: Smithy: UpdateTableMigration.requestedState is documented as "queued to continue a migration in the pendingReview state, or cancelled to cancel a migration in the new, planning, pendingReview, queued, or migrating state"; the operation models both BadRequestException (400) and ConflictException (409). An approval aimed at a migration in a terminal state (cancelled/succeeded/failed) is refused as a bad request: HTTP 400, error code BadRequestException, message "The migration is not in a state that allows the requested update." That message is fixed text with no request- or state-derived parts.
Emulator: the same call is refused with error code ConflictException and message "The specified migration is not waiting for a plan review." — wrong error code (and hence wrong HTTP status, 409 instead of 400) and wrong message text.
Why: a client branching on the error code treats a permanently-invalid state transition as a retryable conflict (ConflictException is documented as "If the conflict is with a concurrent write, you can retry the request"), so it retries an approval that can never succeed instead of surfacing a bad request; botocore's error-class based retry/handling therefore diverges.
Fix: the UpdateTableMigration handler's state-transition validation — classify a requestedState that the migration's current state does not allow as BadRequestException with the message above, and reserve ConflictException for genuine conflicts.
Traces: s3tables.approving-a-cancelled-migration-is-rejected (expected ("BadRequestException", "The migration is not in a state that allows the requested update."), got ("ConflictException", "The specified migration is not waiting for a plan review.")).

Cause 4 of 4: StartTableMigration into an existing destination table name is refused with the wrong ConflictException message.
AWS: Smithy: StartTableMigration docs state "The namespace must already exist. If a table with the specified name already exists, the request fails with a ConflictException." The error code and 409 status are right in the emulator; AWS's message for this class is "A table already exists at the specified destination. If a migration created the table, use SyncTableMigration to add data to it. Otherwise, choose a different table name, or delete the existing table." — entirely fixed text, with no values taken from the request or state.
Emulator: StartTableMigration naming an existing table in the namespace answers error code ConflictException with the message "A table with an identical name already exists in the namespace." — a different message from the one AWS words for this error.
Why: the message is the only place AWS tells the caller the remedy (use SyncTableMigration to add data to a migration-created table, or pick/delete a name). A client or operator reading the emulator's text loses that remedy, and tooling that matches on the message text fails to recognise the condition.
Fix: the StartTableMigration handler's destination-table existence check and the message it attaches to the ConflictException it raises.
Traces: s3tables.migration-into-an-existing-table-name-is-rejected (expected ("ConflictException", "A table already exists at the specified destination. If a migration created the table, use SyncTableMigration to add data to it. Otherwise, choose a different table name, or delete the existing table."), got ("ConflictException", "A table with an identical name already exists in the namespace.")).

## Evidence
Cause 1: s3tables.approved-glue-migration-commits-the-source-rows — KeyError: 'migrationStats' at `stats = (done["migrationStats"]["objectsMigrated"], done["migrationStats"]["objectsFailedMigration"], done["migrationStats"]["objectsPendingMigration"])`, where `done` is GetTableMigration(migrationId=...) polled until state == "succeeded". Expected: migrationStats present; (objectsMigrated, objectsFailedMigration, objectsPendingMigration) = (number of planned source objects, 0, 0) — the recording's source table held one Parquet object, so it expected (1, 0, 0); the "1" is a request-derived value, not part of the requirement.

Cause 2: s3tables.reviewed-glue-migration-holds-for-review-then-cancels — KeyError: 'planningStats' at `assert held["planningStats"]["objectsPlanned"] == 1`, where `held` is GetTableMigration polled until state == "pendingReview"; the same response satisfied hasValidPlan is True, type == "start", sourceType == "glueTable" and the migrationOutput/dataMigration assertions. Expected: planningStats present, objectsPlanned equal to the number of source objects the plan covers (1 in this recording).

Cause 3: s3tables.approving-a-cancelled-migration-is-rejected — after a pendingReview migration is cancelled and reaches state "cancelled", UpdateTableMigration(migrationId=..., requestedState="queued") answered ('ConflictException', 'The specified migration is not waiting for a plan review.'); expected ('BadRequestException', 'The migration is not in a state that allows the requested update.') i.e. HTTP 400, not 409.

Cause 4: s3tables.migration-into-an-existing-table-name-is-rejected — StartTableMigration with destinationTable naming a table created by CreateTable in the same namespace answered ('ConflictException', 'A table with an identical name already exists in the namespace.'); expected ('ConflictException', 'A table already exists at the specified destination. If a migration created the table, use SyncTableMigration to add data to it. Otherwise, choose a different table name, or delete the existing table.').

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite) and look at the s3tables group.
2. Common setup for all four causes: create an S3 general-purpose bucket holding one Parquet object under a data/ prefix plus an output prefix for reports, a Glue database and an EXTERNAL_TABLE over that prefix, an S3 Tables table bucket and a namespace, and an IAM role trusted by migration.s3tables.amazonaws.com.
3. Cause 2: s3tables StartTableMigration(roleARN, sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable={tableBucketARN, namespace, name=<new>}, reviewMigrationPlan=true, migrationOutput={bucket, prefixes}); poll GetTableMigration(migrationId) until state == 'pendingReview' and read planningStats.objectsPlanned.
4. Cause 1: from that pendingReview migration call UpdateTableMigration(tableARN=<held tableARN>, requestedState='queued'), poll GetTableMigration until state == 'succeeded', then read migrationStats.objectsMigrated / objectsFailedMigration / objectsPendingMigration.
5. Cause 3: start another migration with reviewMigrationPlan=true, wait for 'pendingReview', call UpdateTableMigration(migrationId, requestedState='cancelled') and poll to state 'cancelled'; then call UpdateTableMigration(migrationId, requestedState='queued') and inspect the HTTP status, error code and message.
6. Cause 4: CreateTable(tableBucketARN, namespace, name=<taken>, format='ICEBERG'), then StartTableMigration with destinationTable.name=<taken> and inspect the error code and message.
