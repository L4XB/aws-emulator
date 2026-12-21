// SPDX-License-Identifier: CC0-1.0

//! The `metrics.k8s.io` API a cluster serves while it runs the METRICS SERVER add-on: the
//! resource usage of its pods and of its nodes, which is what a client reads with
//! `kubectl top` and what the autoscaler's own controller measures.
//!
//! # The rule this module implements
//!
//! The metrics API is not part of the Kubernetes API server: it is served by an add-on.
//! "Metrics Server is a scalable, efficient source of container resource metrics … Metrics
//! Server offers … the metrics API" and "the Metrics API … is only available if the
//! metrics-server add-on is deployed in the cluster" — so a cluster that runs the add-on
//! Amazon EKS publishes as `metrics-server` serves the group, and a cluster that does not
//! serves no such path at all. That is exactly what a client observes: `kubectl top` on a
//! cluster without it reports the API as unavailable, while on a cluster with it the same
//! command answers a row per pod.
//!
//! What the group answers is `PodMetrics` — "resource usage metrics of a pod", one entry
//! per container of it — and `NodeMetrics`, the usage of a node, each carrying the
//! `timestamp` the figures were taken at and the `window` they were taken over.
//!
//! # What is measured, and what is not claimed
//!
//! The figures are the cluster's OWN, read off what it observed its containers do and
//! hold — the ONE reading of a container's usage this cluster takes
//! ([`super::kubernetes_container_usage`], which the autoscaler's own controller acts on,
//! so a client that reads a container's metrics and a client that reads its autoscaler's
//! `currentMetrics` are told the same thing): the memory a running container occupies is
//! what its `resources.requests` reserved for it, and the CPU it uses is the work the
//! cluster really performed for it inside the window — the commands run inside it and the
//! requests its server answered. A container whose program has not been started or has
//! ended uses nothing. Nothing here samples or invents a figure.
//!
//! A node's usage is the usage of the pods PLACED on it, added up, which is what a node's
//! own metrics report about the containers running there.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use super::kubernetes_container_usage::container_usage as container_resource_usage;
use super::kubernetes_lists::{listed_in, ListRequest};
use super::kubernetes_objects::{
    rfc3339_seconds, ApiRefusal, ClusterObjects, PodObject,
};
use super::kubernetes_resource_quotas::Quantity;
use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;

/// The add-on that serves this API, by the name the catalog publishes it under.
pub const METRICS_SERVER_ADDON: &str = "metrics-server";

/// The API group it serves, and the version of it.
pub const METRICS_API_GROUP: &str = "metrics.k8s.io";
pub const METRICS_GROUP_VERSION: &str = "v1beta1";
/// `<group>/<version>`, the `apiVersion` every object of the group carries.
pub const METRICS_API_VERSION: &str = "metrics.k8s.io/v1beta1";

/// The `apiVersion` a discovery document itself carries, which is the core one whatever
/// group it describes.
const DISCOVERY_API_VERSION: &str = "v1";

/// The two resources the group serves, and the kinds they are read as.
pub const POD_METRICS_RESOURCE: &str = "pods";
pub const NODE_METRICS_RESOURCE: &str = "nodes";
const POD_METRICS_KIND: &str = "PodMetrics";
const POD_METRICS_LIST_KIND: &str = "PodMetricsList";
const NODE_METRICS_KIND: &str = "NodeMetrics";
const NODE_METRICS_LIST_KIND: &str = "NodeMetricsList";

/// The resources a figure is reported for, which are the two a container reserves on its
/// node and the two `kubectl top` reports.
const MEASURED_RESOURCES: [&str; 2] = ["cpu", "memory"];

/// The window the figures are taken over, as the add-on's own resolution: metrics-server
/// "scrapes metrics … every 15 seconds" by default (`--metric-resolution`), so that is
/// the window one reading covers.
const METRIC_WINDOW: Duration = Duration::from_secs(15);

