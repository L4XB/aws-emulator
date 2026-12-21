// SPDX-License-Identifier: CC0-1.0

//! The whole add-on configuration round trip a client drives: install, reconfigure,
//! remove — each step read back off the cluster's own Kubernetes API.
//!
//! The RULE under test: an installed add-on IS a workload of the cluster it was
//! installed on, so the replica count its `configurationValues` asks for is the count
//! that workload's `spec.replicas` reports and converges to in `status.readyReplicas`;
//! an `UpdateAddon` carrying another count MOVES both; and a `DeleteAddon` that does
//! not preserve the add-on takes the workload off the cluster, after which the
//! control-plane reads of that add-on are refused as the API models a missing one.

use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::{configuration_schema, schema_root};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{call, encode_label, error_code, Answer};

/// How long a polled condition is given before a case fails. Generous: the spans
/// waited out are the service's own and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The add-on under test: the one whose published document declares a replica count,
/// so a client can ask for another one.
const ADDON: &str = "metrics-server";

/// The namespace Amazon EKS installs it into, which is where its workload is read.
const KUBE_SYSTEM: &str = "kube-system";

/// The path the add-on's Deployment is addressed at on the cluster's API server.
fn deployment_path() -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/deployments/{ADDON}")
}

/// `UpdateAddon` over its modelled route.
async fn update_addon(router: &MultiServiceRouter, cluster: &str, body: &Value) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(ADDON)
        ),
        &body.to_string(),
    )
    .await
}

