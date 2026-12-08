// SPDX-License-Identifier: CC0-1.0

//! What the Kubernetes API a cluster publishes reports the CONTROL PLANE's records as
//! standing at.
//!
//! The RULE under test: **a cluster's Kubernetes API server reports its nodes out of the
//! control plane's own records — the instances each ACTIVE managed node group registered —
//! and every move those records are owed at an instant the clock has already passed is
//! materialised by the request that reads them. So a client that talks ONLY to that address
//! reads the same cluster as one that also polls the control plane: a node group whose create
//! has fallen due reports its nodes there, a node group whose configuration change has fallen
//! due reports them again, and a pod the cluster had nowhere to run is placed on that capacity
//! by the next request — none of it waiting for somebody to call `DescribeNodegroup`.**
//!
//! That is what a `kubectl`-style client does: it creates the node group through the AWS API
//! once and then watches the cluster through its Kubernetes endpoint alone. A move the clock
//! owes is owed at the same instant whichever API a caller reads, so making one of them the
//! only place it is settled would let a cluster lose every node it has until another caller
//! happened to look.
//!
//! The rows differ along what the rule generalises over: WHICH owed move of the control plane
//! is read through the Kubernetes API (a node group's create, and the change
//! `UpdateNodegroupConfig` makes to its taints) and WHICH Kubernetes path reads it (the node
//! collection, one node by name, and the pod that was waiting for the capacity).
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched for
//! it, and no Amazon EC2 service is mounted in this crate's harness — so the rows write them
//! into the same `NodegroupCapacity::nodes` the node-group create fills from those services,
//! through the crate's public `state` module, which is also what lets a row hold the node
//! group's record mid-move. Every call under test is a real request to the published
//! Kubernetes API address.

use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ComAmazonawsEksAwswesleyfrontendState, NodeInstance,
};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, published_cluster};
use crate::nodegroup_lifecycle::create_nodegroup_in;

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own node-group spans, and nothing here measures elapsed
/// time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again. Nothing inside the emulator sleeps for a
/// due instant, so the condition is polled rather than waited for.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The node group every case creates, and the taint one of them applies to its nodes.
const NODEGROUP: &str = "workers";
const TAINT_KEY: &str = "dedicated";
const TAINT_VALUE: &str = "batch";

/// The instance the node group registers as its node.
fn node() -> NodeInstance {
    instance("i-0f1f1f1f1f1f1f1f1", "us-west-2a", "t3.medium", "10.0.7.77")
}

/// Register `nodes` on the node group of `cluster` WITHOUT settling anything the control
/// plane is owed: the record is left exactly as the create left it, which is what a row that
/// reads an owed move through the Kubernetes API needs.
///
/// Unlike `kubernetes_cluster_resources::register_nodes`, which materialises the store's due
/// moves first, this writes the instances the Amazon EC2 services would have reported and
/// nothing else.
fn register_nodes_mid_move(
    engine: &engine::InMemoryEngine,
    cluster: &str,
    nodes: &[NodeInstance],
) {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .nodegroups
        .get_mut(&(
            REGION.to_string(),
            cluster.to_string(),
            NODEGROUP.to_string(),
        ))
        .expect("setup: the node group was created above");
    record.capacity.nodes = nodes.to_vec();
}

/// Read `path` on the cluster's published Kubernetes API address.
async fn read(config: &Kubeconfig, case: &str, path: &str) -> ApiAnswer {
    dial(config, case, "GET", path, None).await
}

/// Poll `path` on that address until `holds` answers true of the document, and answer it;
/// fail naming `what` when the deadline passes first.
///
/// Nothing but that address is called while it polls, which is the whole point of these
/// cases: the move being waited for is one the CONTROL PLANE owes.
async fn api_until(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    path: &str,
    holds: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = read(config, case, path).await;
        if answered.status == 200 && holds(&answered.body) {
            return answered.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The manifest of a pod that tolerates nothing, so the taint below keeps it off the node.
fn untolerating_pod(name: &str) -> serde_json::Value {
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": name },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": "app",
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "command": ["sh", "-c", "echo ran"],
            }],
        },
    })
}

