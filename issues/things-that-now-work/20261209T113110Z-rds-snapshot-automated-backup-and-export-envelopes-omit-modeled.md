Issue-Source: trace-sweep-divergence
Issue-Trace: rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute rds-aurora-cluster-snapshot-copy-and-attributes rds-aurora-cluster-retained-automated-backup-delete rds-db-snapshot-export-start-and-cancel rds-aurora-mysql-backtrack-to-earliest-time
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.DedicatedLogVolume
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.IAMDatabaseAuthenticationEnabled
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.Iops
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.MultiTenant
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.OriginalSnapshotCreateTime
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.ProcessorFeatures
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.SnapshotTarget
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.SourceDBSnapshotIdentifier
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.SourceRegion
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.Status
Issue-Key: rds|CopyDBSnapshot|2xx->2xx|$.CopyDBSnapshotResponse.CopyDBSnapshotResult.DBSnapshot.VpcId
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.DedicatedLogVolume
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.FullSnapshotSizeInBytes
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.IAMDatabaseAuthenticationEnabled
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.Iops
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.MultiTenant
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.OriginalSnapshotCreateTime
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.SnapshotTarget
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.SourceDBSnapshotIdentifier
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.SourceRegion
Issue-Key: rds|DescribeDBSnapshots|2xx->2xx|$.DescribeDBSnapshotsResponse.DescribeDBSnapshotsResult.DBSnapshots.DBSnapshot.VpcId
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.DedicatedLogVolume
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.IAMDatabaseAuthenticationEnabled
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.Iops
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.OriginalSnapshotCreateTime
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.ProcessorFeatures
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.SnapshotTarget
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.SourceDBSnapshotIdentifier
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.SourceRegion
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.Status
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.TagList
Issue-Key: rds|DeleteDBSnapshot|2xx->2xx|$.DeleteDBSnapshotResponse.DeleteDBSnapshotResult.DBSnapshot.VpcId
Issue-Key: rds|CopyDBClusterSnapshot|2xx->2xx|$.CopyDBClusterSnapshotResponse.CopyDBClusterSnapshotResult.DBClusterSnapshot.AllocatedStorage
Issue-Key: rds|CopyDBClusterSnapshot|2xx->2xx|$.CopyDBClusterSnapshotResponse.CopyDBClusterSnapshotResult.DBClusterSnapshot.AvailabilityZones
Issue-Key: rds|DescribeDBClusterAutomatedBackups|2xx->2xx|$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Key: rds|DescribeDBClusterAutomatedBackups|2xx->2xx|$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.TagList
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.RestoreWindow
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.Status
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.TagList
Issue-Key: rds|StartExportTask|2xx->2xx|$.StartExportTaskResponse.StartExportTaskResult.Format
Issue-Key: rds|CancelExportTask|2xx->2xx|$.CancelExportTaskResponse.CancelExportTaskResult.Format
Issue-Key: rds|DescribeExportTasks|2xx->2xx|$.DescribeExportTasksResponse.DescribeExportTasksResult.ExportTasks.ExportTask.Format
Issue-Key: rds|BacktrackDBCluster|2xx->2xx|$.BacktrackDBClusterResponse.BacktrackDBClusterResult.Status
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Snapshot, automated-backup and export envelopes omit modeled members and settle lifecycle statuses eagerly

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyDBSnapshot

## Description
Ten net-new causes on one service (rds). Across the snapshot, cluster-automated-backup and export-task planes the emulator drops modeled members from its envelopes and reports asynchronous work as already settled instead of in the transitional state AWS reports.

