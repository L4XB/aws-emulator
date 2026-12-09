Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-restore-from-cluster-snapshot
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-restore-from-cluster-snapshot rds-aurora-cluster-restore-to-latest-restorable-time rds-aurora-postgresql-cluster-stop-and-start rds-db-instance-read-replica-links-to-its-source rds-postgres-instance-import-role-add-remove
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|RestoreDBClusterFromSnapshot|2xx->2xx|$.RestoreDBClusterFromSnapshotResponse.RestoreDBClusterFromSnapshotResult.DBCluster.Endpoint
Issue-Key: rds|RestoreDBClusterFromSnapshot|2xx->2xx|$.RestoreDBClusterFromSnapshotResponse.RestoreDBClusterFromSnapshotResult.DBCluster.Port
Issue-Key: rds|RestoreDBClusterFromSnapshot|2xx->2xx|$.RestoreDBClusterFromSnapshotResponse.RestoreDBClusterFromSnapshotResult.DBCluster.ReaderEndpoint
Issue-Key: rds|RestoreDBClusterToPointInTime|2xx->2xx|$.RestoreDBClusterToPointInTimeResponse.RestoreDBClusterToPointInTimeResult.DBCluster.Endpoint
Issue-Key: rds|RestoreDBClusterToPointInTime|2xx->2xx|$.RestoreDBClusterToPointInTimeResponse.RestoreDBClusterToPointInTimeResult.DBCluster.Port
Issue-Key: rds|RestoreDBClusterToPointInTime|2xx->2xx|$.RestoreDBClusterToPointInTimeResponse.RestoreDBClusterToPointInTimeResult.DBCluster.ReaderEndpoint
Issue-Key: rds|StopDBCluster|2xx->2xx|$.StopDBClusterResponse.StopDBClusterResult.DBCluster.Endpoint
Issue-Key: rds|StopDBCluster|2xx->2xx|$.StopDBClusterResponse.StopDBClusterResult.DBCluster.Port
Issue-Key: rds|StopDBCluster|2xx->2xx|$.StopDBClusterResponse.StopDBClusterResult.DBCluster.ReaderEndpoint
Issue-Key: rds|DescribeDBClusters|2xx->2xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.AutomaticRestartTime
Issue-Key: rds|StartDBCluster|2xx->2xx|$.StartDBClusterResponse.StartDBClusterResult.DBCluster.AutomaticRestartTime
Issue-Key: rds|StartDBCluster|2xx->2xx|$.StartDBClusterResponse.StartDBClusterResult.DBCluster.Endpoint
Issue-Key: rds|StartDBCluster|2xx->2xx|$.StartDBClusterResponse.StartDBClusterResult.DBCluster.Port
Issue-Key: rds|StartDBCluster|2xx->2xx|$.StartDBClusterResponse.StartDBClusterResult.DBCluster.ReaderEndpoint
Issue-Key: rds|CreateDBInstanceReadReplica|2xx->2xx|$.CreateDBInstanceReadReplicaResponse.CreateDBInstanceReadReplicaResult.DBInstance.Iops
Issue-Key: rds|CreateDBInstanceReadReplica|2xx->2xx|$.CreateDBInstanceReadReplicaResponse.CreateDBInstanceReadReplicaResult.DBInstance.OptionGroupMemberships.OptionGroupMembership.Status
Issue-Key: rds|CreateDBInstanceReadReplica|2xx->2xx|$.CreateDBInstanceReadReplicaResponse.CreateDBInstanceReadReplicaResult.DBInstance.PendingModifiedValues
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Iops
Issue-Related: 20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md
Issue-Related: 20261111T091517Z-rds-db-instance-read-delete-envelopes-and-the.md
Issue-Related: 20261208T190146Z-rds-dbcluster-envelopes-publish-the-emulator-listener-port.md
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# DBCluster and DBInstance envelopes publish emulator endpoints and ports and omit modeled members

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreDBClusterFromSnapshot

## Description
Eight net-new causes on one service (rds). Every operation that serialises a DBCluster or DBInstance envelope reports connection coordinates the emulator invented for itself rather than the engine's own, and omits members AWS always serialises. Two open issues already own this fault for the DescribeDBClusters and DeleteDBCluster clusters specifically (20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md and 20261208T190146Z-rds-dbcluster-envelopes-publish-the-emulator-listener-port.md); the eight causes below are separate clusters on other operations and on other members, and are not covered by either.

Cause 1 of 8: RestoreDBClusterFromSnapshot reports the emulator's listener port and a host it does not own.
AWS: Smithy: DBCluster.Port is the engine's port (3306 for Aurora MySQL, 5432 for Aurora PostgreSQL) and Endpoint/ReaderEndpoint are the cluster's writer/reader DNS names under the service's regional endpoint suffix. The recording shows the engine default port and endpoints in the service's own domain.
Emulator: emits its own ephemeral data-listener port in DBCluster.Port, and Endpoint/ReaderEndpoint in a domain ending .rds.localhost, which the replay flags host_not_own — the emulator announces an address other than the one it is reached on.
Why: a client that connects to the address the API hands it cannot reach the database, and a client that asserts the engine's default port sees the emulator's run-specific port instead.
Fix: the DBCluster serializer/state that materialises Port, Endpoint and ReaderEndpoint — the port must come from the cluster's engine/port setting and the hostname must be one the emulator actually answers on.
Traces: rds-aurora-cluster-restore-from-cluster-snapshot#task#5.

