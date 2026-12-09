// SPDX-License-Identifier: CC0-1.0

//! The `apiregistration.k8s.io` API SERVICES a cluster's API server registers: one per
//! group version it serves, and one for the aggregated API an add-on serves.
//!
//! # The rule this module implements
//!
//! An API server does not only serve groups: it RECORDS which groups it serves, as the
//! `APIService` objects of `apiregistration.k8s.io`. "An APIService represents a server
//! for a particular GroupVersion", and its status says whether that server is reachable —
//! `Available` true for one that answers. Two kinds of them exist, and this cluster holds
//! both:
//!
//! * a LOCAL one per group version the API server serves itself. Its spec names the group
//!   and the version and no service at all, because nothing is delegated: "if the service
//!   is nil, then it is handled locally".
//! * an AGGREGATED one for a group an add-on serves: the metrics API the metrics server
//!   add-on takes ([`super::kubernetes_metrics`]) is registered as
//!   `v1beta1.metrics.k8s.io`, whose spec names the Service in front of that add-on.
//!
//! That is what a client reads to find out whether the metrics path works at all —
//! `kubectl get apiservice v1beta1.metrics.k8s.io` is the documented way to check it — so
//! a cluster that runs the add-on holds that object with `Available` true, and a cluster
//! that does not holds none: the API is registered by the add-on, so there is nothing
//! there before it is installed.
//!
//! # What is real here
//!
//! Every object is read off what this API server SERVES: the local ones are the group
//! versions its own discovery documents list, and the aggregated one exists exactly while
//! the add-on that serves its group is running, with the status of a server that answers.
//! Nothing is stored and nothing is invented — the objects are the registration the
//! server's own surface IS, which is why they are read rather than created.

use ::std::time::SystemTime;

use super::kubernetes_lists::{listed_in, ListRequest};
use super::kubernetes_metrics as metrics;
use super::kubernetes_objects::{rfc3339_seconds, ApiRefusal};

/// The group the registrations live in, and the version of it this server serves.
pub const API_REGISTRATION_GROUP: &str = "apiregistration.k8s.io";
pub const API_REGISTRATION_GROUP_VERSION: &str = "v1";
/// `<group>/<version>`, the `apiVersion` every object of the group carries.
pub const API_REGISTRATION_API_VERSION: &str = "apiregistration.k8s.io/v1";

/// The one resource the group serves, and the kinds it is read as.
pub const API_SERVICES_RESOURCE: &str = "apiservices";
const API_SERVICE_KIND: &str = "APIService";
const API_SERVICE_LIST_KIND: &str = "APIServiceList";

/// The `apiVersion` a discovery document itself carries, which is the core one whatever
/// group it describes.
const DISCOVERY_API_VERSION: &str = "v1";

/// The namespace an add-on's own Service lives in, which is where Amazon EKS installs the
/// metrics server add-on.
const ADDON_NAMESPACE: &str = "kube-system";

/// The port an aggregated API's Service answers on, which is the one the API server dials
/// it at.
const AGGREGATED_PORT: i64 = 443;

/// The priorities an `APIService` states: the published defaults of a local registration
/// and of the metrics registration the add-on ships.
const LOCAL_GROUP_PRIORITY: i64 = 18_000;
const LOCAL_VERSION_PRIORITY: i64 = 1;
const METRICS_GROUP_PRIORITY: i64 = 100;
const METRICS_VERSION_PRIORITY: i64 = 100;

/// One `GroupVersionForDiscovery` of this group.
fn group_version() -> ::serde_json::Value {
    ::serde_json::json!({
        "groupVersion": API_REGISTRATION_API_VERSION,
        "version": API_REGISTRATION_GROUP_VERSION,
    })
}

/// The group's entry in the `APIGroupList` served at `/apis`.
#[must_use]
pub fn api_group_entry() -> ::serde_json::Value {
    ::serde_json::json!({
        "name": API_REGISTRATION_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIGroup` discovery document of the group.
#[must_use]
pub fn api_group_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIGroup",
        "apiVersion": DISCOVERY_API_VERSION,
        "name": API_REGISTRATION_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIResourceList` of the group version: the one resource it serves.
#[must_use]
pub fn api_resource_list_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": DISCOVERY_API_VERSION,
        "groupVersion": API_REGISTRATION_API_VERSION,
        "resources": [{
            "name": API_SERVICES_RESOURCE,
            "singularName": "apiservice",
            "namespaced": false,
            "kind": API_SERVICE_KIND,
            "verbs": ["get", "list", "watch"],
            "storageVersionHash": "",
        }],
    })
}