Cause 1 of 10: CopyDBSnapshot omits most of the DBSnapshot structure and reports the copy as 'copying'.
AWS: Smithy: DBSnapshot carries SourceDBSnapshotIdentifier ("the DB snapshot ARN that the DB snapshot was copied from"), SourceRegion, VpcId, Iops, IAMDatabaseAuthenticationEnabled, SnapshotTarget, MultiTenant, OriginalSnapshotCreateTime, ProcessorFeatures and DedicatedLogVolume; DBSnapshot.Status's documented value set is available | creating | pending | upgrading | sharing | deleted | failed | unavailable — 'copying' is not in it, and the recording shows 'creating' while a copy is in flight.
Emulator: omits all ten members above and reports Status 'copying'.
Why: a client that polls Status against the documented value set never matches, and one that follows SourceDBSnapshotIdentifier/SourceRegion cannot trace the copy's provenance.
Fix: the CopyDBSnapshot handler's state initialisation (copy the source's attributes forward, set the transitional status) and the DBSnapshot serializer.
Traces: rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute#task#6.

Cause 2 of 10: DescribeDBSnapshots omits the same members plus FullSnapshotSizeInBytes.
AWS: as Cause 1, and Smithy: DBSnapshot.FullSnapshotSizeInBytes (LongOptional) is the full size of the DB snapshot in bytes.
Emulator: omits SourceDBSnapshotIdentifier, SourceRegion, VpcId, Iops, IAMDatabaseAuthenticationEnabled, SnapshotTarget, MultiTenant, OriginalSnapshotCreateTime, DedicatedLogVolume and FullSnapshotSizeInBytes.
Why: the read path cannot report a snapshot's size, origin or authentication posture.
Fix: the DBSnapshot projection used by DescribeDBSnapshots.
Traces: rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute#task#7.

Cause 3 of 10: DeleteDBSnapshot omits the same members, still reports Status 'available', and echoes a TagList the recorded delete response does not carry.
AWS: Smithy: DBSnapshot.Status documentation states "deleted - Amazon RDS is deleting the DB snapshot. The DeleteDBSnapshot operation returns this status." The recording shows Status 'deleted' and an empty TagList on the delete response.
Emulator: returns Status 'available' and a populated TagList, and omits SourceDBSnapshotIdentifier, SourceRegion, VpcId, Iops, IAMDatabaseAuthenticationEnabled, SnapshotTarget, OriginalSnapshotCreateTime, ProcessorFeatures and DedicatedLogVolume.
Why: a client that confirms a delete by reading Status sees a snapshot that still looks available.
Fix: the DeleteDBSnapshot handler must transition the snapshot's status and project the delete-time envelope.
Traces: rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute#task#10.

Cause 4 of 10: CopyDBClusterSnapshot reports a non-zero AllocatedStorage and an availability-zone list for an Aurora cluster snapshot.
AWS: Smithy: DBClusterSnapshot.AllocatedStorage is the allocated storage size in gibibytes; for an Aurora cluster snapshot the recording reports 0 (Aurora storage is not pre-allocated) and AvailabilityZones empty on the copy response.
Emulator: reports AllocatedStorage 1 and a three-zone AvailabilityZones list.
Why: a client that sizes or costs a restore from AllocatedStorage, or that places a restore from the snapshot's zones, reads values AWS does not report.
Fix: the CopyDBClusterSnapshot handler's state initialisation and the DBClusterSnapshot serializer.
Traces: rds-aurora-cluster-snapshot-copy-and-attributes#task#6.

Cause 5 of 10: DescribeDBClusterAutomatedBackups mints a non-AWS-shaped DBClusterAutomatedBackupsArn and echoes a TagList AWS does not serialise.
AWS: recorded behavior only for the ARN's shape: the recording's DBClusterAutomatedBackupsArn is treated as shaped-not-asserted, and TagList is empty on this response.
Emulator: emits an ARN whose resource id is an emulator-generated token and a populated TagList.
Why: a client that parses the automated-backup ARN, or that reads tags only where AWS reports them, diverges.
Fix: the DBClusterAutomatedBackup serializer and the state that mints its ARN.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#5.

Cause 6 of 10: DeleteDBClusterAutomatedBackup leaves Status 'retained' and reports a RestoreWindow and TagList the recorded delete response does not carry.
AWS: the recording shows Status 'deleted' on the delete response, with RestoreWindow and TagList empty.
Emulator: Status 'retained', a populated RestoreWindow and a populated TagList, plus the same ARN defect as Cause 5.
Why: a client that confirms removal of a retained cluster automated backup by reading Status never observes the delete.
Fix: the DeleteDBClusterAutomatedBackup handler's state transition and response projection.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#6.

