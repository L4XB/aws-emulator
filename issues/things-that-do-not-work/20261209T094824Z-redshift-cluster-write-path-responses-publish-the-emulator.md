Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-iam-roles-and-snapshots
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-iam-roles-and-snapshots redshift-cluster-settings-credentials-and-power-cycle
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|ModifyClusterIamRoles|2xx->2xx|$.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port
Issue-Key: redshift|ModifyCluster|2xx->2xx|$.ModifyClusterResponse.ModifyClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|RebootCluster|2xx->2xx|$.RebootClusterResponse.RebootClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|DeleteCluster|2xx->2xx|$.DeleteClusterResponse.DeleteClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|PauseCluster|2xx->2xx|$.PauseClusterResponse.PauseClusterResult.Cluster.ClusterStatus
Issue-Key: redshift|PauseCluster|2xx->2xx|$.PauseClusterResponse.PauseClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|ResumeCluster|2xx->2xx|$.ResumeClusterResponse.ResumeClusterResult.Cluster.ClusterStatus
Issue-Key: redshift|ResumeCluster|2xx->2xx|$.ResumeClusterResponse.ResumeClusterResult.Cluster.Endpoint.Port
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift: cluster write-path responses publish the emulator's ephemeral listener port as Endpoint.Port and skip the pausing/resuming cluster states

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCluster

## Description
Six net-new causes, all in the Cluster structure the Redshift cluster write paths serialize. Five of them publish the emulator's own ephemeral data-listener port in Cluster.Endpoint.Port; two additionally report the wrong ClusterStatus for a pause/resume transition. An open issue (20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md) carries the same Endpoint.Port fault for the READ path (DescribeClusters) only, and two further open issues (20261128T090000Z-..., 20261129T095826Z-...) discuss whether the published port is reachable; none of them carries a replay key for the write-path operations below, so these are filed separately.

Cause 1 of 6: ModifyClusterIamRoles. AWS: Smithy redshift ModifyClusterIamRoles -> ModifyClusterIamRolesResult.Cluster (Cluster), Cluster.Endpoint is com.amazonaws.redshift#Endpoint with member Port (Integer, "The port that the database engine is listening on"). The port a Redshift cluster listens on is the port the cluster was created with (default 5439) and is a property of cluster state; the recording shows 5439. Emulator: serializes an ephemeral local listener port (45501/36723/38569 across runs) into $.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port. Why: a client that reads Endpoint.Port from a mutation response and dials it connects to the wrong port, and the value changes per emulator run so nothing can be pinned. Fix: ModifyClusterIamRoles' response projection of Cluster must take Endpoint.Port from the cluster's stored port, not from whatever port the process bound. Traces: redshift-cluster-iam-roles-and-snapshots#task#4 (also task#8).

Cause 2 of 6: ModifyCluster. AWS: same Cluster/Endpoint.Port rule; recorded 5439. Emulator: Endpoint.Port = its ephemeral listener port. Why/Fix: as cause 1, in ModifyCluster's response projection. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#7.

Cause 3 of 6: RebootCluster. AWS: same rule; recorded 5439. Emulator: ephemeral listener port. Why/Fix: as cause 1, in RebootCluster's response projection. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#24.

Cause 4 of 6: DeleteCluster. AWS: same rule; recorded 5439. Emulator: ephemeral listener port. Why/Fix: as cause 1, in DeleteCluster's response projection. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#29.

Cause 5 of 6: PauseCluster does not enter the 'pausing' state. AWS: Smithy redshift PauseCluster -> PauseClusterResult.Cluster. Recorded behavior: the immediate PauseCluster response reports Cluster.ClusterStatus 'pausing' (and Endpoint.Port 5439). 'pausing' is the distinct transient state a waiter/poller keys on to tell a pause apart from any other modification. Emulator: reports ClusterStatus 'modifying' and the ephemeral port. Why: a client waiting for a pause cannot distinguish it from an unrelated ModifyCluster, so pause-specific polling never observes the transition it was told to wait for. Fix: PauseCluster's handler/state transition must set the cluster's status to 'pausing', and its response projection must use the stored port. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#18.

Cause 6 of 6: ResumeCluster does not enter the 'resuming' state. AWS: Smithy redshift ResumeCluster -> ResumeClusterResult.Cluster; recorded Cluster.ClusterStatus 'resuming', Endpoint.Port 5439. Emulator: 'modifying' plus the ephemeral port. Why/Fix: as cause 5, in ResumeCluster's handler/state transition. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#21.

## Evidence
Cause 1 — redshift-cluster-iam-roles-and-snapshots#task#4 (ModifyClusterIamRoles), status 200 both sides: $.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port expected '5439', got '36723' (cluster also affected: task#8).
Cause 2 — redshift-cluster-settings-credentials-and-power-cycle#task#7 (ModifyCluster), 200: $.ModifyClusterResponse.ModifyClusterResult.Cluster.Endpoint.Port expected '5439', got '38569'.
Cause 3 — redshift-cluster-settings-credentials-and-power-cycle#task#24 (RebootCluster), 200: $.RebootClusterResponse.RebootClusterResult.Cluster.Endpoint.Port expected '5439', got '38569'.
Cause 4 — redshift-cluster-settings-credentials-and-power-cycle#task#29 (DeleteCluster), 200: $.DeleteClusterResponse.DeleteClusterResult.Cluster.Endpoint.Port expected '5439', got '38569'.
Cause 5 — redshift-cluster-settings-credentials-and-power-cycle#task#18 (PauseCluster), 200: $.PauseClusterResponse.PauseClusterResult.Cluster.ClusterStatus expected 'pausing', got 'modifying'; Endpoint.Port expected '5439', got '38569'.
Cause 6 — redshift-cluster-settings-credentials-and-power-cycle#task#21 (ResumeCluster), 200: $.ResumeClusterResponse.ResumeClusterResult.Cluster.ClusterStatus expected 'resuming', got 'modifying'; Endpoint.Port expected '5439', got '38569'.
The three concrete ports above (45501, 36723, 38569) are per-run values of the emulator's listener; the requirement is that Endpoint.Port equal the cluster's configured port, not any of those literals.

## Steps to Reproduce
1. Replay fixture redshift-cluster-iam-roles-and-snapshots against the emulator and inspect step task#4: ModifyClusterIamRoles on an available cluster, then read Cluster.Endpoint.Port in the response — it is the emulator's ephemeral listener port rather than the cluster's configured port (5439 by default).
2. Repeat for redshift-cluster-settings-credentials-and-power-cycle steps task#7 (ModifyCluster), task#24 (RebootCluster) and task#29 (DeleteCluster) — same wrong Endpoint.Port.
3. In the same fixture, step task#18 calls PauseCluster on an available cluster: the returned Cluster.ClusterStatus is 'modifying' instead of 'pausing'.
4. Step task#21 calls ResumeCluster on the paused cluster: the returned Cluster.ClusterStatus is 'modifying' instead of 'resuming'.
