// SPDX-License-Identifier: CC0-1.0

//! What a MediaLive Anywhere node reports about the HARDWARE it has claimed —
//! its `InstanceArn` and its logical-to-physical `NodeInterfaceMappings` — end
//! to end over the restJson1 wire.
//!
//! The rules the suites below assert, each over a TABLE that spans its class
//! rather than one recorded request:
//!
//! 1. A node's `InstanceArn` ("The ARN of the EC2 instance hosting the Node") is
//!    the member a client reads to tell a node that has claimed hardware from one
//!    that has not, so EVERY operation that reports a node reports it: present
//!    and carrying the empty string while the node hosts on no instance, never
//!    absent. `ChannelPlacementGroups` is reported the same way — present and
//!    empty while the node is "not yet associated with any groups".
//! 2. Completing a node's DEREGISTRATION releases its interface bindings: once
//!    `DeleteNode` has been accepted and the node has settled into the terminal
//!    `DEREGISTERED`, every read of it projects `NodeInterfaceMappings` as the
//!    empty list, whatever the create bound, and the cluster's listing — which
//!    reports the nodes the cluster HOLDS — no longer reports it at all. While
//!    the node is still `DEREGISTERING` it keeps them — the release is what
//!    COMPLETING the deregistration does.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted is
//! the emulator's wire behaviour rather than an internal function's return value.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{node_state, NO_INSTANCE_ARN};

use crate::node_lifecycle::{
    cluster, created, delete_node, described, described_once_in, mapping, node_id, state_updated,
    INTERFACE_MODES, ROLES,
};
use crate::node_listing::{list, summaries};
use crate::node_settings_update::update_node;

/// The node bodies both suites below span: what a create can carry — nothing at
/// all, a name, either `NodeRole` ([`ROLES`]) and zero, one or two interface
/// mappings in either `NetworkInterfaceMode` ([`INTERFACE_MODES`]) — because
/// neither rule is about any one of those members.
fn node_bodies() -> Vec<(String, Value)> {
    let mapping_sets: [(&str, Value); 3] = [
        ("no mapping", json!([])),
        (
            "one mapping",
            json!([mapping("my-inputs", "eth1", INTERFACE_MODES[0])]),
        ),
        (
            "two mappings",
            json!([
                mapping("my-inputs", "eth1", INTERFACE_MODES[0]),
                mapping("my-outputs", "ENO1234EXAMPLE", INTERFACE_MODES[1]),
            ]),
        ),
    ];

    let mut rows = Vec::new();
    for (mappings_case, mappings) in mapping_sets {
        for role in [Some(ROLES[0]), Some(ROLES[1]), None] {
            let mut body = json!({ "name": format!("node-{mappings_case}-{role:?}") });
            if let Some(role) = role {
                body["role"] = json!(role);
            }
            if !mappings.as_array().is_some_and(Vec::is_empty) {
                body["nodeInterfaceMappings"] = mappings.clone();
            }
            rows.push((format!("{mappings_case}, role {role:?}"), body));
        }
    }
    // A create that names nothing at all but the cluster it is addressed to.
    rows.push(("no member at all".to_string(), json!({})));
    rows
}

/// Assert that one node-shaped response reports the hardware members the way the
/// model's node shape carries them: `InstanceArn` present and empty, and
/// `ChannelPlacementGroups` present as a list.
fn assert_reports_no_claimed_hardware(case: &str, reader: &str, node: &Value) {
    assert_eq!(
        node["instanceArn"],
        json!(NO_INSTANCE_ARN),
        "case {case:?}: expected {reader} to report an empty instanceArn for a node that \
         hosts on no instance, got {:?}",
        node["instanceArn"]
    );
    assert!(
        node.get("instanceArn").is_some(),
        "case {case:?}: expected {reader} to carry the instanceArn member at all, got {node}"
    );
    assert_eq!(
        node["channelPlacementGroups"],
        json!([]),
        "case {case:?}: expected {reader} to report an empty channelPlacementGroups for a \
         node in no group, got {:?}",
        node["channelPlacementGroups"]
    );
}

