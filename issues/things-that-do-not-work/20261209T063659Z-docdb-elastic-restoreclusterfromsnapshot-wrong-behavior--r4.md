Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: ecbeca7dd842c6a55bc809606e39d3da9d04c1a4

# A snapshot carries none of the cluster's documents, so a restored cluster's endpoint is empty

_Filed: 2026-12-09T06:36:59Z_
_Operation: RestoreClusterFromSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ecbeca7dd842c6a55bc809606e39d3da9d04c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate gives every elastic cluster a real MongoDB-wire data plane whose documents ARE the cluster's storage, and the snapshot/restore pair is wired to carry only the cluster's CONFIGURATION:

- `CreateClusterSnapshot` captures `cluster.source_config()` (shardCapacity, shardCount, windows, credentials, ...) and the network/identity members, and nothing else — `SnapshotRecord` has no member that holds the cluster's databases, collections or documents.
- `RestoreClusterFromSnapshot` rebuilds the cluster by calling `state::cluster_data_plane::open_cluster_plane(...)`, and that function unconditionally starts from `ClusterStorage::default()` — a brand-new, EMPTY volume. The restored cluster therefore publishes a `clusterEndpoint` that answers the MongoDB wire with none of the source cluster's data.

So the end-to-end flow the crate itself documents — create a cluster, write documents through its endpoint, snapshot it, delete it, restore from the snapshot — answers 200 and hands back a cluster whose data is silently gone. `DeleteCluster` closes the plane and, as its own comment says, "drops the documents that cluster held", so after a delete nothing in the store can ever reproduce them: the snapshot that was supposed to be the record of that data never held any.

This contradicts the crate's own statements about what a snapshot is: `copy_cluster_snapshot.rs` says a copy "is of that cluster's data", and `cluster_data_plane.rs` says the cluster's DOCUMENTS "are that cluster's storage" and go with the cluster. The restore path is written as if a snapshot were configuration-only, while the comments around it describe it as a snapshot of the cluster's data. One of the two is wrong, and the code is the side that loses state a caller wrote.

Note the copy path has the same hole: `CopyClusterSnapshot` clones `source.source_config` and the tags, so a copy is likewise independent of any data.

## Evidence

Smithy: `RestoreClusterFromSnapshot` — "Restores an elastic cluster from a snapshot." (smithy_query query="doc" shape="RestoreClusterFromSnapshot").

The crate says a snapshot copy is of the cluster's DATA —
`src/ops/copy_cluster_snapshot.rs:260-262`:
```
            // The copy records the cluster the SOURCE snapshot was taken from: the copy
            // is of that cluster's data, and no new cluster is involved.
            cluster_arn,
```
and that the documents ARE the cluster's storage —
`src/state/cluster_data_plane.rs:47-49`:
```
//! The socket's life is the cluster's: the handle lives on this store under the cluster's own
//! ARN, and dropping it (the delete) closes the port and severs every connection on it. The
//! cluster's DOCUMENTS go with it, because they are that cluster's storage.
```
`src/ops/delete_cluster.rs:189-191`:
```
        // The cluster's socket goes with the cluster: dropping the handle closes the port,
        // severs every session on it and drops the documents that cluster held, which is what
        // deleting an elastic cluster does.
```

But the snapshot holds configuration only —
`src/ops/create_cluster_snapshot.rs:209-211`:
```
        // The rest of the cluster's configuration travels with the snapshot, so a
        // restore can rebuild the cluster from it even once this cluster is deleted.
        let source_config = cluster.source_config();
```
`src/state.rs:255-276` — `pub struct SnapshotRecord { snapshot_name, snapshot_arn, cluster_arn, snapshot_creation_time, cluster_creation_time, status, snapshot_type, admin_user_name, kms_key_id, subnet_ids, vpc_security_group_ids, tags, source_config, change_in_flight_until }` — no volume/documents member at all.

And the restore starts from an EMPTY volume —
`src/ops/restore_cluster_from_snapshot.rs:261-269` calls `state::cluster_data_plane::open_cluster_plane(&*self.engine, &store, &cluster_arn, &opening.source.auth_type, ...)`, and
`src/state/cluster_data_plane.rs:450-451`:
```
) -> Option<ClusterDataPlane> {
    let storage = ClusterStorage::default();
```
where `ClusterStorage.documents: SharedVolume` is "The databases, collections and documents this cluster holds." (`src/state/cluster_data_plane.rs:97-98`).

Test coverage: `tests/all/cluster_mongo_data_plane.rs:619-729` proves documents really round-trip through a cluster's endpoint ("a collection sharded on one hashed field round-trips the documents written to it"). No test in `tests/all/` reads documents back after a restore — `tests/all/cluster_lifecycle.rs:1707-1804`, `tests/all/cluster_snapshot_copy.rs:470-507` and `tests/all/restore_snapshot_delete_race.rs` only assert the restored cluster's control-plane members — so nothing pins the empty-volume behaviour.

## Steps to Reproduce

1. CreateCluster(clusterName='datasrc', authType='PLAIN_TEXT', adminUserName='admin', adminUserPassword='Secret123!', shardCapacity=2, shardCount=1) and read `cluster.clusterEndpoint`.
2. Connect a MongoDB driver to that endpoint, authenticate as the administrator, and `shardCollection`/`insert` a few documents (as `tests/all/cluster_mongo_data_plane.rs` does); `find` them back to confirm they are stored.
3. CreateClusterSnapshot(clusterArn=<arn>, snapshotName='datasnap') -> 200.
4. RestoreClusterFromSnapshot(snapshotArn=<snapshot arn>, clusterName='datarestored') -> 200; read `cluster.clusterEndpoint` of the restored cluster.
5. Connect to the RESTORED cluster's endpoint and `find` the documents written in step 2 -> expect the snapshot's data; actual: the collection does not exist and no documents are returned, because `open_cluster_plane` gave the restored cluster a fresh `ClusterStorage::default()` and the snapshot never stored any documents.
6. (Worse) DeleteCluster(clusterArn=<source arn>) first, then restore: the source volume is dropped with the plane and the data is unrecoverable from any snapshot.
