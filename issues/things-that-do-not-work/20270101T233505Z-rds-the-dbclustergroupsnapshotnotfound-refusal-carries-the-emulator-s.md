Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-group-manual-snapshot-lifecycle-then-not-found
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.cluster-group-manual-snapshot-lifecycle-then-not-found|run#23|AssertionError|assert (code, message) == (_SNAP_MISSING, _SNAP_MISSING_MESSAGE), (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 878a4a21d7132b0448756bafb21eb0446e917557

# rds: the DBClusterGroupSnapshotNotFound refusal carries the emulator's own message instead of AWS's wording

> _Note: this issue was identified against the code base at commit `878a4a21d7132b0448756bafb21eb0446e917557`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterGroupSnapshots

## Description
One net-new root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Cause 1 of 1: once a manual DB cluster group snapshot is deleted, DescribeDBClusterGroupSnapshots and DeleteDBClusterGroupSnapshot are refused with the right error code but a message the emulator words itself.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) binds DBClusterGroupSnapshotNotFoundFault to BOTH DescribeDBClusterGroupSnapshots and DeleteDBClusterGroupSnapshot — errorKind client, httpError 404, awsQueryError code DBClusterGroupSnapshotNotFound / httpResponseCode 404 — documented as 'The specified DB cluster group snapshot wasn't found. Verify that the DB cluster group snapshot identifier is correct.' (DBClusterGroupSnapshotIdentifier: length 1..255, pattern ^[a-zA-Z0-9:][a-zA-Z0-9:\-]*$; required on the delete). Recorded behavior: after the snapshot has been deleted, both the describe of that identifier and a second delete of it are refused with Error.Code 'DBClusterGroupSnapshotNotFound' and Error.Message "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again." — that text is entirely FIXED, with no part interpolated from the request or from state.
Emulator: the status and the code are right, but the message is "Aurora can't find the specified snapshot for cluster group. Verify that the resource exists and is available in your account." — different fixed text, and it asserts availability/account scope rather than the identifier rule AWS states.
Why: a client that keys on the refusal text — idempotent teardown distinguishing 'already gone' from a genuine error, a user-facing mapping of the refusal, log-based alerting on the wording — does not match, so a request both AWS and the emulator refuse is reported with incompatible wording.
Fix: the not-found refusal message emitted by the DB cluster group snapshot lookup shared by the DescribeDBClusterGroupSnapshots and DeleteDBClusterGroupSnapshot handlers in the rds crate.
Not already covered: open issue 20261226T152404Z-rds-3-net-new-control-plane-causes-deletedbclustergroupautomatedbackup.md re-words a DIFFERENT cluster-group refusal (DeleteDBClusterGroupAutomatedBackup's live-group InvalidDBClusterGroupAutomatedBackupState message) and its replay keys do not carry this check, so it would close without this refusal ever being replayed.
Traces: rds.cluster-group-manual-snapshot-lifecycle-then-not-found.

## Evidence
Check rds.cluster-group-manual-snapshot-lifecycle-then-not-found, verdict mismatch:
  AssertionError: a deleted snapshot must describe as not found; got 'DBClusterGroupSnapshotNotFound': "Aurora can't find the specified snapshot for cluster group. Verify that the resource exists and is available in your account."

Expected (AWS): (Error.Code, Error.Message) == ('DBClusterGroupSnapshotNotFound', "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again.") on HTTP 404, for both DescribeDBClusterGroupSnapshots(DBClusterGroupSnapshotIdentifier=<deleted id>) and a second DeleteDBClusterGroupSnapshot of the same identifier.
Actual (emulator): the code matches, the message does not. The group and snapshot identifiers in the run ('sim2real-cgsnap-group-<hex>', 'sim2real-cgsnap-<hex>') are per-run values and are not part of the requirement — AWS's message interpolates nothing.

Everything before the refusal passed: the group reached 'available', the manual snapshot reached 'available' naming its group, carrying its group's DBClusterGroupResourceId, SnapshotType 'manual' and Engine 'aurora-mysql', it appeared in the group's paginated listing, and after the delete it stopped being described.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1 (or just rds.cluster-group-manual-snapshot-lifecycle-then-not-found).
2. CreateDBClusterGroup(DBClusterGroupIdentifier=<name>, Engine='aurora-mysql', DeletionProtection=false); poll DescribeDBClusterGroups until Status='available'.
3. CreateDBClusterGroupSnapshot(DBClusterGroupIdentifier=<name>, DBClusterGroupSnapshotIdentifier=<snap>); poll DescribeDBClusterGroupSnapshots until Status='available'.
4. DeleteDBClusterGroupSnapshot(DBClusterGroupSnapshotIdentifier=<snap>) and wait until it no longer describes.
5. Call DescribeDBClusterGroupSnapshots(DBClusterGroupSnapshotIdentifier=<snap>) and read Error.Code and Error.Message — AWS answers 404 DBClusterGroupSnapshotNotFound with "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again."
6. Call DeleteDBClusterGroupSnapshot(DBClusterGroupSnapshotIdentifier=<snap>) a second time and read the same two fields — the identical refusal is required.
