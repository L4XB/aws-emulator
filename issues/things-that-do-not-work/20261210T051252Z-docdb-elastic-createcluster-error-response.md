Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# CreateCluster opens the cluster's data-plane socket before the capacity and duplicate-name refusals its sibling mint path raises first

_Filed: 2026-12-10T05:12:52Z_
_Operation: CreateCluster | Class: error-response_

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate has two paths that mint a cluster: `CreateCluster` and `RestoreClusterFromSnapshot`. Both open a data-plane socket before writing a record, and both refuse a request that is past the cluster-count cap or asks for a name already in use.

`RestoreClusterFromSnapshot` raises BOTH of those refusals in an EARLY critical section, *before* `open_cluster_plane` is awaited, and its own comment says why: so a restore that is already past the cap when it arrives costs no socket. The authoritative judgement is still repeated under the guard that inserts.

`CreateCluster` has no such early section. It awaits `open_cluster_plane` first and only then — under the guard that inserts — asks `ensure_cluster_capacity` and the `cluster_names` duplicate-name check. Two consequences follow from this ordering alone:

1. Every create that will be refused 402 `ServiceQuotaExceededException` or 409 `ConflictException` still binds a TCP port, spawns a task and prepares TLS, then drops the plane unused. The sibling path proves this is not what the crate intends.
2. On the environment the crate explicitly supports and words a message for — "an emulator driven on a runtime that binds none" (`state.rs:711`, `DATA_PLANE_UNAVAILABLE`) — the refusal CLASS changes: because the socket is attempted first, a create naming a cluster name that is already taken, or arriving past `MAX_CLUSTERS`, is answered 500 `InternalServerException` (`create_cluster.rs:297-304`) instead of the 409/402 the request is owed. `RestoreClusterFromSnapshot` on that same engine answers its 400/402 refusal correctly, because it never reaches the socket.

The fix is to add the early refusals `RestoreClusterFromSnapshot` already has, keeping the authoritative re-check under the insert guard (which a previously fixed issue put there) untouched.

## Evidence

The sibling applies both checks before the socket, and says why — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/restore_cluster_from_snapshot.rs:239-253:

```
            // The store lives for the life of the process and is reclaimed only by an
            // explicit delete, so the record count is capped. This is the EARLY refusal,
            // which spares a socket for a restore that is already past the cap when it
            // arrives; the judgement that bounds the store is the one under the guard that
            // inserts, below.
            state::ensure_cluster_capacity(guard.clusters.len())
                .map_err(RestoreClusterFromSnapshotErrorModeled::ServiceQuotaExceededException)?;
            // A name already in use is refused as request validation here, not as a state
            // conflict: ...
            name_is_free(&guard, &cluster_name, &input.cluster_name)?;
            inherited
        };
```

and it opens the plane only afterwards, "exactly as `CreateCluster` opens one" — restore_cluster_from_snapshot.rs:255-269.

CreateCluster opens the socket first — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs:285-304:

```
        let opened = state::cluster_data_plane::open_cluster_plane(
            &*self.engine, &store, &cluster_arn, &input.auth_type,
            &input.admin_user_name, &input.admin_user_password,
        )
        .await;
        ...
        let Some(plane) = opened else {
            return Err(CreateClusterErrorModeled::InternalServerException(
                InternalServerException { message: state::DATA_PLANE_UNAVAILABLE.to_string() },
            )
            .into());
        };
```

— and only then asks the same two refusals, create_cluster.rs:326-333:

```
            state::ensure_cluster_capacity(guard.clusters.len())
                .map_err(CreateClusterErrorModeled::ServiceQuotaExceededException)?;
            if let Some(existing_arn) = guard.cluster_names.get(&cluster_name) {
                return Err(CreateClusterErrorModeled::ConflictException(
                    state::name_conflict(state::ResourceKind::Cluster, existing_arn),
                )
                .into());
            }
```

The environment in which the refusal class flips is the one `state.rs:710-720` names: "What a cluster-minting operation answers when this emulator could open no socket for the cluster's data plane at all (an emulator driven on a runtime that binds none)."

Test coverage: tests/all/restore_cluster_capacity_guard.rs exercises the quota through BOTH paths ("`RestoreClusterFromSnapshot` as well as through `CreateCluster`, end to end over HTTP", line 4) on a bindable runtime, so it pins the 402/200 outcome but not the ordering relative to the socket; tests/all/duplicate_name_conflict_wording.rs pins the 409 wording. Adding the early refusals leaves both suites' responses unchanged.

## Steps to Reproduce

1. Read services/.../src/ops/restore_cluster_from_snapshot.rs:232-253: the snapshot is resolved, then `ensure_cluster_capacity` and `name_is_free` are asked, and only then (line 261) is `open_cluster_plane` awaited.
2. Read services/.../src/ops/create_cluster.rs:285-293: `open_cluster_plane` is awaited with no prior capacity or name check.
3. Observe that create_cluster.rs:326 and :328 — the capacity guard and the `cluster_names` duplicate check — run only after the socket exists.
4. Create a cluster named `my-cluster`, then issue a second `CreateCluster` for `my-cluster` with a fresh clientToken: a port is bound and torn down before the 409 ConflictException is answered.
5. On an engine that vends no listeners (the case state.rs:711 describes), repeat that duplicate-name create: `open_cluster_plane` yields `None` and the call answers 500 InternalServerException/DATA_PLANE_UNAVAILABLE, where the same duplicate-name request to `RestoreClusterFromSnapshot` answers its 400 ValidationException before touching the socket.
