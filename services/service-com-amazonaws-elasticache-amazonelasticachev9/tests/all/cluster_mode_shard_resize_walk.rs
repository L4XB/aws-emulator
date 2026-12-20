// SPDX-License-Identifier: CC0-1.0

//! The whole walk a capacity-change client drives over a cluster-mode-enabled replication group
//! placed in a cache subnet group: create, settle, reshard, settle, and tear the two resources back
//! down again.
//!
//! RULE: every status change this service only BEGINS is owed by the clock alone, so each phase a
//! client polls for is reached and observable without a further mutating call — a created group
//! settles `available`, a `ModifyReplicationGroupShardConfiguration` answers with the group
//! `modifying` and then settles `available` holding exactly the `NodeGroupCount` it was asked for,
//! and a `DeleteReplicationGroup` carries the group AND the member clusters of every shard it ended
//! up with away, so the cache subnet group those members were placed in stops being in use.
//!
//! The rows span what the rule generalises over: the shard count the group is created with, the
//! replica count its shards carry, the DIRECTION of the reshard (grown, and shrunk from either
//! side of the selection — `NodeGroupsToRetain` and `NodeGroupsToRemove`) and the shard count it
//! ends up with.
//!
//! Every assertion goes over the wire through the production router; nothing reaches into the
//! service's state to make a phase true. Nothing sleeps for a span and nothing asserts on the wall
//! clock: each phase is reached by LOOKING AGAIN ([`crate::harness::poll_until`], under a generous
//! deadline).

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
// The sentence this service refuses a cache subnet group a replication group is still placed in
// with is stated once, by the sibling suite that pins that class's wording.
use crate::cache_subnet_group_delete::in_use_message;
use crate::harness::{
    params, poll_replication_group_available, poll_until, Emulator, REGION, TEST_NODE_TYPE,
};

/// One walk: the group's starting shape and the reshard driven over it.
struct Row {
    case: &'static str,
    /// The `NumNodeGroups` the create asks for.
    created_shards: usize,
    /// The `ReplicasPerNodeGroup` each of those shards carries.
    replicas: &'static str,
    /// The `NodeGroupCount` the reshard asks for, which is what the group must then hold.
    resharded_shards: usize,
    /// The pairs the reshard sends beside `ReplicationGroupId`, `NodeGroupCount` and
    /// `ApplyImmediately`.
    extra: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "two shards without replicas, grown to three",
        created_shards: 2,
        replicas: "0",
        resharded_shards: 3,
        extra: &[],
    },
    Row {
        case: "three shards with a replica each, shrunk to two by naming the shards to retain",
        created_shards: 3,
        replicas: "1",
        resharded_shards: 2,
        extra: &[
            ("NodeGroupsToRetain.NodeGroupToRetain.1", "0001"),
            ("NodeGroupsToRetain.NodeGroupToRetain.2", "0003"),
        ],
    },
    Row {
        case: "two shards with a replica each, shrunk to one by naming the shard to remove",
        created_shards: 2,
        replicas: "1",
        resharded_shards: 1,
        extra: &[("NodeGroupsToRemove.NodeGroupToRemove.1", "0002")],
    },
];