/// Rule 1: every operation that reports a node reports its `InstanceArn`, empty
/// while the node hosts on no EC2 instance, and its `ChannelPlacementGroups`,
/// empty while it is in no group.
#[tokio::test]
async fn every_node_reader_reports_the_hardware_members() {
    for (case, body) in node_bodies() {
        let (router, cluster_id) = medialive_cluster().await;
        let router = &router;

        // The create's own response ...
        let node = created(router, &case, &cluster_id, body).await;
        let id = node_id(&case, &node);
        assert_reports_no_claimed_hardware(&case, "CreateNode", &node);

        // ... the read of that node ...
        assert_reports_no_claimed_hardware(
            &case,
            "DescribeNode",
            &described(router, &case, &cluster_id, &id).await,
        );

        // ... every entry of the cluster's listing ...
        let (status, page) = list(router, &cluster_id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListNodes: expected 200, got {status}: {page}"
        );
        for summary in summaries(&case, &page) {
            assert_reports_no_claimed_hardware(&case, "ListNodes", &summary);
        }

        // ... the two writes that answer with the node they wrote ...
        assert_reports_no_claimed_hardware(
            &case,
            "UpdateNodeState",
            &state_updated(router, &case, &cluster_id, &id, Some(node_state::ACTIVE)).await,
        );
        let (status, renamed) = update_node(
            router,
            &cluster_id,
            &id,
            json!({ "name": format!("renamed-{id}") }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: UpdateNode: expected 201, got {status}: {renamed}"
        );
        assert_reports_no_claimed_hardware(&case, "UpdateNode", &renamed);

        // ... and the delete's acceptance.
        let (status, deleting) = delete_node(router, &cluster_id, &id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: DeleteNode: expected 202, got {status}: {deleting}"
        );
        assert_reports_no_claimed_hardware(&case, "DeleteNode", &deleting);
    }
}

/// Rule 2: a node that has completed its deregistration holds no interface
/// bindings, so every later read reports `NodeInterfaceMappings` as the empty
/// list — while a node still `DEREGISTERING` reports the bindings it was created
/// with.
#[tokio::test]
async fn a_deregistered_node_has_released_its_interface_bindings() {
    for (case, body) in node_bodies() {
        let (router, cluster_id) = medialive_cluster().await;
        let router = &router;

        let node = created(router, &case, &cluster_id, body.clone()).await;
        let id = node_id(&case, &node);
        let bound = body
            .get("nodeInterfaceMappings")
            .cloned()
            .unwrap_or_else(|| json!([]));
        assert_eq!(
            node["nodeInterfaceMappings"], bound,
            "case {case:?}: expected the create to bind the mappings it carried, got {:?}",
            node["nodeInterfaceMappings"]
        );

        // The acceptance has not released anything yet: the node is on its way
        // out, not out.
        let (status, deleting) = delete_node(router, &cluster_id, &id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: DeleteNode: expected 202, got {status}: {deleting}"
        );
        assert_eq!(
            deleting["state"],
            json!(node_state::DEREGISTERING),
            "case {case:?}: expected the delete to be accepted into DEREGISTERING, got {:?}",
            deleting["state"]
        );
        assert_eq!(
            deleting["nodeInterfaceMappings"], bound,
            "case {case:?}: expected a deregistering node to still hold its bindings, got {:?}",
            deleting["nodeInterfaceMappings"]
        );

        // Once the deregistration has come due the bindings are gone, from every
        // read of the node: the describe and the delete repeated on the terminal
        // node. The cluster's listing reports the nodes it HOLDS, and a node that
        // has completed its deregistration is not one of them.
        let settled =
            described_once_in(router, &case, &cluster_id, &id, node_state::DEREGISTERED).await;
        let (status, page) = list(router, &cluster_id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListNodes: expected 200, got {status}: {page}"
        );
        assert!(
            summaries(&case, &page).is_empty(),
            "case {case:?}: expected the deregistered node to have left the cluster's listing, \
             got {page}"
        );
        let (status, repeated) = delete_node(router, &cluster_id, &id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: a repeated DeleteNode: expected 202, got {status}: {repeated}"
        );

        let readers = [
            ("DescribeNode", settled.clone()),
            ("a repeated DeleteNode", repeated),
        ];
        for (reader, read) in readers {
            assert_eq!(
                read["nodeInterfaceMappings"],
                json!([]),
                "case {case:?}: expected {reader} to report a deregistered node's bindings as \
                 released, got {:?}",
                read["nodeInterfaceMappings"]
            );
            // Releasing the bindings is all it releases: the node is still the
            // one that was created, under the id it was minted with.
            assert_eq!(
                read["id"], node["id"],
                "case {case:?}: expected {reader} to report the same node, got {read}"
            );
            assert_eq!(
                read["arn"], node["arn"],
                "case {case:?}: expected {reader} to report the same ARN, got {read}"
            );
            assert_eq!(
                read["name"], node["name"],
                "case {case:?}: expected {reader} to report the same name, got {read}"
            );
            assert_eq!(
                read["role"], node["role"],
                "case {case:?}: expected {reader} to report the same role, got {read}"
            );
        }

        // And the release is in the STORE: a later reader sees it too.
        assert_eq!(
            described(router, &case, &cluster_id, &id).await,
            settled,
            "case {case:?}: expected a second read to report the same released node"
        );
    }
}

/// One emulator with one cluster in it, which is what a node is created in.
async fn medialive_cluster() -> (crate::wire::Medialive, String) {
    let router = crate::wire::medialive();
    let cluster_id = cluster(&router, "node-hardware").await;
    (router, cluster_id)
}
