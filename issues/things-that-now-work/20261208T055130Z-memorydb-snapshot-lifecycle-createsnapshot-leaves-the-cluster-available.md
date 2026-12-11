Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle
Issue-Shape-Id: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Key: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle|run#15|AssertionError|assert not bad, f"{len(bad)} of {len(want)} probes differ: {bad!r}"
Issue-Commit: ea360ff4bc018fae36b474c6268fbefa68df3791

# memorydb snapshot lifecycle: CreateSnapshot leaves the cluster "available" instead of "snapshotting", UpdateCluster is accepted during a running snapshot, and SnapshotAlreadyExistsFault's message is non-AWS wording

> _Note: this issue was identified against the code base at commit `ea360ff4bc018fae36b474c6268fbefa68df3791`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSnapshot

## Description
Three net-new root causes in the memorydb snapshot lifecycle, all grounded in the failing check memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle (26 graded probes, 3 differ). They are reported as one issue because they belong to one service; each must be closed before submitting.

Cause 1 of 3: CreateSnapshot does not move the cluster into the "snapshotting" status.
AWS: Smithy: CreateSnapshot(ClusterName required, SnapshotName required) -> Snapshot; the operation is modeled with InvalidClusterStateFault, i.e. cluster state participates in the operation. The model does not enumerate Cluster.Status values, so: recorded behavior only — in the recording, DescribeClusters on the source cluster taken immediately after CreateSnapshot returns reports Status "snapshotting" (a transient status, alongside creating/updating/modifying), and it settles back to "available" once the snapshot reaches its terminal state.
Emulator: DescribeClusters immediately after a successful CreateSnapshot reports Status "available". The cluster never enters a transient snapshot status at all.
Why: a client that polls DescribeClusters to learn whether a backup is in flight — or that waits for the cluster to leave a transient status before issuing the next control-plane call — sees the cluster as idle while a snapshot is being taken. Orchestration that serializes work on the cluster around its status loses its only signal, and the asynchronous CreateSnapshot looks synchronous and instantaneous.
Fix: the CreateSnapshot handler and the cluster/snapshot state model — CreateSnapshot must transition the source cluster's status to "snapshotting" for the duration of the snapshot and restore it to "available" when the snapshot settles.
Traces: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle, probe 'cluster status once CreateSnapshot returns' (seen 'available', expected 'snapshotting').

Cause 2 of 3: UpdateCluster is accepted while a snapshot of that cluster is running, instead of being refused with InvalidClusterStateFault.
AWS: Smithy: UpdateCluster declares InvalidClusterStateFault (client error, HTTP 400, awsQueryError code InvalidClusterState). AWS only modifies a cluster that is in the available state; while a snapshot is being taken no other operation runs on the cluster, and the recorded response is HTTP 400 with Error.Code "InvalidClusterStateFault" and Error.Message "Cluster must be in available state to modify." — that message is entirely fixed text, with no values taken from the request or from state.
Emulator: the same UpdateCluster(ClusterName=<cluster>, Description=...) issued while the snapshot runs succeeds (the probe records the outcome as accepted, with no error code or message).
Why: a client gets a 200 for a modification AWS would have rejected, so the error path that backs off and retries once the cluster is available is never exercised against the emulator, and the emulator permits concurrent mutation of a cluster AWS protects. Code validated here breaks on real AWS, which answers 400. Note this is a distinct defect from Cause 1 even though Cause 1 removes its trigger: UpdateCluster must gate on the cluster's status, not only on the status being set.
Fix: the UpdateCluster handler's pre-flight state validation — reject with InvalidClusterStateFault (HTTP 400) whenever the named cluster is not in the available state, with the fixed message above.
Traces: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle, probe 'UpdateCluster while the snapshot runs' (seen ('accepted', ''), expected ('InvalidClusterStateFault', 'Cluster must be in available state to modify.')).