/// The replica count the published document declares as the one the build SHIPS,
/// read the way a client reads it: the integer key of the schema carrying a default.
pub(crate) fn shipped_replicas(case: &str, document: &Value) -> (String, u64) {
    let properties = schema_root(document)["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let mut carrying: Vec<(String, u64)> = properties
        .iter()
        .filter(|(_, declared)| declared["type"] == serde_json::json!("integer"))
        .filter_map(|(key, declared)| {
            declared["default"]
                .as_u64()
                .map(|default| (key.clone(), default))
        })
        .collect();
    assert_eq!(
        carrying.len(),
        1,
        "case {case:?}: expected exactly one integer key declaring a default, got {carrying:?} \
         among {:?}",
        properties.keys().collect::<Vec<&String>>()
    );
    carrying.remove(0)
}

/// Read the add-on's Deployment until `holds` is true of it, or the deadline passes.
async fn deployment_until<Holds>(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    holds: Holds,
) -> Value
where
    Holds: Fn(u16, &Value) -> bool,
{
    let path = deployment_path();
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(config, case, "GET", &path, None).await;
        if holds(read.status, &read.body) {
            return read.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `DescribeAddon` until `holds` is true of it, or the deadline passes.
async fn addon_until<Holds>(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
    what: &str,
    holds: Holds,
) -> Answer
where
    Holds: Fn(&Answer) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_addon(router, cluster, ADDON).await;
        if holds(&described) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the replica count an install's `configurationValues` asks for is the count
/// the add-on's workload runs and converges to, an update moves it, and a delete that
/// preserves nothing takes the workload away with the add-on.
///
/// The rows differ along what the rule generalises over: the count asked for (one
/// past the shipped default, several, and the shipped default itself, which the
/// update moves back to), and whether the install pins a build of the catalogue or
/// takes the default one.
#[tokio::test]
async fn an_installs_configuration_is_what_the_cluster_runs_until_it_is_changed_or_removed() {
    let cluster = "addon-configuration-reaches-the-workload";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "t3.medium", "10.0.2.12"),
        ],
    );

    // The builds the catalogue offers THIS cluster, which is what an install may pin.
    let kubernetes_version = default_cluster_version(&router).await;
    let builds: Vec<String> = catalog_builds(&router, ADDON, &kubernetes_version)
        .await
        .iter()
        .filter_map(|build| build["addonVersion"].as_str().map(str::to_string))
        .collect();
    let pinned = builds
        .first()
        .unwrap_or_else(|| panic!("setup: the catalogue publishes a build of {ADDON}"))
        .clone();

    // The count the build ships, read out of the document published for the build
    // being installed — the same way a client reads it.
    let document = configuration_schema(&router, ADDON, &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);

    // Rows: the count the install asks for, and the count the update then asks for.
    // Each row installs, reads the workload, reconfigures it, and removes it again.
    let rows: &[(&str, Option<String>, u64, u64)] = &[
        (
            "one past the shipped count, at a pinned build",
            Some(pinned.clone()),
            shipped + 1,
            shipped,
        ),
        (
            "several replicas, at the catalogue's default build",
            None,
            shipped + 2,
            shipped + 1,
        ),
    ];

    for (case, build, installed, reconfigured) in rows {
        let case = *case;
        // Nothing of this add-on is on the cluster yet: the path ANSWERS, with the
        // not-found every Kubernetes client reads a missing object as.
        let before = dial(&config, case, "GET", &deployment_path(), None).await;
        assert_eq!(
            before.status, 404,
            "case {case:?}: an add-on that is not installed runs no workload, got {before:?}"
        );

        let mut request = serde_json::json!({
            "addonName": ADDON,
            "configurationValues":
                serde_json::json!({ replica_key.as_str(): installed }).to_string(),
            // What a client asks for when the add-on's resources may already be in the
            // cluster.
            "resolveConflicts": "OVERWRITE",
        });
        if let Some(build) = build {
            request["addonVersion"] = serde_json::json!(build);
        }
        let created = create_addon(&router, cluster, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {created:?}"
        );

        // The control plane settles the install, and the workload it applied then
        // reports the count asked for and converges to it.
        let settled = addon_until(&router, cluster, case, "the install settled ACTIVE", |answer| {
            answer.body["addon"]["status"] == serde_json::json!("ACTIVE")
        })
        .await;
        assert_eq!(
            settled.body["addon"]["configurationValues"],
            request["configurationValues"],
            "case {case:?}: the add-on reports the configuration it was installed with, got \
             {settled:?}"
        );
        let workload = deployment_until(
            &config,
            case,
            "the installed add-on's workload ran the configured replicas",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == serde_json::json!(installed)
                    && body["status"]["readyReplicas"] == serde_json::json!(installed)
            },
        )
        .await;
        assert_eq!(
            workload["status"]["availableReplicas"],
            serde_json::json!(installed),
            "case {case:?}: every ready replica is available, got {workload:?}"
        );

        // A change to the count MOVES the workload: the install is reconciled rather
        // than written once.
        let updated = update_addon(
            &router,
            cluster,
            &serde_json::json!({
                "configurationValues":
                    serde_json::json!({ replica_key.as_str(): reconfigured }).to_string(),
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
        );
        deployment_until(
            &config,
            case,
            "the reconfigured count reached the workload",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == serde_json::json!(reconfigured)
                    && body["status"]["readyReplicas"] == serde_json::json!(reconfigured)
            },
        )
        .await;

        // And the removal takes the workload with it.
        let deleted = delete_addon(&router, cluster, ADDON, Some(false)).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
        );
        addon_until(&router, cluster, case, "the add-on left the cluster", |answer| {
            answer.status == 404
        })
        .await;
        deployment_until(
            &config,
            case,
            "the removed add-on's workload left the cluster",
            |status, _| status == 404,
        )
        .await;

        // An add-on that is gone takes no update: the modelled refusal for a resource
        // this API does not hold.
        let refused = update_addon(
            &router,
            cluster,
            &serde_json::json!({
                "configurationValues":
                    serde_json::json!({ replica_key.as_str(): shipped }).to_string(),
            }),
        )
        .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404 from UpdateAddon on a removed add-on, got {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled refusal, got {refused:?}"
        );
    }
}