/// One `GroupVersionForDiscovery` of this group.
fn group_version() -> ::serde_json::Value {
    ::serde_json::json!({
        "groupVersion": METRICS_API_VERSION,
        "version": METRICS_GROUP_VERSION,
    })
}

/// The group's entry in the `APIGroupList` served at `/apis`, for a cluster that runs the
/// add-on serving it.
#[must_use]
pub fn api_group_entry() -> ::serde_json::Value {
    ::serde_json::json!({
        "name": METRICS_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIGroup` discovery document of the group, which a client reads before it
/// addresses it.
#[must_use]
pub fn api_group_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIGroup",
        "apiVersion": DISCOVERY_API_VERSION,
        "name": METRICS_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIResourceList` of the group version: the two resources it serves and how each
/// one is addressed, which is what a client resolves `kubectl top` against.
#[must_use]
pub fn api_resource_list_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": DISCOVERY_API_VERSION,
        "groupVersion": METRICS_API_VERSION,
        "resources": [
            {
                "name": NODE_METRICS_RESOURCE,
                "singularName": "",
                "namespaced": false,
                "kind": NODE_METRICS_KIND,
                "verbs": ["get", "list"],
            },
            {
                "name": POD_METRICS_RESOURCE,
                "singularName": "",
                "namespaced": true,
                "kind": POD_METRICS_KIND,
                "verbs": ["get", "list"],
            },
        ],
    })
}

/// Whether the cluster keyed `key` SERVES this API at `now`: whether it runs the add-on
/// that serves it, which is an add-on nothing has asked to remove and whose status at
/// this instant is one of the ones a running add-on reports.
///
/// The same reading of an add-on's state as the one that decides the workloads it
/// installs ([`super::kubernetes_workloads`]): the status the record carries, or the one
/// its install settles in once the clock has reached the instant that install was owed.
#[must_use]
pub fn cluster_serves_metrics(
    store: &ServiceStore,
    key: &(String, String),
    now: SystemTime,
) -> bool {
    let Some(addon) = store.addons.get(&(
        key.0.clone(),
        key.1.clone(),
        METRICS_SERVER_ADDON.to_string(),
    )) else {
        return false;
    };
    if addon.removed_at.is_some() {
        return false;
    }
    let status = match addon.active_at {
        Some(due) if now < due => return false,
        Some(_) => addon.install_outcome.status.as_str(),
        None => addon.status.as_str(),
    };
    matches!(
        status,
        super::ADDON_STATUS_ACTIVE | super::ADDON_STATUS_DEGRADED
    )
}

/// What ONE container of `pod` holds of each measured resource: the ONE reading this
/// cluster takes of a container's usage ([`super::kubernetes_container_usage`]) — the
/// memory it occupies while it runs, and the CPU the work the cluster observed it do
/// amounts to over the window.
#[must_use]
fn container_usage(
    pod: &PodObject,
    container: &::serde_json::Value,
    now: SystemTime,
) -> BTreeMap<String, Quantity> {
    MEASURED_RESOURCES
        .into_iter()
        .map(|resource| {
            (
                resource.to_string(),
                container_resource_usage(pod, container, resource, now),
            )
        })
        .collect()
}

/// The figures of a set of resources as a client reads them: the canonical quantity each
/// one is written in.
#[must_use]
fn usage_json(usage: &BTreeMap<String, Quantity>) -> ::serde_json::Value {
    ::serde_json::Value::Object(
        usage
            .iter()
            .map(|(resource, held)| (resource.clone(), ::serde_json::json!(held.rendered())))
            .collect(),
    )
}

/// The resources of `held` added into `into`, which is how a node's usage is the usage of
/// the pods placed on it.
fn add_into(into: &mut BTreeMap<String, Quantity>, held: &BTreeMap<String, Quantity>) {
    for (resource, figure) in held {
        let total = into
            .get(resource)
            .map_or(*figure, |carried| carried.sum(figure));
        into.insert(resource.clone(), total);
    }
}

