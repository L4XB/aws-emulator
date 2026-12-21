// SPDX-License-Identifier: CC0-1.0

//! What a removal leaves BEHIND in the cluster, read off the cluster's own Kubernetes
//! API.
//!
//! The RULE under test: `DeleteAddon$preserve` decides what happens to the add-on
//! SOFTWARE the install applied — "specifying this option preserves the add-on software
//! on your cluster but Amazon EKS stops managing any settings for the add-on" — so a
//! removal that preserves it leaves the workloads that install applied running in the
//! cluster, exactly as it configured them, while the add-on record itself goes either
//! way; a removal that does not preserve them takes them off the cluster with the
//! record. Software a preserved removal left behind is no longer reconciled by anything,
//! and an install of the same add-on TAKES IT OVER again, so a later removal that
//! preserves nothing takes it off.
//!
//! The rows differ along what the rule generalises over: the `preserve` value the
//! request states (left out, `false`, `true` — the member is optional and defaults to
//! false), and which `apps/v1` resource the add-on's workload is (a Deployment that runs
//! the replicas its `configurationValues` asked for, and a DaemonSet that runs one pod
//! per node).
//!
//! The spans the add-on's moves are owed in are DRIVEN rather than waited out
//! (`crate::addon_transitional_state::hold_addon_move`), so nothing here depends on how
//! fast the host runs; every wait is for a CONDITION, looked at again until it holds.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;
use service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::configuration_schema;
use crate::addon_configuration_reaches_the_workload::shipped_replicas;
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::addon_transitional_state::hold_addon_move;
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::read_until;

/// The namespace Amazon EKS installs the add-ons of these rows into, which is where
/// their workloads are read.
const KUBE_SYSTEM: &str = "kube-system";

/// The status an install that came up settles in.
const ACTIVE: &str = "ACTIVE";

/// How many nodes the cluster of this suite holds: enough for the replica count the
/// Deployment row asks for, and what the DaemonSet row runs one pod per.
const NODES: usize = 2;

/// One row: the add-on, the `apps/v1` resource its workload is, the name that workload
/// carries in the add-on namespace, the `preserve` value the removal states, and whether
/// the software therefore stays on the cluster.
struct Removal {
    case: &'static str,
    addon: &'static str,
    resource: &'static str,
    workload: &'static str,
    preserve: Option<bool>,
    software_stays: bool,
}

/// The path one workload of the add-on namespace is addressed at.
fn workload_path(resource: &str, name: &str) -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/{resource}/{name}")
}

/// Install one add-on, settle the install the clock owes it, and answer once
/// `DescribeAddon` reports it `ACTIVE`.
async fn install_settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    cluster: &str,
    case: &str,
    addon: &str,
    configuration: Option<&str>,
) {
    let mut request = serde_json::json!({
        "addonName": addon,
        // What a client asks for when the add-on's resources may already be in the
        // cluster — which is the case for an install that takes over preserved software.
        "resolveConflicts": "OVERWRITE",
    });
    if let Some(configuration) = configuration {
        request["configurationValues"] = serde_json::json!(configuration);
    }
    let installed = create_addon(router, cluster, &request).await;
    assert_eq!(
        installed.status, 200,
        "case {case:?}: expected 200 from CreateAddon of {addon:?}, got {installed:?}"
    );
    hold_addon_move(engine, cluster, addon, SystemTime::now() - OWED_MOVE_SETTLEMENT_WINDOW);
    read_until(
        case,
        "the install settled ACTIVE",
        || describe_addon(router, cluster, addon),
        |answer| answer.body["addon"]["status"] == serde_json::json!(ACTIVE),
    )
    .await;
}

/// Remove one add-on with the `preserve` the row states, settle the removal the clock
/// owes it, and answer once the add-on is no longer one the cluster holds.
async fn removal_completed(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    cluster: &str,
    case: &str,
    addon: &str,
    preserve: Option<bool>,
) {
    let deleted = delete_addon(router, cluster, addon, preserve).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 from DeleteAddon of {addon:?}, got {deleted:?}"
    );
    hold_addon_move(engine, cluster, addon, SystemTime::now() - OWED_MOVE_SETTLEMENT_WINDOW);
    read_until(
        case,
        "the add-on record left the cluster",
        || describe_addon(router, cluster, addon),
        |answer| answer.status == 404,
    )
    .await;
}

/// One read of a workload of the add-on namespace: the status and the document.
async fn read_workload(
    config: &Kubeconfig,
    case: &str,
    resource: &str,
    name: &str,
) -> (u16, Value) {
    let read = dial(config, case, "GET", &workload_path(resource, name), None).await;
    (read.status, read.body)
}