#[tokio::test]
async fn the_create_reshard_and_teardown_walk_converges_for_a_polling_client() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;

    for (index, row) in ROWS.iter().enumerate() {
        let subnet_group = format!("resize-walk-{index}");
        let group = format!("resize-walk-group-{index}");

        let placed = emulator
            .call(
                "CreateCacheSubnetGroup",
                &subnet_group_params(&subnet_group, "a group this walk places members in", &subnets),
            )
            .await;
        assert_eq!(
            placed.status, 200,
            "case {:?}: CreateCacheSubnetGroup must answer 200, got {} {}",
            row.case, placed.status, placed.body
        );

        let mut create = params(&[
            ("ReplicationGroupId", group.as_str()),
            ("ReplicationGroupDescription", "a group this walk reshards"),
            ("Engine", "redis"),
            ("CacheNodeType", TEST_NODE_TYPE),
            ("AutomaticFailoverEnabled", "true"),
            ("CacheSubnetGroupName", subnet_group.as_str()),
            ("ReplicasPerNodeGroup", row.replicas),
            ("Tags.Tag.1.Key", "scenario"),
            ("Tags.Tag.1.Value", "state-machine"),
        ]);
        create.push((
            "NumNodeGroups".to_string(),
            row.created_shards.to_string(),
        ));
        let created = emulator.call("CreateReplicationGroup", &create).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
            row.case, created.status, created.body
        );

        // The created group SETTLES, holding exactly the shards the create asked for.
        let settled = poll_replication_group_available(&emulator, row.case, &group).await;
        let shards = settled.all("NodeGroups/NodeGroup/NodeGroupId");
        assert_eq!(
            shards.len(),
            row.created_shards,
            "case {:?}: the created group must hold {} shards, got {shards:?}",
            row.case,
            row.created_shards
        );

        // The reshard's OWN answer reports the group in the transient status the work it began
        // leaves it in, under the id the request named.
        let mut request = params(&[
            ("ReplicationGroupId", group.as_str()),
            ("ApplyImmediately", "true"),
        ]);
        request.push((
            "NodeGroupCount".to_string(),
            row.resharded_shards.to_string(),
        ));
        request.extend(params(row.extra));
        let resharded = emulator
            .call("ModifyReplicationGroupShardConfiguration", &request)
            .await;
        assert_eq!(
            resharded.status, 200,
            "case {:?}: the reshard must answer 200, got {} {}",
            row.case, resharded.status, resharded.body
        );
        assert_eq!(
            resharded.text("ReplicationGroup/ReplicationGroupId"),
            Some(group.as_str()),
            "case {:?}: the reshard must answer for the group it was asked about, got {}",
            row.case,
            resharded.body
        );
        assert_eq!(
            resharded.text("ReplicationGroup/Status"),
            Some(state::STATUS_MODIFYING),
            "case {:?}: the reshard's own answer must report the group modifying, got {}",
            row.case,
            resharded.body
        );

        // And the group settles back, holding the shard count the reshard asked for.
        let reshaped = poll_until(
            &emulator,
            REGION,
            row.case,
            &format!("the reshard settling at {} shards", row.resharded_shards),
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", group.as_str())]),
            |reply| {
                reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE)
                    && reply.all("NodeGroups/NodeGroup/NodeGroupId").len() == row.resharded_shards
            },
        )
        .await;
        let shards = reshaped.all("NodeGroups/NodeGroup/NodeGroupId");
        assert_eq!(
            shards.len(),
            row.resharded_shards,
            "case {:?}: the resharded group must hold the {} shards it was asked for, got \
             {shards:?}",
            row.case,
            row.resharded_shards
        );

        // The teardown. While the group is still there the cache subnet group its members are
        // placed in cannot be deleted, so the release below is the group's departure rather than
        // an association this service never enforced.
        let held = emulator
            .call(
                "DeleteCacheSubnetGroup",
                &params(&[("CacheSubnetGroupName", subnet_group.as_str())]),
            )
            .await;
        assert_eq!(
            held.error_code(),
            "CacheSubnetGroupInUse",
            "case {:?}: the subnet group the resharded group is placed in must be refused as in \
             use, got {} {}",
            row.case,
            held.status,
            held.body
        );
        assert_eq!(
            held.error_message(),
            in_use_message(&subnet_group),
            "case {:?}: expected the in-use sentence for {subnet_group:?}, got {}",
            row.case,
            held.body
        );

        // The group's delete is accepted on the settled group, and the members of the shards it
        // ended up with go with it — so the subnet group they were placed in stops being in use,
        // which a client reaches by looking again.
        let deleted = poll_until(
            &emulator,
            REGION,
            row.case,
            "the settled group admitting its delete",
            "DeleteReplicationGroup",
            &params(&[("ReplicationGroupId", group.as_str())]),
            |reply| reply.status == 200,
        )
        .await;
        assert_eq!(
            deleted.text("ReplicationGroup/Status"),
            Some(state::STATUS_DELETING),
            "case {:?}: the delete must answer with the group deleting, got {}",
            row.case,
            deleted.body
        );
        let released = poll_until(
            &emulator,
            REGION,
            row.case,
            "the cache subnet group being released by the group placed in it",
            "DeleteCacheSubnetGroup",
            &params(&[("CacheSubnetGroupName", subnet_group.as_str())]),
            |reply| reply.status == 200,
        )
        .await;
        assert_eq!(
            released.status, 200,
            "case {:?}: the cache subnet group must be deletable once the group is gone, got {} {}",
            row.case, released.status, released.body
        );
    }
}