impl ClusterObjects {
    /// `GET /apis/metrics.k8s.io/v1beta1/namespaces/{namespace}/pods/{name}`: the usage
    /// of one pod's containers.
    pub fn pod_metrics_json(
        &self,
        namespace: &str,
        name: &str,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let held = self.namespace(namespace)?;
        let pod = held
            .pods
            .get(name)
            .ok_or_else(|| ApiRefusal::not_found_in(POD_METRICS_RESOURCE, Some(METRICS_API_GROUP), name))?;
        Ok(pod_metrics(namespace, name, pod, now))
    }

    /// `GET /apis/metrics.k8s.io/v1beta1/namespaces/{namespace}/pods`: the usage of every
    /// pod of the namespace, as the `PodMetricsList` a client reads — one chunk of it
    /// ([`super::kubernetes_lists`]).
    pub fn pod_metrics_list_json(
        &self,
        namespace: &str,
        request: &ListRequest,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let held = self.namespace(namespace)?;
        let names: Vec<String> = held.pods.keys().cloned().collect();
        Ok(listed_in(
            METRICS_API_VERSION,
            POD_METRICS_LIST_KIND,
            &names,
            request,
            |name| {
                held.pods
                    .get(name)
                    .map(|pod| pod_metrics(namespace, name, pod, now))
            },
        ))
    }

    /// The same for EVERY namespace of the cluster, which is what a client that asks for
    /// the usage of all of them reads.
    pub fn all_pod_metrics_list_json(
        &self,
        request: &ListRequest,
        now: SystemTime,
    ) -> ::serde_json::Value {
        // Keyed by `<namespace>/<name>`, so the chunking and the token of this list are
        // the same ones every other collection of this server answers with.
        let held: BTreeMap<String, ::serde_json::Value> = self
            .namespaces
            .iter()
            .flat_map(|(namespace, held)| {
                held.pods.iter().map(move |(name, pod)| {
                    (
                        format!("{namespace}/{name}"),
                        pod_metrics(namespace, name, pod, now),
                    )
                })
            })
            .collect();
        let names: Vec<String> = held.keys().cloned().collect();
        listed_in(
            METRICS_API_VERSION,
            POD_METRICS_LIST_KIND,
            &names,
            request,
            |name| held.get(name).cloned(),
        )
    }

    /// The usage of the pods this cluster placed on the node `node` at `now`, added up —
    /// which is what that node's own metrics report.
    #[must_use]
    pub fn node_usage(&self, node: &str, now: SystemTime) -> BTreeMap<String, Quantity> {
        let mut usage: BTreeMap<String, Quantity> = BTreeMap::new();
        for held in self.namespaces.values() {
            for pod in held.pods.values() {
                if pod.node_name.as_deref() != Some(node) {
                    continue;
                }
                for container in pod_containers(pod) {
                    add_into(&mut usage, &container_usage(pod, &container, now));
                }
            }
        }
        for resource in MEASURED_RESOURCES {
            usage
                .entry(resource.to_string())
                .or_insert(Quantity::ZERO);
        }
        usage
    }
}

/// The containers one pod declares, which are the entries its metrics carry.
#[must_use]
fn pod_containers(pod: &PodObject) -> Vec<::serde_json::Value> {
    pod.spec
        .get("containers")
        .and_then(::serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `PodMetrics` of one pod: an entry per container of it, carrying the instant the
/// figures were taken at and the window they were taken over.
#[must_use]
fn pod_metrics(
    namespace: &str,
    name: &str,
    pod: &PodObject,
    now: SystemTime,
) -> ::serde_json::Value {
    let containers: Vec<::serde_json::Value> = pod_containers(pod)
        .iter()
        .map(|container| {
            ::serde_json::json!({
                "name": container
                    .get("name")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default(),
                "usage": usage_json(&container_usage(pod, container, now)),
            })
        })
        .collect();
    ::serde_json::json!({
        "kind": POD_METRICS_KIND,
        "apiVersion": METRICS_API_VERSION,
        "metadata": {
            "name": name,
            "namespace": namespace,
            "creationTimestamp": rfc3339_seconds(now),
            "labels": ::serde_json::json!(pod.metadata.labels),
        },
        "timestamp": rfc3339_seconds(now),
        "window": window(),
        "containers": containers,
    })
}

/// The `NodeMetrics` of one node: the usage of the pods placed on it.
#[must_use]
pub fn node_metrics(
    name: &str,
    usage: &BTreeMap<String, Quantity>,
    now: SystemTime,
) -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": NODE_METRICS_KIND,
        "apiVersion": METRICS_API_VERSION,
        "metadata": { "name": name, "creationTimestamp": rfc3339_seconds(now) },
        "timestamp": rfc3339_seconds(now),
        "window": window(),
        "usage": usage_json(usage),
    })
}