/// The group versions this API server serves ITSELF, as `(group, version)` — the local
/// registrations, read off the groups its own discovery documents list.
///
/// The core group carries no name of its own, which is how its registration is named
/// `v1.` — the version followed by the empty group.
#[must_use]
fn local_group_versions() -> Vec<(&'static str, &'static str)> {
    vec![
        ("", super::kubernetes_objects::CORE_API_VERSION),
        (
            super::kubernetes_workloads::APPS_API_GROUP,
            super::kubernetes_workloads::APPS_GROUP_VERSION,
        ),
        (
            super::kubernetes_autoscaling::AUTOSCALING_API_GROUP,
            super::kubernetes_autoscaling::AUTOSCALING_GROUP_VERSION,
        ),
        (
            super::kubernetes_endpoint_slices::DISCOVERY_API_GROUP,
            super::kubernetes_endpoint_slices::DISCOVERY_GROUP_VERSION,
        ),
        (
            super::kubernetes_events::EVENTS_API_GROUP,
            super::kubernetes_events::EVENTS_API_VERSION,
        ),
        (
            super::kubernetes_storage_classes::STORAGE_API_GROUP,
            super::kubernetes_storage_classes::STORAGE_GROUP_VERSION,
        ),
        (
            super::kubernetes_rbac::RBAC_API_GROUP,
            super::kubernetes_rbac::RBAC_GROUP_VERSION,
        ),
        (API_REGISTRATION_GROUP, API_REGISTRATION_GROUP_VERSION),
    ]
}

/// The name an `APIService` carries: `<version>.<group>`, and `<version>.` for the core
/// group, which has no name of its own.
#[must_use]
fn registration_name(group: &str, version: &str) -> String {
    format!("{version}.{group}")
}

/// The registrations this cluster holds at `now`: one per group version its API server
/// serves itself, and the aggregated one for the metrics API while the add-on that serves
/// it runs ([`metrics::cluster_serves_metrics`]).
#[must_use]
pub fn registrations(serves_metrics: bool, now: SystemTime) -> Vec<(String, ::serde_json::Value)> {
    let mut held: Vec<(String, ::serde_json::Value)> = local_group_versions()
        .into_iter()
        .map(|(group, version)| {
            let name = registration_name(group, version);
            (name.clone(), local_registration(&name, group, version, now))
        })
        .collect();
    if serves_metrics {
        let name = registration_name(
            metrics::METRICS_API_GROUP,
            metrics::METRICS_GROUP_VERSION,
        );
        held.push((name.clone(), aggregated_registration(&name, now)));
    }
    held.sort_by(|(left, _), (right, _)| left.cmp(right));
    held
}

/// One LOCAL registration: a group version the API server serves itself, so its spec
/// names no service and its status is the one of a server that answers.
#[must_use]
fn local_registration(
    name: &str,
    group: &str,
    version: &str,
    now: SystemTime,
) -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": API_SERVICE_KIND,
        "apiVersion": API_REGISTRATION_API_VERSION,
        "metadata": { "name": name, "creationTimestamp": rfc3339_seconds(now) },
        "spec": {
            "group": group,
            "version": version,
            "groupPriorityMinimum": LOCAL_GROUP_PRIORITY,
            "versionPriority": LOCAL_VERSION_PRIORITY,
        },
        "status": { "conditions": [available_condition("Local", "Local APIServices are always available", now)] },
    })
}

/// The AGGREGATED registration of the metrics API: its spec names the Service in front of
/// the add-on that serves it, and its status is the one of a server that answers — which
/// it does exactly while that add-on runs.
#[must_use]
fn aggregated_registration(name: &str, now: SystemTime) -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": API_SERVICE_KIND,
        "apiVersion": API_REGISTRATION_API_VERSION,
        "metadata": { "name": name, "creationTimestamp": rfc3339_seconds(now) },
        "spec": {
            "service": {
                "namespace": ADDON_NAMESPACE,
                "name": metrics::METRICS_SERVER_ADDON,
                "port": AGGREGATED_PORT,
            },
            "group": metrics::METRICS_API_GROUP,
            "version": metrics::METRICS_GROUP_VERSION,
            "insecureSkipTLSVerify": true,
            "groupPriorityMinimum": METRICS_GROUP_PRIORITY,
            "versionPriority": METRICS_VERSION_PRIORITY,
        },
        "status": { "conditions": [available_condition("Passed", "all checks passed", now)] },
    })
}

