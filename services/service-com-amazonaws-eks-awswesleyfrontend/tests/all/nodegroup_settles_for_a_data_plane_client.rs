// SPDX-License-Identifier: CC0-1.0

//! A managed node group settles for a client that, after creating it, speaks only to
//! the address its cluster published for the Kubernetes API.
//!
//! The RULE under test: **a managed node group's move out of the transient status its
//! create reports (`Nodegroup$status`, the `NodegroupStatus` enum over `CREATING |
//! ACTIVE | UPDATING | DELETING | CREATE_FAILED | DELETE_FAILED | DEGRADED`) is owed by
//! the CLOCK from that create alone. No further call about the node group brings it
//! forward and none is needed for it to happen, so a client that only watches the
//! cluster's own Kubernetes API observes, without asking the control plane anything,
//! one node per instance the group holds carrying `{type: Ready, status: "True"}` and
//! the workload it submitted placed on that capacity and run to a terminal phase — and
//! when that client finally does read the node group, the control plane reports it in a
//! TERMINAL status with its health issue list published (`Nodegroup$health`, "the
//! health status of the node group"), so `settled` is distinguishable from `still
//! coming up` and from `will never come up`.**
//!
//! That is the order a deploy-and-run client meets it in — a stack or a command-line
//! tool creates the node group once and then waits on `kubectl get nodes` and on its
//! pod, never polling `DescribeNodegroup` again — so a node group whose settlement only
//! happened where somebody asked about the node group would leave such a client waiting
//! for capacity that never arrives.
//!
//! The rows differ along what the rule generalises over: how many instances the node
//! group holds (which decides how many nodes the cluster serves) and WHEN the client
//! submits its workload relative to that capacity existing — after the first node
//! reports Ready, and before any node exists at all.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched
//! for it, and no Amazon EC2 service is mounted in this crate's harness — so the rows
//! write them into the same `NodegroupCapacity::nodes` the node-group create fills from
//! those services, through the helper `kubernetes_cluster_resources.rs` already owns.
//! Every call under test is a real request: the create over the shared wire harness, and
//! one HTTP/1.1 exchange on the address the cluster published for everything after it.
//! Every wait is for a CONDITION, re-read until it holds or a generous deadline passes;
//! nothing here measures elapsed time or sleeps a span out.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::{STATUS_ACTIVE, STATUS_CREATING};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};

/// How long a polled condition is given before the case fails. Generous: what is waited
/// out are the service's own node-group, pod-start and container-run spans, and nothing
/// here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again. Nothing inside the emulator sleeps
/// for a due instant, so the condition is polled rather than waited for.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The container every pod of this suite declares, and the one-shot program it runs: it
/// writes a line and exits zero under the policy that restarts nothing, so the pod
/// reaches the terminal phase a client waits for.
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The image the pod declares: a reference no registry this emulator holds answers for,
/// so nothing is decided about the PULL and what is under test is the capacity the pod
/// was placed on.
const IMAGE: &str = "registry.example.com/data-plane-probe:1";

/// One instance an Auto Scaling group launched for a node group, as
/// `(instance id, Availability Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// When the client submits its workload, relative to the capacity existing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Submitted {
    /// After the cluster reports a Ready node, which is what a client that waits for
    /// capacity first does.
    OnceCapacityIsReady,
    /// Straight after the create, while the node group is still coming up and the
    /// cluster has nowhere to run it.
    BeforeAnyCapacityExists,
}

/// One row: the node group, the instances its Auto Scaling group holds, the pod the
/// client runs on them, and when it submits that pod.
struct Row {
    case: &'static str,
    nodegroup: &'static str,
    pod: &'static str,
    launched: &'static [Launched],
    submitted: Submitted,
}

/// The rows. They differ along how many instances the group holds and when the client
/// submits the workload, which is what the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "one instance, the workload submitted once a node reports Ready",
        nodegroup: "data-plane-one",
        pod: "probe-after",
        launched: &[("i-0dd44444dd44444dd", "us-west-2a", "t3.medium", "10.0.4.41")],
        submitted: Submitted::OnceCapacityIsReady,
    },
    Row {
        case: "two instances in two zones, the workload submitted before any node exists",
        nodegroup: "data-plane-two",
        pod: "probe-before",
        launched: &[
            ("i-0ee55555ee55555ee", "us-west-2b", "m5.large", "10.0.5.52"),
            ("i-0ff66666ff66666ff", "us-west-2c", "t3.large", "10.0.6.63"),
        ],
        submitted: Submitted::BeforeAnyCapacityExists,
    },
];

/// The manifest of the pod a row runs.
fn manifest(row: &Row) -> Value {
    json!({
        "metadata": { "name": row.pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": PROGRAM,
            }],
        },
    })
}