/// The `NodeMetricsList` of the nodes `names`, each with the usage `usage` answers for it.
#[must_use]
pub fn node_metrics_list(
    names: &[String],
    request: &ListRequest,
    now: SystemTime,
    usage: impl Fn(&str) -> BTreeMap<String, Quantity>,
) -> ::serde_json::Value {
    listed_in(
        METRICS_API_VERSION,
        NODE_METRICS_LIST_KIND,
        names,
        request,
        |name| Some(node_metrics(name, &usage(name), now)),
    )
}

/// The window one reading covers, as a client reads it: the duration written the way a
/// Kubernetes duration member is.
#[must_use]
fn window() -> String {
    format!("{}s", METRIC_WINDOW.as_secs())
}

#[cfg(test)]
mod tests {
    use super::super::kubernetes_objects::POD_PHASE_RUNNING;
    use super::*;

    /// One pod of the rows below, in the phase `phase`, whose container declares
    /// `requests` and which the node observed perform `commands` commands at `at`.
    fn pod(
        phase: &str,
        requests: ::serde_json::Value,
        commands: usize,
        at: SystemTime,
    ) -> PodObject {
        let mut work = super::super::kubernetes_container_usage::PodWork::default();
        work.performed_commands("app", at, commands);
        PodObject {
            uid: "uid".to_string(),
            created_at: SystemTime::UNIX_EPOCH,
            resource_version: 1,
            metadata: super::super::kubernetes_metadata::ObjectMetadata::default(),
            service_account_name: "default".to_string(),
            spec: ::serde_json::json!({
                "containers": [{
                    "name": "app",
                    "image": "registry.example.com/app:1",
                    "resources": { "requests": requests },
                }],
            }),
            node_name: Some("node-1".to_string()),
            phase: phase.to_string(),
            concludes_at: None,
            started_at: None,
            pull: None,
            run: None,
            work,
            container_files: ::std::collections::BTreeMap::new(),
            ends_at: None,
            ended_at: None,
            address: None,
            unschedulable: None,
        }
    }

