Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 610c7aa29c89a9c4879816d3d4c72e6fcb4b7e6f

# The "write a minted cluster into all three stores" sequence is spelled twice, once in CreateCluster and once in RestoreClusterFromSnapshot

_Filed: 2026-12-08T03:42:20Z_
_Operation: CreateCluster | Class: maintainability_

> _Note: this issue was identified against the code base at commit `610c7aa29c89a9c4879816d3d4c72e6fcb4b7e6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds a minted elastic cluster in THREE collections that must be written together — the cluster-name index, the record map, and the data-plane socket map — and that write sequence is implemented twice, verbatim, in the two handlers that mint a cluster (`CreateCluster` and `RestoreClusterFromSnapshot`). `DeleteCluster` is the single site that undoes it, so it already reads as the one place where the set of collections a cluster occupies is enumerated.

The copies can drift: the store's own doc says each of the three maps exists for a different reason (name uniqueness, record lookup, and "dropping an entry closes the port"), so a future growth of what a minted cluster owns — a fourth index, or a different transition for a mint — has to be applied in both handlers or one mint path silently stops registering the cluster. A `RestoreClusterFromSnapshot` that forgot `cluster_planes.insert` would, for instance, store a cluster whose `@required` clusterEndpoint names a port this emulator no longer holds open, which is precisely the failure the create path's comment says must never happen.

Fix: hoist the five-statement sequence (begin the mint transition, project the response, claim the name, insert the record, hold the plane) into one helper on the store next to `forget_client_tokens_of`/`cluster_planes`, and have both handlers call it; `CreateCluster` keeps its extra `remember_client_token` call at its own call site. No response body and no existing test changes — the helper performs exactly the same writes in the same order under the same guard.

## Evidence

Copy 1 — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs:368-377:
```
            record.begin_mint_transition(state::STATUS_CREATING);

            let cluster = record.as_cluster();
            guard
                .cluster_names
                .insert(cluster_name, cluster_arn.clone());
            guard.clusters.insert(cluster_arn.clone(), record);
            // The socket is held beside the record, because dropping the handle closes the
            // port: it lives exactly as long as the cluster does.
            guard.cluster_planes.insert(&cluster_arn, plane);
```

Copy 2 — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/restore_cluster_from_snapshot.rs:355-364 (identical statements; only the comment's wording differs):
```
            record.begin_mint_transition(state::STATUS_CREATING);

            let cluster = record.as_cluster();
            guard
                .cluster_names
                .insert(cluster_name, cluster_arn.clone());
            guard.clusters.insert(cluster_arn.clone(), record);
            // The socket is held beside the record, because dropping the handle closes the
            // port: it lives exactly as long as the restored cluster does.
            guard.cluster_planes.insert(&cluster_arn, plane);
```

Why the three writes are one rule — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs:52-78:
```
    /// Every live elastic cluster, keyed by its `clusterArn`. ...
    pub clusters: BTreeMap<String, ClusterRecord>,
    /// `clusterName` -> `clusterArn`, so a duplicate name is refused with
    /// `ConflictException` instead of minting a second cluster with the same name.
    pub cluster_names: BTreeMap<String, String>,
...
    /// Dropping an entry closes the port, which is what deleting
    /// the cluster does.
    pub cluster_planes: cluster_data_plane::ClusterDataPlanes,
```

The one site that already enumerates the set (the undo side) — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/delete_cluster.rs:187-192:
```
        guard.clusters.remove(&input.cluster_arn);
        guard.cluster_names.remove(&cluster_name);
        ...
        guard.cluster_planes.close(&input.cluster_arn);
```

Test coverage that must stay green and unchanged: tests/all/cluster_lifecycle.rs — `a_created_cluster_round_trips_through_get_cluster` (line 265), `a_duplicate_cluster_name_conflicts` (line 515), `delete_cluster_makes_the_cluster_unreachable` (line 799), `the_record_count_is_capped_and_a_delete_frees_a_slot` (line 1145), `a_minted_resource_is_settled_for_the_first_caller_that_looks_after_the_mint` (line 1490); tests/all/maintenance_and_restore.rs — `a_restored_cluster_is_a_new_cluster_built_from_the_snapshot` (line 718), `restoring_under_a_name_already_in_use_is_refused_and_leaves_that_cluster_untouched` (line 651), `a_snapshot_still_restores_after_its_source_cluster_is_deleted` (line 934); tests/all/cluster_mongo_data_plane.rs (the published endpoint a minted cluster answers on).

## Steps to Reproduce

1. Open services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs and read lines 368-377.
2. Open services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/restore_cluster_from_snapshot.rs and read lines 355-364 — the same five statements, in the same order, against the same three collections.
3. Compare both with the undo side in src/ops/delete_cluster.rs:187-192, which enumerates exactly those three collections once.
4. Observe that adding or changing anything a minted cluster must be registered in requires editing both mint sites, with nothing in the crate tying them together.
5. Confirm the behaviour is covered: `cargo test -p service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda` runs the create and restore suites named in the evidence, which must pass byte-identically after the two copies are folded into one helper.