/// Read `path` on the cluster's published Kubernetes API address until `holds` answers
/// true of the answer, and answer the last read; fail naming `what` when the deadline
/// passes first.
///
/// Nothing but that address is called while it polls, which is the point of this suite:
/// the move being waited for is one the CONTROL PLANE owes.
async fn api_until(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    path: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(config, case, "GET", path, None).await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `node` carries the condition a client waits on: `{type: Ready, status:
/// "True"}`.
fn is_ready(node: &Value) -> bool {
    node["status"]["conditions"]
        .as_array()
        .is_some_and(|conditions| {
            conditions.iter().any(|condition| {
                condition["type"] == json!("Ready") && condition["status"] == json!("True")
            })
        })
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the node group settles, its instances become Ready nodes
// and the client's workload runs on them, with no call about the node group between its
// create and the verdict.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_node_group_settles_and_runs_a_workload_for_a_client_that_never_polls_it() {
    for row in ROWS {
        let Row {
            case,
            nodegroup,
            pod,
            launched,
            submitted,
        } = row;
        let cluster = format!("{nodegroup}-cluster");
        let (router, engine, config) = published_cluster(&cluster).await;

        // The ONE call this client makes about the node group until the verdict below.
        let created =
            create_nodegroup_in(&router, REGION, &cluster, &minimal_request(nodegroup)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status a client polls on, got \
             {created:?}"
        );

        let instances: Vec<_> = launched
            .iter()
            .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
            .collect();
        let names: Vec<String> = instances
            .iter()
            .map(|held| held.node_name().to_string())
            .collect();
        // The instances the group's Auto Scaling group launched for it, as the services
        // that own them report them. They are capacity, not a settled node group: the
        // move the clock owes is what turns them into the cluster's nodes.
        register_nodes(&engine, &cluster, nodegroup, &instances);

        if *submitted == Submitted::BeforeAnyCapacityExists {
            let admitted = dial(
                &config,
                case,
                "POST",
                "/api/v1/namespaces/default/pods",
                Some(&manifest(row)),
            )
            .await;
            assert_eq!(
                admitted.status, 201,
                "case {case:?}: a cluster with nowhere to run a pod still admits it, got \
                 {admitted:?}"
            );
        }

        // The capacity, as the client sees it: one Ready node per instance the group
        // holds, reached by looking again at the cluster's own API and nowhere else.
        let listed = api_until(
            &config,
            case,
            "the cluster to serve a Ready node for every instance the node group holds",
            "/api/v1/nodes",
            |read| {
                read.status == 200
                    && read.body["items"]
                        .as_array()
                        .is_some_and(|items| items.len() == names.len())
                    && read.body["items"]
                        .as_array()
                        .is_some_and(|items| items.iter().all(is_ready))
            },
        )
        .await;
        let served: Vec<String> = listed.body["items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|node| node["metadata"]["name"].as_str().map(str::to_string))
            .collect();
        for name in &names {
            assert!(
                served.contains(name),
                "case {case:?}: expected the node {name:?} among the cluster's nodes, got \
                 {served:?}"
            );
        }

        if *submitted == Submitted::OnceCapacityIsReady {
            let admitted = dial(
                &config,
                case,
                "POST",
                "/api/v1/namespaces/default/pods",
                Some(&manifest(row)),
            )
            .await;
            assert_eq!(
                admitted.status, 201,
                "case {case:?}: expected 201 from the pod create, got {admitted:?}"
            );
        }

        // The workload runs on that capacity to a terminal phase, which is the verdict
        // the client was waiting for.
        let concluded = pod_until(&config, case, pod, "the pod to reach a terminal phase", |read| {
            read.body["status"]["phase"] == json!("Succeeded")
                || read.body["status"]["phase"] == json!("Failed")
        })
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: a pod whose one container exited zero succeeded, got {concluded:?}"
        );
        let placed = concluded.body["spec"]["nodeName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            names.contains(&placed),
            "case {case:?}: expected the pod on one of the node group's own nodes {names:?}, got \
             {placed:?}"
        );

        // Only NOW is the node group asked about, and the control plane reports the
        // terminal status and the health issue list a client tells a settled node group
        // from one that will never settle by.
        let settled = describe_nodegroup(&router, &cluster, nodegroup).await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group reached a terminal status with nothing polling it, \
             got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["health"]["issues"],
            json!([]),
            "case {case:?}: a node group that came up publishes an empty issue list, got \
             {settled:?}"
        );
        // And reading it does not move it on: the status a client reads is the one the
        // clock settled on, however often it looks.
        let again = describe_nodegroup(&router, &cluster, nodegroup).await;
        assert_eq!(
            again.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the terminal status stands on a second read, got {again:?}"
        );
    }
}