    /// The instant the readings below are taken at, far enough from the epoch that a
    /// window before it is a real span.
    fn reading_instant() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(3_600)
    }

    /// RULE: the memory reported for a container is the request it reserved on its node
    /// while its program runs, and the CPU reported is the work the cluster observed it do
    /// inside the window — so an idle running container reports no CPU however much it
    /// reserved, and a container that has not been started or has ended reports neither.
    #[test]
    fn the_figures_reported_are_the_reservation_held_and_the_work_observed() {
        // (the case, the phase, the requests, the commands observed, the cpu, the memory)
        let rows: &[(&str, &str, ::serde_json::Value, usize, &str, &str)] = &[
            (
                "a running container that reserved both resources and did nothing",
                POD_PHASE_RUNNING,
                ::serde_json::json!({ "cpu": "250m", "memory": "64Mi" }),
                0,
                "0",
                "64Mi",
            ),
            (
                "a running container under load",
                POD_PHASE_RUNNING,
                ::serde_json::json!({ "cpu": "250m", "memory": "64Mi" }),
                // 1000 commands at 10ms each is ten CPU-seconds over a fifteen second
                // window: two thirds of a CPU.
                1_000,
                "666m",
                "64Mi",
            ),
            (
                "a running container that reserved whole units of memory",
                POD_PHASE_RUNNING,
                ::serde_json::json!({ "cpu": "2", "memory": "1Gi" }),
                0,
                "0",
                "1Gi",
            ),
            (
                "a running container that reserved no memory",
                POD_PHASE_RUNNING,
                ::serde_json::json!({ "cpu": "100m" }),
                100,
                "66m",
                "0",
            ),
            (
                "a container whose program has not been started",
                "Pending",
                ::serde_json::json!({ "cpu": "250m", "memory": "64Mi" }),
                1_000,
                "0",
                "0",
            ),
            (
                "a container whose program has ended",
                "Succeeded",
                ::serde_json::json!({ "cpu": "250m", "memory": "64Mi" }),
                1_000,
                "0",
                "0",
            ),
            (
                "a container that reserved nothing at all and did nothing",
                POD_PHASE_RUNNING,
                ::serde_json::json!({}),
                0,
                "0",
                "0",
            ),
        ];
        for (case, phase, requests, commands, cpu, memory) in rows {
            let now = reading_instant();
            let pod = pod(phase, requests.clone(), *commands, now);
            let reported = pod_metrics("team", "reader", &pod, now);
            let usage = &reported["containers"][0]["usage"];
            assert_eq!(
                usage["cpu"],
                ::serde_json::json!(cpu),
                "case {case:?}: expected cpu {cpu:?}, got {usage:?}"
            );
            assert_eq!(
                usage["memory"],
                ::serde_json::json!(memory),
                "case {case:?}: expected memory {memory:?}, got {usage:?}"
            );
            assert_eq!(
                reported["window"],
                ::serde_json::json!("15s"),
                "case {case:?}: every reading states the window it covers, got {reported:?}"
            );
        }
    }

    /// RULE: work the cluster observed OUTSIDE the window is past, so a load that stopped
    /// falls out of the figure the container reports.
    #[test]
    fn work_outside_the_window_is_no_longer_reported() {
        let now = reading_instant();
        let stopped = now - (METRIC_WINDOW + Duration::from_secs(1));
        let pod = pod(
            POD_PHASE_RUNNING,
            ::serde_json::json!({ "cpu": "100m" }),
            1_000,
            stopped,
        );
        let reported = pod_metrics("team", "reader", &pod, now);
        assert_eq!(
            reported["containers"][0]["usage"]["cpu"],
            ::serde_json::json!("0"),
            "case \"a load that stopped before the window\": expected no cpu, got {reported:?}"
        );
    }

    /// RULE: a node's usage is the usage of the pods placed on it, added up — and nothing
    /// for a node no pod of the cluster was placed on.
    #[test]
    fn a_nodes_usage_is_the_usage_of_the_pods_placed_on_it() {
        let now = reading_instant();
        let mut usage: BTreeMap<String, Quantity> = BTreeMap::new();
        for (requests, commands) in [
            (::serde_json::json!({ "cpu": "250m", "memory": "64Mi" }), 100),
            (::serde_json::json!({ "cpu": "500m", "memory": "64Mi" }), 200),
        ] {
            let pod = pod(POD_PHASE_RUNNING, requests, commands, now);
            for container in pod_containers(&pod) {
                add_into(&mut usage, &container_usage(&pod, &container, now));
            }
        }
        let reported = node_metrics("node-1", &usage, now);
        assert_eq!(
            reported["usage"]["cpu"],
            ::serde_json::json!("199m"),
            "case \"two pods on one node\": expected the work of both added up, got {reported:?}"
        );
        assert_eq!(
            reported["usage"]["memory"],
            ::serde_json::json!("128Mi"),
            "case \"two pods on one node\": expected their requests added up, got {reported:?}"
        );
        let empty = node_metrics("node-2", &BTreeMap::new(), now);
        assert_eq!(
            empty["usage"],
            ::serde_json::json!({}),
            "case \"a node no pod was placed on\": expected no figure at all, got {empty:?}"
        );
    }
}
