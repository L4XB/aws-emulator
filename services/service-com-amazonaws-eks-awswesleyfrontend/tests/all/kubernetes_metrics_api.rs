// SPDX-License-Identifier: CC0-1.0

//! The `metrics.k8s.io` API a cluster serves while it runs the METRICS SERVER add-on,
//! read through the address the cluster publishes for its Kubernetes API server.
//!
//! The RULE under test: **the metrics API is served by the `metrics-server` add-on — a
//! cluster that runs it serves the group, its discovery documents and the usage of its
//! pods and nodes, and a cluster that does not serves no such path at all — and the
//! figure reported for a container is the reservation it HOLDS on its node: the
//! `resources.requests` of a container whose program is running, and nothing for one that
//! has not been started or has ended. A node's usage is the usage of the pods placed on
//! it, added up.**
//!
//! That is the path every autoscaling client walks before it creates a
//! `HorizontalPodAutoscaler`: `kubectl top` and the metrics client read it, and a cluster
//! that answers nothing there leaves such a client waiting rather than told.
//!
//! The rows differ along what the rule generalises over: whether the cluster runs the
//! add-on at all, which resource is addressed (the pods of one namespace, one pod, the
//! nodes, one node), and what the measured container declares (both resources, one of
//! them, none at all).

use std::time::{Duration, Instant};

use serde_json::json;

use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own add-on install and pod-start spans, and nothing
/// here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The add-on that serves the metrics API, as the catalog publishes it.
const METRICS_SERVER: &str = "metrics-server";

/// The namespace the pods of this suite live in, and the node group that runs them.
const NAMESPACE: &str = "default";
const NODEGROUP: &str = "metered";
const NODE_ADDRESS: &str = "10.0.1.31";

/// The path the group's documents are read under.
const GROUP_PATH: &str = "/apis/metrics.k8s.io/v1beta1";

/// The pods the figures are read for, and what each one's container reserves.
const BOTH_RESOURCES_POD: &str = "metered-both";
const ONE_RESOURCE_POD: &str = "metered-cpu-only";
const NOTHING_POD: &str = "metered-nothing";