Cause 2 of 8: RestoreDBClusterToPointInTime has the same Port/Endpoint/ReaderEndpoint defect on its own response envelope.
AWS: as Cause 1.
Emulator: as Cause 1.
Why: as Cause 1, on the point-in-time restore path.
Fix: same component, reached from the RestoreDBClusterToPointInTime handler.
Traces: rds-aurora-cluster-restore-to-latest-restorable-time#task#4.

Cause 3 of 8: StopDBCluster has the same Port/Endpoint/ReaderEndpoint defect.
AWS: as Cause 1.
Emulator: as Cause 1.
Why: as Cause 1, on the stop path.
Fix: same component, reached from the StopDBCluster handler.
Traces: rds-aurora-postgresql-cluster-stop-and-start#task#5.

Cause 4 of 8: a stopped cluster's DescribeDBClusters envelope omits AutomaticRestartTime (in addition to the Port/Endpoint defect).
AWS: Smithy: DBCluster.AutomaticRestartTime is the time when the cluster is restarted automatically; AWS serialises it once a cluster has been stopped. The recording carries it on the stopped cluster.
Emulator: omits the member entirely.
Why: a client that schedules around the forced 7-day automatic restart of a stopped cluster has no restart time to read.
Fix: the DBCluster state for a stopped cluster must record the automatic-restart instant, and the serializer must emit it.
Traces: rds-aurora-postgresql-cluster-stop-and-start#task#6.

Cause 5 of 8: StartDBCluster's response envelope likewise omits AutomaticRestartTime (plus the Port/Endpoint defect).
AWS: as Cause 4 — the start response still reports the member for a cluster leaving the stopped state.
Emulator: omits it.
Why: as Cause 4, on the start response.
Fix: same component, reached from the StartDBCluster handler.
Traces: rds-aurora-postgresql-cluster-stop-and-start#task#8.

Cause 6 of 8: CreateDBInstanceReadReplica mis-serialises PendingModifiedValues, Iops and the option-group membership status.
AWS: Smithy: DBInstance.Iops is the provisioned IOPS of the instance and is serialised for a gp3/io1 replica; DBInstance.PendingModifiedValues is empty for a freshly created read replica (no master-password change is pending); OptionGroupMemberships[].Status is pending-apply while the replica is still being created. The recording shows an empty PendingModifiedValues, an Iops value, and status pending-apply.
Emulator: emits PendingModifiedValues containing a MasterUserPassword entry, omits Iops entirely, and reports OptionGroupMembership.Status in-sync.
Why: a client that waits for pending modifications to drain sees a change that was never requested, and one that reads Iops to size I/O gets nothing.
Fix: the CreateDBInstanceReadReplica handler's state initialisation and the DBInstance serializer.
Traces: rds-db-instance-read-replica-links-to-its-source#setup#3.

Cause 7 of 8: DescribeDBInstances on a read replica reports the emulator's listener port in Endpoint.Port and omits Iops.
AWS: Smithy: DBInstance.Endpoint.Port is the engine's port (3306 for MySQL); Iops is serialised when provisioned IOPS storage is in use.
Emulator: reports its own ephemeral listener port and omits Iops.
Why: as Cause 1, on the instance plane.
Fix: the DBInstance endpoint/port derivation and the DBInstance serializer.
Traces: rds-db-instance-read-replica-links-to-its-source#task#5.

Cause 8 of 8: DescribeDBInstances omits Iops on a PostgreSQL instance as well, so the omission is not replica-specific.
AWS: Smithy: DBInstance.Iops (IntegerOptional) is serialised for any instance with provisioned IOPS storage.
Emulator: omits it.
Why: a client reading the instance's provisioned IOPS gets no value at all.
Fix: the DBInstance state must retain the requested Iops and the serializer must emit it.
Traces: rds-postgres-instance-import-role-add-remove#task#7.

## Evidence
rds-aurora-cluster-restore-from-cluster-snapshot#task#5 RestoreDBClusterFromSnapshot: DBCluster.Port expected the engine default (3306), got the emulator's ephemeral listener port; DBCluster.Endpoint / ReaderEndpoint flagged host_not_own (emulator returned names under .rds.localhost).
rds-aurora-cluster-restore-to-latest-restorable-time#task#4 RestoreDBClusterToPointInTime: same three keys.
rds-aurora-postgresql-cluster-stop-and-start#task#5 StopDBCluster: same three keys (expected 5432).
rds-aurora-postgresql-cluster-stop-and-start#task#6 DescribeDBClusters: DBCluster.AutomaticRestartTime missing, plus Port/Endpoint/ReaderEndpoint.
rds-aurora-postgresql-cluster-stop-and-start#task#8 StartDBCluster: DBCluster.AutomaticRestartTime missing, plus Port/Endpoint/ReaderEndpoint.
rds-db-instance-read-replica-links-to-its-source#setup#3 CreateDBInstanceReadReplica: PendingModifiedValues expected empty, got {MasterUserPassword: ****}; Iops expected 3000, got none; OptionGroupMembership.Status expected 'pending-apply', got 'in-sync'.
rds-db-instance-read-replica-links-to-its-source#task#5 DescribeDBInstances: Endpoint.Port expected 3306, got the emulator listener port; Iops missing.
rds-postgres-instance-import-role-add-remove#task#7 DescribeDBInstances: Iops missing.

## Steps to Reproduce
Replay fixtures rds-aurora-cluster-restore-from-cluster-snapshot (task#5), rds-aurora-cluster-restore-to-latest-restorable-time (task#4), rds-aurora-postgresql-cluster-stop-and-start (task#5, task#6, task#8), rds-db-instance-read-replica-links-to-its-source (setup#3, task#5) and rds-postgres-instance-import-role-add-remove (task#7) and compare the DBCluster / DBInstance envelopes against the recorded responses.