Cause 7 of 10: StartExportTask omits Format from the export-task envelope.
AWS: recorded behavior only — the ExportTask structure in the on-disk Smithy model does not declare Format, but the recorded StartExportTask response carries Format with the export's file format (parquet).
Emulator: omits the member.
Why: a client that reads the export's on-disk format from the API gets nothing and must guess it.
Fix: the ExportTask serializer (and the state it reads) must carry the export format.
Traces: rds-db-snapshot-export-start-and-cancel#task#14.

Cause 8 of 10: CancelExportTask omits Format as well.
AWS: as Cause 7, on the cancel response.
Emulator: omits it.
Why: as Cause 7.
Fix: same component, reached from the CancelExportTask handler.
Traces: rds-db-snapshot-export-start-and-cancel#task#15.

Cause 9 of 10: DescribeExportTasks omits Format on the read path.
AWS: as Cause 7, on the list response's ExportTask elements.
Emulator: omits it.
Why: as Cause 7, so the omission cannot be worked around by re-reading the task.
Fix: same component, reached from the DescribeExportTasks projection.
Traces: rds-db-snapshot-export-start-and-cancel#task#16.

Cause 10 of 10: BacktrackDBCluster reports the backtrack as already COMPLETED.
AWS: Smithy: BacktrackDBCluster returns DBClusterBacktrack with a Status string; the recording shows PENDING immediately after the request, because a backtrack is asynchronous.
Emulator: returns COMPLETED in the same response.
Why: a client that waits for the backtrack to leave PENDING never sees the transition, so it cannot exercise or test its polling path, and it may issue follow-up work before the cluster would really be ready.
Fix: the BacktrackDBCluster handler must record the backtrack in a pending state and let it settle, rather than completing it inline.
Traces: rds-aurora-mysql-backtrack-to-earliest-time#task#5.

## Evidence
rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute#task#6 CopyDBSnapshot: SourceDBSnapshotIdentifier, VpcId, Iops, IAMDatabaseAuthenticationEnabled, SnapshotTarget, MultiTenant, OriginalSnapshotCreateTime, ProcessorFeatures, SourceRegion, DedicatedLogVolume all missing; Status expected 'creating', got 'copying'.
#task#7 DescribeDBSnapshots: same members missing plus FullSnapshotSizeInBytes.
#task#10 DeleteDBSnapshot: same members missing; Status expected 'deleted', got 'available'; TagList expected empty, got populated.
rds-aurora-cluster-snapshot-copy-and-attributes#task#6 CopyDBClusterSnapshot: AllocatedStorage expected 0, got 1; AvailabilityZones expected empty, got a 3-zone list.
rds-aurora-cluster-retained-automated-backup-delete#task#5 DescribeDBClusterAutomatedBackups: DBClusterAutomatedBackupsArn emulator-minted; TagList expected empty, got populated.
#task#6 DeleteDBClusterAutomatedBackup: Status expected 'deleted', got 'retained'; RestoreWindow and TagList expected empty, got populated; ARN emulator-minted.
rds-db-snapshot-export-start-and-cancel#task#14 StartExportTask / #task#15 CancelExportTask / #task#16 DescribeExportTasks: Format expected 'parquet', got none.
rds-aurora-mysql-backtrack-to-earliest-time#task#5 BacktrackDBCluster: Status expected 'PENDING', got 'COMPLETED'.

## Steps to Reproduce
Replay fixtures rds-manual-snapshot-copy-carries-tags-and-private-restore-attribute (task#6, task#7, task#10), rds-aurora-cluster-snapshot-copy-and-attributes (task#6), rds-aurora-cluster-retained-automated-backup-delete (task#5, task#6), rds-db-snapshot-export-start-and-cancel (task#14, task#15, task#16) and rds-aurora-mysql-backtrack-to-earliest-time (task#5), and compare each envelope and status against the recorded responses.