#[tokio::test]
async fn the_metrics_api_is_served_by_the_add_on_that_serves_it() {
    let cluster = "k8s-metrics";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, NODEGROUP).await;
    register_nodes(
        &engine,
        cluster,
        NODEGROUP,
        std::slice::from_ref(&instance(
            "i-0metrics00000000",
            &format!("{REGION}a"),
            "t3.medium",
            NODE_ADDRESS,
        )),
    );

    // A cluster that does not run the add-on holds no figures, so there is nothing to
    // read under the group — while the group's own documents are discoverable either way,
    // because a client resolves a group once and caches what it resolved.
    for path in [
        &format!("{GROUP_PATH}/namespaces/{NAMESPACE}/pods"),
        &format!("{GROUP_PATH}/nodes"),
    ] {
        let read = dial(&config, "no add-on", "GET", path, None).await;
        assert_eq!(
            read.status, 404,
            "case \"no add-on\": {path:?} must hold no figure on a cluster that does not \
             run the add-on, got {read:?}"
        );
    }
    for path in ["/apis/metrics.k8s.io", GROUP_PATH] {
        let read = dial(&config, "no add-on", "GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case \"no add-on\": {path:?} must be discoverable, got {read:?}"
        );
    }
    let groups = dial(&config, "no add-on", "GET", "/apis", None).await;
    assert!(
        group_names(&groups).iter().any(|name| name == "metrics.k8s.io"),
        "case \"no add-on\": the group must be discoverable, got {groups:?}"
    );

    // The add-on, installed and waited for the way a client installs one.
    let created = create_addon(
        &router,
        cluster,
        &json!({ "addonName": METRICS_SERVER, "resolveConflicts": "OVERWRITE" }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: the metrics server add-on must be created, got {created:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_addon(&router, cluster, METRICS_SERVER).await;
        if described.body["addon"]["status"] == json!("ACTIVE") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the add-on never reported ACTIVE; the last answer was {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The add-on's own WORKLOAD: the add-on installs a Deployment of its own, and a
    // client that waits for the metrics path waits for that workload to be available.
    // Beside it, the REGISTRATION of the aggregated API, which is what a client reads to
    // find out whether that path works at all.
    let registered = dial(
        &config,
        "the aggregated registration",
        "GET",
        "/apis/apiregistration.k8s.io/v1/apiservices/v1beta1.metrics.k8s.io",
        None,
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "case \"the aggregated registration\": a cluster that runs the add-on registers \
         its API, got {registered:?}"
    );
    assert_eq!(
        registered.body["status"]["conditions"][0]["status"],
        json!("True"),
        "case \"the aggregated registration\": it must report a server that answers, got \
         {registered:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    let installed = loop {
        let read = dial(
            &config,
            "the add-on's own workload",
            "GET",
            &format!("/apis/apps/v1/namespaces/kube-system/deployments/{METRICS_SERVER}"),
            None,
        )
        .await;
        if read.body["status"]["availableReplicas"].as_u64().unwrap_or_default() > 0 {
            break read;
        }
        assert!(
            Instant::now() < deadline,
            "case \"the add-on's own workload\": expected the add-on's Deployment to \
             become available; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        installed.body["status"]["observedGeneration"],
        installed.body["metadata"]["generation"],
        "case \"the add-on's own workload\": its controller must have observed its own \
         spec, got {installed:?}"
    );

    // The pods whose usage is read: a container that reserves both resources, one that
    // reserves one of them, and one that reserves nothing at all. Each runs a server in
    // the foreground, so its program is running when the figures are taken.
    let rows: &[(&str, serde_json::Value, &str, &str)] = &[
        (
            BOTH_RESOURCES_POD,
            json!({ "requests": { "cpu": "250m", "memory": "64Mi" } }),
            "250m",
            "64Mi",
        ),
        (
            ONE_RESOURCE_POD,
            json!({ "requests": { "cpu": "100m" } }),
            "100m",
            "0",
        ),
        (NOTHING_POD, json!({}), "0", "0"),
    ];
    for (pod, resources, _, _) in rows {
        let created = dial(
            &config,
            pod,
            "POST",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
            Some(&json!({
                "metadata": { "name": pod },
                "spec": {
                    "containers": [{
                        "name": "app",
                        "image": "registry.example.com/probe:1",
                        "command": ["httpd", "-f", "-p", "8080", "-h", "/www"],
                        "resources": resources,
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {pod:?}: the pod must be created, got {created:?}"
        );
    }
    // The figures are read off the run state the pods report, so the cases wait for the
    // containers to be running — the condition, re-read until it holds.
    for (pod, _, _, _) in rows {
        let running = pod_until(&config, pod, |read| {
            read.body["status"]["phase"] == json!("Running")
        })
        .await;
        assert_eq!(
            running.body["status"]["phase"],
            json!("Running"),
            "case {pod:?}: expected the pod to run, got {running:?}"
        );
    }

    // The group is now served: its discovery documents, and the figures themselves.
    let groups = dial(&config, "with the add-on", "GET", "/apis", None).await;
    assert!(
        group_names(&groups).iter().any(|name| name == "metrics.k8s.io"),
        "case \"with the add-on\": the group must be listed, got {groups:?}"
    );
    let resources = dial(&config, "with the add-on", "GET", GROUP_PATH, None).await;
    assert_eq!(
        resources.body["resources"]
            .as_array()
            .map(|held| held
                .iter()
                .filter_map(|resource| resource["name"].as_str())
                .collect::<Vec<&str>>()),
        Some(vec!["nodes", "pods"]),
        "case \"with the add-on\": the group serves its two resources, got {resources:?}"
    );

    let listed = dial(
        &config,
        "the pods of a namespace",
        "GET",
        &format!("{GROUP_PATH}/namespaces/{NAMESPACE}/pods"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case \"the pods of a namespace\": expected the figures, got {listed:?}"
    );
    assert_eq!(
        listed.body["kind"],
        json!("PodMetricsList"),
        "case \"the pods of a namespace\": the list is a PodMetricsList, got {listed:?}"
    );
    assert_eq!(
        listed.body["apiVersion"],
        json!("metrics.k8s.io/v1beta1"),
        "case \"the pods of a namespace\": the list is an object of its own group, got \
         {listed:?}"
    );
    for (pod, _, cpu, memory) in rows {
        let read = dial(
            &config,
            pod,
            "GET",
            &format!("{GROUP_PATH}/namespaces/{NAMESPACE}/pods/{pod}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {pod:?}: expected the pod's figures, got {read:?}"
        );
        assert_eq!(
            read.body["containers"][0]["usage"]["cpu"],
            json!(cpu),
            "case {pod:?}: expected cpu {cpu:?}, got {read:?}"
        );
        assert_eq!(
            read.body["containers"][0]["usage"]["memory"],
            json!(memory),
            "case {pod:?}: expected memory {memory:?}, got {read:?}"
        );
        // The same figures are in the collection, so a client that lists and a client
        // that reads one pod are told the same thing.
        let in_list = listed.body["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["metadata"]["name"] == json!(pod))
            })
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        assert_eq!(
            in_list["containers"][0]["usage"]["cpu"],
            json!(cpu),
            "case {pod:?}: the collection reports the same cpu figure, got {in_list:?}"
        );
    }

    // The node's usage is the usage of the pods placed on it, added up: the two
    // containers that reserve cpu, and the memory of the one that reserves it.
    let node = format!("ip-{}.{REGION}.compute.internal", NODE_ADDRESS.replace('.', "-"));
    let read = dial(
        &config,
        "one node",
        "GET",
        &format!("{GROUP_PATH}/nodes/{node}"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case \"one node\": expected the node's figures, got {read:?}"
    );
    assert_eq!(
        read.body["usage"]["cpu"],
        json!("350m"),
        "case \"one node\": expected the pods' reservations added up, got {read:?}"
    );
    assert_eq!(
        read.body["usage"]["memory"],
        json!("64Mi"),
        "case \"one node\": expected the pods' reservations added up, got {read:?}"
    );
    let nodes = dial(&config, "the nodes", "GET", &format!("{GROUP_PATH}/nodes"), None).await;
    assert_eq!(
        nodes.body["kind"],
        json!("NodeMetricsList"),
        "case \"the nodes\": the list is a NodeMetricsList, got {nodes:?}"
    );
    assert_eq!(
        nodes.body["items"][0]["metadata"]["name"],
        json!(node),
        "case \"the nodes\": the list carries the cluster's own node, got {nodes:?}"
    );
    // A node the cluster does not hold has no figures, and a verb that would write one is
    // not served.
    let absent = dial(
        &config,
        "a node the cluster does not hold",
        "GET",
        &format!("{GROUP_PATH}/nodes/ip-10-9-9-9.{REGION}.compute.internal"),
        None,
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "case \"a node the cluster does not hold\": expected it not found, got {absent:?}"
    );
    let written = dial(
        &config,
        "a write of a figure",
        "POST",
        &format!("{GROUP_PATH}/namespaces/{NAMESPACE}/pods"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        written.status, 405,
        "case \"a write of a figure\": the group serves reads only, got {written:?}"
    );
}

/// The names the `APIGroupList` at `/apis` carries.
fn group_names(answer: &ApiAnswer) -> Vec<String> {
    answer.body["groups"]
        .as_array()
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| group["name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Poll the pod `pod` until `holds` answers true, and answer the last read.
async fn pod_until(
    config: &Kubeconfig,
    pod: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            pod,
            "GET",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {pod:?}: expected the pod to run; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