/// RULE: a node group's CREATE is a move the clock owes, and the cluster's Kubernetes API
/// reports its nodes once that move has fallen due — read through that address alone, with no
/// call to the control plane after the create.
#[tokio::test]
async fn the_kubernetes_api_reports_the_nodes_of_a_node_group_whose_create_has_fallen_due() {
    let cluster = "settles-its-create";
    let (router, engine, config) = published_cluster(cluster).await;
    let created = create_nodegroup_in(
        &router,
        REGION,
        cluster,
        &json!({
            "nodegroupName": NODEGROUP,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateNodegroup, got {created:?}"
    );
    // The instances that node group's Auto Scaling group launched, written while its own
    // record is still the one the create left: the move to `ACTIVE` is owed, not taken.
    register_nodes_mid_move(&engine, cluster, std::slice::from_ref(&node()));
    let name = node().node_name().to_string();

    // (the case, the path a client reads the node by, what the answer must carry)
    let collection = api_until(
        &config,
        "the node collection",
        "the cluster to report the node its node group registered",
        "/api/v1/nodes",
        |body| {
            body["items"]
                .as_array()
                .is_some_and(|items| items.len() == 1)
        },
    )
    .await;
    assert_eq!(
        collection["items"][0]["metadata"]["name"],
        json!(name),
        "case \"the node collection\": expected the node the node group registered, got \
         {collection}"
    );
    let one = read(&config, "one node by name", &format!("/api/v1/nodes/{name}")).await;
    assert_eq!(
        (one.status, one.body["metadata"]["name"].clone()),
        (200, json!(name)),
        "case \"one node by name\": expected the node to be readable, got {one:?}"
    );

    // ... and the pod the cluster had nowhere to run is PLACED on that capacity, which is
    // what the same settlement makes possible for a client that creates a pod and watches it.
    let pod = dial(
        &config,
        "a pod waiting for capacity",
        "POST",
        "/api/v1/namespaces/default/pods",
        Some(&untolerating_pod("waiting")),
    )
    .await;
    assert_eq!(
        pod.status, 201,
        "case \"a pod waiting for capacity\": expected 201 from the pod create, got {pod:?}"
    );
    let placed = api_until(
        &config,
        "a pod waiting for capacity",
        "the pod to be placed on the node group's node",
        "/api/v1/namespaces/default/pods/waiting",
        |body| body["spec"]["nodeName"].is_string(),
    )
    .await;
    assert_eq!(
        placed["spec"]["nodeName"],
        json!(name),
        "case \"a pod waiting for capacity\": expected the pod on {name:?}, got {placed}"
    );
}

/// RULE: the same holds for the move `UpdateNodegroupConfig` makes — a node group whose taint
/// has been removed keeps its nodes, and the pod that taint repelled is placed on them, read
/// through the cluster's Kubernetes API with no call to the control plane after the update.
#[tokio::test]
async fn the_kubernetes_api_reports_the_nodes_of_a_node_group_whose_change_has_fallen_due() {
    let cluster = "settles-its-update";
    let (router, engine, config) = published_cluster(cluster).await;
    let created = create_nodegroup_in(
        &router,
        REGION,
        cluster,
        &json!({
            "nodegroupName": NODEGROUP,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
            "taints": [{ "key": TAINT_KEY, "value": TAINT_VALUE, "effect": "NO_SCHEDULE" }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateNodegroup, got {created:?}"
    );
    register_nodes_mid_move(&engine, cluster, std::slice::from_ref(&node()));
    let name = node().node_name().to_string();
    // The node group's own create settles through the Kubernetes API, as the case above
    // asserts; this case is about the move the UPDATE owes, so it waits for the node first.
    api_until(
        &config,
        "the tainted node group",
        "the cluster to report the node its node group registered",
        "/api/v1/nodes",
        |body| {
            body["items"]
                .as_array()
                .is_some_and(|items| items.len() == 1)
        },
    )
    .await;

    // The pod that taint REPELS: it is admitted and placed nowhere, which is what the taint
    // does to the scheduler's choice.
    let pod = dial(
        &config,
        "the untolerating pod",
        "POST",
        "/api/v1/namespaces/default/pods",
        Some(&untolerating_pod("untolerating")),
    )
    .await;
    assert_eq!(
        (pod.status, pod.body["spec"]["nodeName"].clone()),
        (201, serde_json::Value::Null),
        "case \"the untolerating pod\": expected a pod placed nowhere, got {pod:?}"
    );

    // The CHANGE: the taint is removed through the control plane, which is the last call this
    // case makes there.
    let updated = crate::wire::call(
        &router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/node-groups/{}/update-config",
            crate::wire::encode_label(cluster),
            crate::wire::encode_label(NODEGROUP)
        ),
        &json!({
            "taints": {
                "removeTaints": [
                    { "key": TAINT_KEY, "value": TAINT_VALUE, "effect": "NO_SCHEDULE" },
                ],
            },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "setup: expected 200 from UpdateNodegroupConfig, got {updated:?}"
    );

    // From here on the Kubernetes API is the only address called: the node group's nodes are
    // still the cluster's, and the pod the taint repelled is placed on one of them.
    let placed = api_until(
        &config,
        "the pod the taint repelled",
        "the pod to be placed once the taint is gone",
        "/api/v1/namespaces/default/pods/untolerating",
        |body| body["spec"]["nodeName"].is_string(),
    )
    .await;
    assert_eq!(
        placed["spec"]["nodeName"],
        json!(name),
        "case \"the pod the taint repelled\": expected the pod on {name:?}, got {placed}"
    );
    let node_read = read(&config, "the node after the change", &format!("/api/v1/nodes/{name}"))
        .await;
    assert_eq!(
        node_read.status, 200,
        "case \"the node after the change\": a node group being changed keeps its nodes, got \
         {node_read:?}"
    );
    assert_eq!(
        node_read.body["spec"]["taints"],
        json!([]),
        "case \"the node after the change\": expected the removed taint gone from the node, \
         got {node_read:?}"
    );
}