/// The `Available` condition of a registration whose server ANSWERS, worded the way the
/// aggregator words one.
#[must_use]
fn available_condition(reason: &str, message: &str, now: SystemTime) -> ::serde_json::Value {
    ::serde_json::json!({
        "type": "Available",
        "status": "True",
        "lastTransitionTime": rfc3339_seconds(now),
        "reason": reason,
        "message": message,
    })
}

/// `GET /apis/apiregistration.k8s.io/v1/apiservices`: the registrations this cluster
/// holds, as the `APIServiceList` a client reads — one chunk of it
/// ([`super::kubernetes_lists`]).
#[must_use]
pub fn registration_list_json(
    serves_metrics: bool,
    request: &ListRequest,
    now: SystemTime,
) -> ::serde_json::Value {
    let held = registrations(serves_metrics, now);
    let names: Vec<String> = held.iter().map(|(name, _)| name.clone()).collect();
    listed_in(
        API_REGISTRATION_API_VERSION,
        API_SERVICE_LIST_KIND,
        &names,
        request,
        |name| {
            held.iter()
                .find(|(held, _)| held == name)
                .map(|(_, document)| document.clone())
        },
    )
}

/// `GET /apis/apiregistration.k8s.io/v1/apiservices/{name}`: one registration, or the
/// `Status` the API server answers a name it holds no registration for with.
pub fn registration_json(
    serves_metrics: bool,
    name: &str,
    now: SystemTime,
) -> Result<::serde_json::Value, ApiRefusal> {
    registrations(serves_metrics, now)
        .into_iter()
        .find(|(held, _)| held == name)
        .map(|(_, document)| document)
        .ok_or_else(|| {
            ApiRefusal::not_found_in(
                API_SERVICES_RESOURCE,
                Some(API_REGISTRATION_GROUP),
                name,
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one registration per group version the API server serves itself, and the
    /// aggregated one for the metrics API exactly while the add-on that serves it runs —
    /// each with the status of a server that answers.
    #[test]
    fn the_registrations_are_the_group_versions_this_server_serves() {
        let now = SystemTime::UNIX_EPOCH;
        let without: Vec<String> = registrations(false, now)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        for expected in ["v1.", "v1.apps", "v2.autoscaling", "v1.apiregistration.k8s.io"] {
            assert!(
                without.iter().any(|held| held == expected),
                "case \"a cluster without the add-on\": expected the registration \
                 {expected:?} among {without:?}"
            );
        }
        assert!(
            !without.iter().any(|held| held == "v1beta1.metrics.k8s.io"),
            "case \"a cluster without the add-on\": the aggregated registration is the \
             add-on's own, so it must not be held, got {without:?}"
        );
        let with = registrations(true, now);
        let aggregated = with
            .iter()
            .find(|(name, _)| name == "v1beta1.metrics.k8s.io")
            .map(|(_, document)| document.clone())
            .unwrap_or(::serde_json::Value::Null);
        assert_eq!(
            aggregated["spec"]["service"]["name"],
            ::serde_json::json!("metrics-server"),
            "case \"a cluster that runs the add-on\": the registration names the Service \
             in front of it, got {aggregated:?}"
        );
        assert_eq!(
            aggregated["status"]["conditions"][0],
            ::serde_json::json!({
                "type": "Available",
                "status": "True",
                "lastTransitionTime": rfc3339_seconds(now),
                "reason": "Passed",
                "message": "all checks passed",
            }),
            "case \"a cluster that runs the add-on\": the registration reports a server \
             that answers, got {aggregated:?}"
        );
        // A local registration names no service at all: nothing of it is delegated.
        let local = with
            .iter()
            .find(|(name, _)| name == "v1.apps")
            .map(|(_, document)| document.clone())
            .unwrap_or(::serde_json::Value::Null);
        assert!(
            local["spec"].get("service").is_none(),
            "case \"a local registration\": it is handled locally, so it names no \
             service, got {local:?}"
        );
        // A name the cluster holds no registration for is not found.
        assert!(
            registration_json(true, "v1beta2.example.com", now).is_err(),
            "case \"a name no registration is held for\": expected it not found"
        );
    }
}
