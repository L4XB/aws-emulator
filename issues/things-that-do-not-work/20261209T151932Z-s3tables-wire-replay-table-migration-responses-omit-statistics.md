Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-glue-table-migration-review-cancel
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-glue-table-migration-review-cancel
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.migrationOutput.objectCompatibilityReport.checksumCRC64NVME
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.migrationOutput.objectCompatibilityReport.key
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.migrationOutput.tableCompatibilityReport.checksumCRC64NVME
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.migrationOutput.tableCompatibilityReport.key
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.migrationStats
Issue-Key: s3tables|GetTableMigration|2xx->2xx|$.planningStats
Issue-Key: s3tables|UpdateTableMigration|4xx->4xx|$.message
Issue-Key: s3tables|UpdateTableMigration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: s3tables|UpdateTableMigration|4xx->4xx|status
Issue-Commit: 79e904e440ff5afc714c4239f416de13009389b7

# s3tables wire replay: table-migration responses omit statistics and report keys, and UpdateTableMigration misclassifies a terminal-state update (2 causes)

> _Note: this issue was identified against the code base at commit `79e904e440ff5afc714c4239f416de13009389b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMigration

## Description
Two distinct root causes in the s3tables table-migration surface, both found by replaying the wire corpus. Both must be closed before this issue is submitted.

Cause 1 of 2: GetTableMigration omits the migration's statistics (planningStats, migrationStats) and the written-report locations inside migrationOutput.
AWS: Smithy (s3tables, GetTableMigrationResponse): member `planningStats` -> PlanningStats {objectsScanned, objectsPlanned, partitionCount}, documented as "Statistics about the source and the partitions in a migration" (partitionCount "is returned when planning produces a valid plan"); member `migrationStats` -> MigrationStats {objectsMigrated, objectsFailedMigration, objectsPendingMigration}, documented as "The number of source objects that migrated, failed or are pending ... The counts are set when planning finishes and updated when the migration ends"; member `migrationOutput` -> MigrationOutputOverview is @required and its members tableCompatibilityReport / objectCompatibilityReport / objectMigrationReport (ReportOverview) are each @required, where ReportOverview.key is "The key of the report object in the bucket ... for the table compatibility report, it is the report itself" and ReportOverview.checksumCRC64NVME is "the Base64-encoded CRC64NVME checksum of the object that key names ... returned after the migration writes the report" (@length 12, @pattern ^[A-Za-z0-9+/]{11}=$). So once planning has produced a valid plan and written the compatibility reports, GetTableMigration reports planningStats (objectsScanned/objectsPlanned equal to the number of source objects under the source table's location, partitionCount 0 for an unpartitioned source) and migrationStats (objectsMigrated/objectsFailedMigration/objectsPendingMigration summing to the planned objects), and each ReportOverview whose report has been written carries both `key` (the report's manifest, or the report itself for the table compatibility report, under the configured report prefix) and `checksumCRC64NVME`.
Emulator: GetTableMigration answers 200 with the rest of the migration view intact, but the body has no `planningStats` and no `migrationStats` member at all, and both migrationOutput.objectCompatibilityReport and migrationOutput.tableCompatibilityReport are serialized without `key` and without `checksumCRC64NVME`. Replay reports: "$.planningStats: missing", "$.migrationStats: missing", "$.migrationOutput.objectCompatibilityReport.key: missing", "$.migrationOutput.objectCompatibilityReport.checksumCRC64NVME: missing", "$.migrationOutput.tableCompatibilityReport.key: missing", "$.migrationOutput.tableCompatibilityReport.checksumCRC64NVME: missing". The same omission recurs on three steps of the fixture (task#10, task#13, task#15), i.e. at pendingReview, after the review decision, and at the terminal state.
Why: a client cannot see how large the plan is or how much of the table actually moved, so it cannot decide whether to approve a plan held for review and cannot gate a cutover on the migration's own report — a migration that moved nothing is indistinguishable from one that moved every object. With no report `key` the client also cannot fetch the compatibility reports it is told to review (it only knows the prefix), and with no checksum it cannot verify the object it fetched.
Fix: the migration engine's per-migration statistics state (recorded when planning finishes, updated when the migration ends) and per-report output state (key + CRC64NVME checksum recorded when each report is written), plus the GetTableMigration serializer that must emit planningStats, migrationStats and the populated ReportOverview members.
Related: open behavioral issues 20261209T082855Z-glue-s3-s3tables-gettablemigration-omits-migrationstats-on-a.md and 20261209T112132Z-s3tables-table-migration-gettablemigration-omits-planningstats-migrationstats-and.md report the missing statistics from the behavioral suite; neither carries this fixture step's wire replay key, and neither covers the missing report key/checksum members, so the cause is filed here with its replay binding.
Traces: s3tables-glue-table-migration-review-cancel#task#10 (representative), plus task#13 and task#15 of the same fixture.

Cause 2 of 2: UpdateTableMigration refuses an update the migration's current state does not allow with the wrong error class, status and message.
AWS: Smithy: UpdateTableMigration.requestedState -> MigrationRequestedState {queued, cancelled}; the operation models BadRequestException (400) and ConflictException (409) separately. An update whose requestedState the migration's current state does not allow (for example approving a migration that has already been cancelled, or re-requesting a state from a terminal state) is a bad request: HTTP 400, error code BadRequestException (x-amzn-errortype), message "The migration is not in a state that allows the requested update." — that message is entirely fixed text, with no parts taken from the request or from state. ConflictException is reserved for genuine conflicts (a concurrent write, which the caller may retry).
Emulator: the same call is refused with HTTP 409, x-amzn-errortype "ConflictException" and message "The specified migration is not waiting for a plan review." Replay reports: status expected 400, got 409; $.message value_mismatch; $headers.x-amzn-errortype shape_mismatch (got 'ConflictException').
Why: a client branching on the error class treats a permanently invalid state transition as a retryable conflict and retries an update that can never succeed, instead of surfacing a bad request; the AWS SDK/botocore retry and error-handling behavior therefore diverges, and the message text a client or operator matches on is wrong.
Fix: the UpdateTableMigration handler's state-transition validation — classify a requestedState that the migration's current state does not allow as BadRequestException (400) with the message above, and raise ConflictException only for genuine conflicts.
Traces: s3tables-glue-table-migration-review-cancel#task#14.

## Evidence
Replayed trace set simparity-wire-aws-v1 against the emulator built from this checkout (62 fixtures, 613 steps, 601 passed, 12 mismatched).

Cause 1 — fixture s3tables-glue-table-migration-review-cancel, step task#10, operation GetTableMigration, verdict mismatch, expected status 200, actual status 200. Body divergences:
  $.planningStats: missing (expected an object of the shape {objectsScanned, objectsPlanned, partitionCount}; the recording's source held one object so it recorded {objectsScanned: 1, objectsPlanned: 1, partitionCount: 0} — those counts are values derived from the request's source table, not part of the requirement), got None
  $.migrationStats: missing (expected an object of the shape {objectsMigrated, objectsFailedMigration, objectsPendingMigration}; recorded {0, 0, 1} at this point in the recording), got None
  $.migrationOutput.objectCompatibilityReport.key: missing (expected the report manifest key under the configured report prefix — the recording's value 'reports/<migration-uuid>/object-compatibility-report/v1/manifest.json' contains a per-run migration id and is not itself a requirement), got None
  $.migrationOutput.objectCompatibilityReport.checksumCRC64NVME: missing (expected a 12-character Base64 CRC64NVME value matching ^[A-Za-z0-9+/]{11}=$; shape-asserted only), got None
  $.migrationOutput.tableCompatibilityReport.key: missing (expected the table compatibility report object key under the configured prefix — recorded as 'reports/<migration-uuid>/table-compatibility-report/v1/report.csv'), got None
  $.migrationOutput.tableCompatibilityReport.checksumCRC64NVME: missing (shape-asserted), got None
Cluster members showing the same omission: s3tables-glue-table-migration-review-cancel#task#10, #task#13, #task#15 (affected_count 3).

Cause 2 — fixture s3tables-glue-table-migration-review-cancel, step task#14, operation UpdateTableMigration, verdict mismatch:
  status: expected 400, got 409
  $headers.x-amzn-errortype: expected the BadRequestException error type, got 'ConflictException'
  $.message: expected 'The migration is not in a state that allows the requested update.' (fixed text, no request- or state-derived parts), got 'The specified migration is not waiting for a plan review.'

Skipped as already owned: the GetTable `$.modifiedAt` cluster, owned by open issue 20261208T150140Z-s3tables-gettable-omits-required-modifiedat-timestamp-from-response.md.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1) and look at fixture s3tables-glue-table-migration-review-cancel.
3. Setup the fixture performs: an S3 general-purpose bucket holding one source object under a data/ prefix plus a prefix for migration reports, a Glue database and an EXTERNAL_TABLE over that prefix, an S3 Tables table bucket and namespace, and an IAM role trusted by migration.s3tables.amazonaws.com.
4. Cause 1: s3tables StartTableMigration(roleARN, sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable={tableBucketARN, namespace, name}, reviewMigrationPlan=true, migrationOutput={bucket, prefixes}); then GET /get-table-migration?migrationId=<id> (step task#10, repeated at task#13 and task#15) and inspect planningStats, migrationStats and migrationOutput.objectCompatibilityReport / .tableCompatibilityReport for `key` and `checksumCRC64NVME`. All six are absent from the 200 response.
5. Cause 2: cancel that migration with POST /update-table-migration (requestedState='cancelled') and poll until state is 'cancelled'; then call POST /update-table-migration again with requestedState='queued' (step task#14) and inspect the HTTP status, the x-amzn-errortype header and the body's message. The emulator answers 409 ConflictException 'The specified migration is not waiting for a plan review.' instead of 400 BadRequestException 'The migration is not in a state that allows the requested update.'