/// RULE: a removal that preserves an add-on's software leaves the workloads its install
/// applied running in the cluster, configured exactly as that install configured them,
/// while one that preserves nothing takes them off with the record — and an install of
/// the same add-on takes preserved software over again.
#[tokio::test]
async fn preserve_decides_whether_the_addon_software_stays_on_the_cluster() {
    let cluster = "addon-removal-preserves-its-software";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0ddd6666ddd6666dd", "us-west-2a", "t3.medium", "10.0.6.11"),
            instance("i-0eee7777eee7777ee", "us-west-2b", "t3.medium", "10.0.7.12"),
        ],
    );

    // The replica count the Deployment add-on's build SHIPS and the key its published
    // document declares it under, read off the emulator the way a client reads them —
    // so the count a row installs is one the schema admits.
    let kubernetes_version = default_cluster_version(&router).await;
    let builds: Vec<String> = catalog_builds(&router, "metrics-server", &kubernetes_version)
        .await
        .iter()
        .filter_map(|build| build["addonVersion"].as_str().map(str::to_string))
        .collect();
    let pinned = builds
        .first()
        .unwrap_or_else(|| panic!("setup: the catalogue publishes a build of metrics-server"))
        .clone();
    let document = configuration_schema(&router, "metrics-server", &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);
    let installed = shipped + 1;
    assert!(
        usize::try_from(installed).unwrap_or(usize::MAX) <= NODES,
        "setup: the count a row installs must fit the cluster's {NODES} nodes, got {installed}"
    );
    let configuration = serde_json::json!({ replica_key.as_str(): installed }).to_string();

    let rows = [
        Removal {
            case: "a Deployment add-on, preserve left out",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            preserve: None,
            software_stays: false,
        },
        Removal {
            case: "a Deployment add-on, preserve false",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            preserve: Some(false),
            software_stays: false,
        },
        Removal {
            case: "a Deployment add-on, preserve true",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            preserve: Some(true),
            software_stays: true,
        },
        Removal {
            case: "a DaemonSet add-on, preserve false",
            addon: "eks-pod-identity-agent",
            resource: "daemonsets",
            workload: "eks-pod-identity-agent",
            preserve: Some(false),
            software_stays: false,
        },
        Removal {
            case: "a DaemonSet add-on, preserve true",
            addon: "eks-pod-identity-agent",
            resource: "daemonsets",
            workload: "eks-pod-identity-agent",
            preserve: Some(true),
            software_stays: true,
        },
    ];

    for row in rows {
        let Removal {
            case,
            addon,
            resource,
            workload,
            preserve,
            software_stays,
        } = row;
        // The replica count is the Deployment's to carry: a DaemonSet runs one pod per
        // node, so its published document declares no count to ask for.
        let configuration = (resource == "deployments").then_some(configuration.as_str());

        // Nothing of this add-on is on the cluster yet, and the path ANSWERS.
        let (status, before) = read_workload(&config, case, resource, workload).await;
        assert_eq!(
            status, 404,
            "case {case:?}: an add-on that is not installed runs no workload, got {before}"
        );

        install_settled(&router, &engine, cluster, case, addon, configuration).await;
        let (status, applied) = read_workload(&config, case, resource, workload).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a settled install runs its workload, got {applied}"
        );
        if configuration.is_some() {
            assert_eq!(
                applied["spec"]["replicas"].as_u64(),
                Some(installed),
                "case {case:?}: the install runs the {installed} replicas it was configured \
                 with, got {applied}"
            );
        }

        removal_completed(&router, &engine, cluster, case, addon, preserve).await;
        let (status, after) = read_workload(&config, case, resource, workload).await;
        if !software_stays {
            assert_eq!(
                status, 404,
                "case {case:?}: a removal that preserves nothing takes the add-on software off \
                 the cluster, got {status} {after}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: a removal that preserves the add-on software leaves it on the \
             cluster, got {status} {after}"
        );
        if configuration.is_some() {
            assert_eq!(
                (
                    after["spec"]["replicas"].as_u64(),
                    after["status"]["readyReplicas"].as_u64(),
                ),
                (Some(installed), Some(installed)),
                "case {case:?}: preserved software goes on running exactly what the install \
                 applied, got {after}"
            );
        }

        // And an install of the same add-on takes that software over again, so a removal
        // that preserves nothing then takes it off.
        install_settled(&router, &engine, cluster, case, addon, configuration).await;
        removal_completed(&router, &engine, cluster, case, addon, Some(false)).await;
        let (status, reclaimed) = read_workload(&config, case, resource, workload).await;
        assert_eq!(
            status, 404,
            "case {case:?}: an install takes preserved software over, so a removal that \
             preserves nothing takes it off, got {status} {reclaimed}"
        );
    }
}
