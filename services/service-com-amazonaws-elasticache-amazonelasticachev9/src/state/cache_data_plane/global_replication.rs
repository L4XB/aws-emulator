// SPDX-License-Identifier: CC0-1.0

//! Asynchronous replication between the independent regional keyspaces of a
//! global datastore. Local readers still share a keyspace with their writer.
//! The coalescing interval is an emulator scheduling choice.
//! It has no interpretation as WAN latency.
use super::{lock_keyspace, member_cluster_keyspace, SharedKeyspace};
use crate::state::{
    ComAmazonawsElasticacheAmazonelasticachev9State as Store, NodeGroupRecord, GLOBAL_ROLE_PRIMARY,
    GLOBAL_ROLE_SECONDARY, STATUS_ASSOCIATED,
};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

type State = ::engine::ServiceState<Store>;

/// Schedule an initial sync on join or a fresh copy following a local write.
/// The per-datastore queue has at most one pending job, regardless of write rate.
pub(crate) fn schedule(state: &State, group_id: &str) {
    let key = {
        let mut store = state.lock();
        let Some(id) = store
            .replication_groups
            .get(group_id)
            .and_then(|group| group.global_replication_group_id.as_deref())
        else {
            return;
        };
        let key = id.to_ascii_lowercase();
        if !store
            .global_replication_groups
            .get(&key)
            .is_some_and(|global| global.members.len() > 1)
            || !store.cache_data_planes.pending_sync.insert(key.clone())
        {
            return;
        }
        key
    };
    let state = state.clone();
    ::tokio::spawn(async move {
        ::tokio::time::sleep(Duration::from_millis(25)).await;
        // Re-resolve both ends under the control-plane lock. A detached target
        // must never be overwritten by a job queued before its disassociation.
        let mut store = state.lock();
        store.cache_data_planes.pending_sync.remove(&key);
        flush(&store, &key);
    });
}

fn shared(store: &Store, id: &str, shard: &NodeGroupRecord) -> Option<SharedKeyspace> {
    shard
        .members
        .iter()
        .find_map(|member| member_cluster_keyspace(store, id, &member.cache_cluster_id))
}

fn flush(store: &Store, key: &str) {
    let Some(global) = store.global_replication_groups.get(key) else {
        return;
    };
    let Some(primary) = global
        .primary()
        .filter(|member| member.status == STATUS_ASSOCIATED)
    else {
        return;
    };
    let Some(source) = store.replication_groups.get(&primary.replication_group_id) else {
        return;
    };
    let joined = |id: &Option<String>| {
        id.as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(key))
    };
    if source.global_member_role.as_deref() != Some(GLOBAL_ROLE_PRIMARY)
        || !joined(&source.global_replication_group_id)
        || primary.region != source.region
    {
        return;
    }
    // Match shard ranges exactly. Release the primary keyspace guard before
    // locking a destination. Region-local counters stay with their own nodes.
    let now = SystemTime::now();
    for shard in &source.node_groups {
        let Some(origin) = shared(store, &primary.replication_group_id, shard) else {
            continue;
        };
        let mut snapshot = super::keyspace::Keyspace::copied_from(&lock_keyspace(&origin));
        snapshot.expire_due(now);
        for member in &global.members {
            if member.role != GLOBAL_ROLE_SECONDARY
                || member.status != STATUS_ASSOCIATED
                || member.region == primary.region
            {
                continue;
            }
            let Some(target) = store.replication_groups.get(&member.replication_group_id) else {
                continue;
            };
            if target.global_member_role.as_deref() != Some(GLOBAL_ROLE_SECONDARY)
                || !joined(&target.global_replication_group_id)
                || target.region != member.region
                || source.node_groups.len() != target.node_groups.len()
            {
                continue;
            }
            let Some(peer) = target
                .node_groups
                .iter()
                .find(|peer| peer.slots == shard.slots)
            else {
                continue;
            };
            let Some(dest) = shared(store, &member.replication_group_id, peer) else {
                continue;
            };
            if !Arc::ptr_eq(&origin, &dest) {
                lock_keyspace(&dest).replicate_from(&snapshot);
            }
        }
    }
}