Cause 3 of 3: SnapshotAlreadyExistsFault carries the emulator's own wording instead of AWS's message.
AWS: Smithy: CreateSnapshot declares SnapshotAlreadyExistsFault (client error, HTTP 400, awsQueryError code SnapshotAlreadyExistsFault). Recorded behavior: a second CreateSnapshot using a SnapshotName that already exists is refused HTTP 400, Error.Code "SnapshotAlreadyExistsFault", Error.Message "Snapshot with specified name already exists." The message is wholly fixed text — AWS does NOT interpolate the snapshot name into it.
Emulator: the status and the error code are right, but the message is "Snapshot <snapshot-name> already exists." — i.e. the emulator substitutes the requested SnapshotName into a message template of its own (the recording shows one such filled-in value; the name itself is a per-run value, the defect is the template).
Why: the error message is part of the contract. Clients and test suites that match on the message text, and humans reading logs, see a string real AWS never emits; any assertion or log-based alarm written against AWS's wording fails against the emulator (and vice versa).
Fix: the CreateSnapshot handler's duplicate-name refusal path / its error serializer — emit the fixed AWS text with no interpolation.
Traces: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle, probe 'a second snapshot under the same name' (seen code SnapshotAlreadyExistsFault with message 'Snapshot <name> already exists.', expected message 'Snapshot with specified name already exists.').

## Evidence
Failing check: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle
AssertionError: 3 of 26 probes differ:
  'cluster status once CreateSnapshot returns': {'seen': 'available', 'expected': 'snapshotting'}
  'UpdateCluster while the snapshot runs': {'seen': ('accepted', ''), 'expected': ('InvalidClusterStateFault', 'Cluster must be in available state to modify.')}
  'a second snapshot under the same name': {'seen': ('SnapshotAlreadyExistsFault', 'Snapshot sim2real-mdb-snap-fa4036e3d440 already exists.'), 'expected': ('SnapshotAlreadyExistsFault', 'Snapshot with specified name already exists.')}

(The snapshot name in the third line is a per-run generated value; the requirement is the message template, which in AWS contains no name at all.)

Smithy (memorydb): CreateSnapshot errors include InvalidClusterStateFault (400, awsQueryError InvalidClusterState) and SnapshotAlreadyExistsFault (400); UpdateCluster errors include InvalidClusterStateFault (400, awsQueryError InvalidClusterState).

The same check's other 23 probes pass, including 'CreateSnapshot answer' ((Name, Source) == (snapshot, 'manual')), the finished snapshot's ClusterConfiguration, and 'DescribeSnapshots after the delete' (SnapshotNotFoundFault) — so the snapshot object itself is produced; what is missing is the cluster-status transition, the state gate on UpdateCluster, and AWS's duplicate-name message.

## Steps to Reproduce
1. Create a MemoryDB subnet group, user, ACL and a Valkey cluster (EngineVersion 7.3, node type db.t4g.small) and wait until DescribeClusters reports Status 'available'.
2. Call CreateSnapshot(ClusterName=<cluster>, SnapshotName=<new-name>).
3. Immediately call DescribeClusters(ClusterName=<cluster>) and read Status -> emulator returns 'available'; AWS returns 'snapshotting' (Cause 1).
4. While the snapshot is still being taken, call UpdateCluster(ClusterName=<cluster>, Description='<anything>') -> emulator returns 200; AWS refuses HTTP 400 InvalidClusterStateFault 'Cluster must be in available state to modify.' (Cause 2).
5. Wait for the snapshot to settle and the cluster to be available, then call CreateSnapshot(ClusterName=<cluster>, SnapshotName=<same-name>) -> emulator refuses 400 SnapshotAlreadyExistsFault but with message 'Snapshot <name> already exists.'; AWS's message is the fixed 'Snapshot with specified name already exists.' (Cause 3).

Or replay the check directly: memorydb.valkey-cluster-serves-acl-enforced-resp-over-tls-and-runs-its-lifecycle.
