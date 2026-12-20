// SPDX-License-Identifier: CC0-1.0

//! The two asynchronous flows a client drives on ONE cluster in ONE session, one after
//! the other: rotating the certificate authority that signs for it, and installing,
//! reconfiguring and removing an add-on whose configuration the cluster runs.
//!
//! The RULE under test: every step of those flows reaches a terminal state the caller
//! that started it can READ — the appended successor's update settles `Successful`, the
//! deleted successor leaves the listing and reads back as the modelled not-found, the
//! installed add-on reaches `ACTIVE` with its configured replica count running, a
//! reconfiguration moves that count, and a removal takes the add-on and its workload off
//! the cluster — and the address the cluster publishes for its Kubernetes API server
//! stays reachable, verified against the certificate authority the control plane
//! publishes beside it, through all of it. No step of either flow leaves the next one
//! unreachable, so a client that drives both in one session reaches a verdict on each.
//!
//! What this adds to the suites beside it — `certificate_authority_delete_positive_control.rs`
//! for the rotation arm and `addon_configuration_reaches_the_workload.rs` for the add-on
//! arm — is the two arms on ONE cluster, in the order a client meets them, with the
//! kubeconfig RE-READ off `DescribeCluster` after the rotation, the way a client that
//! adopts a cluster it did not create builds one: a rotation that left the published
//! authority and the certificate the endpoint serves disagreeing would be read here as a
//! handshake that no longer verifies.
//!
//! The rows differ along what the rule generalises over: WHICH arm is driven first (so
//! neither arm is only ever met on an untouched cluster) and the replica count the
//! install asks for.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is
//! reached by LOOKING AGAIN through the shared `read_until`, and the Kubernetes reads
//! poll the same way.

use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::{configuration_schema, schema_root};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::certificate_authority::{append_authority, describe_authority, describe_update, REGION};
use crate::certificate_authority_deletion::delete_authority;
use crate::certificate_authority_listing::{list_authorities, listed_ids, signer_id};
use crate::kubernetes_api::{dial, kubeconfig_of, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{call, encode_label, error_code, read_until, Answer};

/// The add-on the add-on arm drives: the one whose published configuration document
/// declares a replica count, so a client can ask for another one, and whose workload is a
/// Deployment — so that count is the object's own `spec.replicas`.
const ADDON: &str = "metrics-server";

/// The namespace Amazon EKS installs it into, which is where its workload is read.
const KUBE_SYSTEM: &str = "kube-system";

/// The sentence `DeleteCertificateAuthority` refuses the cluster's signer with: entirely
/// fixed text, because the request named the cluster and the authority in its own labels.
const IN_USE_MESSAGE: &str =
    "Cannot delete the active certificate authority. Activate a different CA first.";

/// How long a polled Kubernetes read is given before a case fails. Generous: what is
/// waited out is the service's own span and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often such a read looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The path the add-on's workload is addressed at on the cluster's own API server.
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

/// `DescribeCluster`, read back the way a client that adopts a cluster reads it.
async fn describe_cluster(router: &MultiServiceRouter, cluster: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label(cluster)),
        "",
    )
    .await
}

/// The replica count the published document declares as the one the build SHIPS, read the
/// way a client reads it: the one integer key of the schema carrying a `default`.
fn shipped_replicas(case: &str, document: &Value) -> (String, u64) {
    let properties = schema_root(document)["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let carrying: Vec<(String, u64)> = properties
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
    carrying
        .first()
        .cloned()
        .unwrap_or_else(|| unreachable!("the assertion above holds one entry"))
}

/// Read the add-on's Deployment on the cluster's own API server until `holds` is true of
/// it, or the deadline passes.
async fn deployment_until<Holds>(config: &Kubeconfig, case: &str, what: &str, holds: Holds) -> Value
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

/// Drive the ROTATION arm: the signer cannot be deleted, an appended successor settles,
/// and deleting that successor completes — every step read back through the calls a
/// client polls it with.
///
/// Answers with the kubeconfig as the control plane publishes it AFTER the rotation, read
/// off `DescribeCluster` the way a client that adopts the cluster builds one.
async fn drive_rotation(router: &MultiServiceRouter, case: &str, cluster: &str) -> Kubeconfig {
    let signer = signer_id(router, case, cluster).await;

    // The authority that SIGNS cannot be taken away, and the refusal leaves it listed.
    let refused = delete_authority(router, REGION, cluster, &signer, None).await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (409, "ResourceInUseException"),
        "case {case:?}: the signing authority cannot be deleted, got {refused:?}"
    );
    assert_eq!(
        refused.body["message"].as_str(),
        Some(IN_USE_MESSAGE),
        "case {case:?}: expected the sentence the refusal carries, got {refused:?}"
    );

    // The successor a client appends starts NOT_USED, and the update that appended it
    // reaches its terminal status.
    let appended = append_authority(router, REGION, cluster, None).await;
    assert_eq!(
        appended.status, 200,
        "case {case:?}: expected 200 from CreateCertificateAuthority, got {appended:?}"
    );
    assert_eq!(
        appended.body["certificateAuthority"]["signingStatus"],
        serde_json::json!("NOT_USED"),
        "case {case:?}: an appended successor does not begin signing, got {appended:?}"
    );
    let successor = appended.body["certificateAuthority"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the append reports the successor's id"))
        .to_string();
    let append_update = appended.body["update"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the append reports its update's id"))
        .to_string();
    let settled = read_until(
        case,
        "the append's update to reach a terminal status",
        || describe_update(router, REGION, cluster, &append_update),
        |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
    )
    .await;
    assert_eq!(
        settled.body["update"]["status"],
        serde_json::json!("Successful"),
        "case {case:?}: the append's update settles Successful, got {settled:?}"
    );

    // And the successor is removed to completion: its own update settles, the id leaves
    // the listing, and a read of it answers the modelled not-found.
    let deleted = delete_authority(router, REGION, cluster, &successor, None).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: the NOT_USED successor takes the delete, got {deleted:?}"
    );
    let delete_update = deleted.body["update"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the delete reports its update's id"))
        .to_string();
    let completed = read_until(
        case,
        "the delete's update to reach a terminal status",
        || describe_update(router, REGION, cluster, &delete_update),
        |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
    )
    .await;
    assert_eq!(
        completed.body["update"]["status"],
        serde_json::json!("Successful"),
        "case {case:?}: the delete's update settles Successful, got {completed:?}"
    );
    let unlisted = read_until(
        case,
        "the deleted certificate authority to leave the listing",
        || list_authorities(router, cluster, ""),
        |answer| !listed_ids(answer).contains(&successor),
    )
    .await;
    assert_eq!(
        listed_ids(&unlisted),
        vec![signer.clone()],
        "case {case:?}: the cluster is left with its signer alone, got {unlisted:?}"
    );
    let gone = describe_authority(router, REGION, cluster, &successor).await;
    assert_eq!(
        (gone.status, error_code(&gone).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: a read of the deleted authority answers the not-found class, got {gone:?}"
    );

    // The kubeconfig as it stands after the rotation: the address the cluster publishes
    // and the authority it publishes beside it, which is what the next arm dials with.
    let described = describe_cluster(router, cluster).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: the rotated cluster is still readable, got {described:?}"
    );
    assert_eq!(
        described.body["cluster"]["certificateAuthority"]["active"]["id"],
        serde_json::json!(signer),
        "case {case:?}: the signer is what still signs after the rotation, got {described:?}"
    );
    kubeconfig_of(cluster, &described)
}

/// Drive the ADD-ON arm: the install's configuration is what the cluster runs, a
/// reconfiguration moves it, and a removal takes the add-on and its workload away.
async fn drive_addon(
    router: &MultiServiceRouter,
    config: &Kubeconfig,
    case: &str,
    cluster: &str,
    installed: u64,
    reconfigured: u64,
    replica_key: &str,
) {
    // Nothing of this add-on is on the cluster yet, and the path ANSWERS.
    let before = dial(config, case, "GET", &deployment_path(), None).await;
    assert_eq!(
        before.status, 404,
        "case {case:?}: an add-on that is not installed runs no workload, got {before:?}"
    );

    let request = serde_json::json!({
        "addonName": ADDON,
        "configurationValues": serde_json::json!({ replica_key: installed }).to_string(),
        // What a client asks for when the add-on's resources may already be in the cluster.
        "resolveConflicts": "OVERWRITE",
    });
    let created = create_addon(router, cluster, &request).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateAddon, got {created:?}"
    );
    let active = read_until(
        case,
        "the install to settle ACTIVE",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.addon()["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        active.addon()["configurationValues"],
        request["configurationValues"],
        "case {case:?}: the add-on reports the configuration it was installed with, got {active:?}"
    );
    let workload = deployment_until(
        config,
        case,
        "the installed add-on's workload to run the configured replicas",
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

    // A change to the count MOVES the workload: the install is reconciled, not written
    // once.
    let updated = update_addon(
        router,
        cluster,
        &serde_json::json!({
            "configurationValues": serde_json::json!({ replica_key: reconfigured }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
    );
    read_until(
        case,
        "the reconfigured add-on to settle ACTIVE again",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.addon()["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
    deployment_until(
        config,
        case,
        "the reconfigured count to reach the workload",
        |status, body| {
            status == 200
                && body["spec"]["replicas"] == serde_json::json!(reconfigured)
                && body["status"]["readyReplicas"] == serde_json::json!(reconfigured)
        },
    )
    .await;

    // And the removal takes the workload with it.
    let deleted = delete_addon(router, cluster, ADDON, Some(false)).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
    );
    read_until(
        case,
        "the add-on to leave the cluster",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.status == 404,
    )
    .await;
    deployment_until(
        config,
        case,
        "the removed add-on's workload to leave the cluster",
        |status, _| status == 404,
    )
    .await;

    // An add-on that is gone takes no update: the modelled refusal for a resource this
    // API does not hold.
    let refused = update_addon(
        router,
        cluster,
        &serde_json::json!({
            "configurationValues": serde_json::json!({ replica_key: installed }).to_string(),
        }),
    )
    .await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected the modelled refusal of a removed add-on, got {refused:?}"
    );
}

/// RULE: see the module docs — both flows reach a verdict on one cluster in one session,
/// whichever order they are driven in.
#[tokio::test]
async fn both_flows_of_a_cluster_settle_for_the_client_that_drives_them() {
    // The rows: which arm is driven first, the cluster it runs on, and how far past the
    // shipped count the install and the reconfiguration ask for.
    let rows: &[(&str, &str, u64, u64, bool)] = &[
        (
            "the rotation first, then the add-on, installing one past the shipped count",
            "session-rotation-then-addon",
            1,
            0,
            true,
        ),
        (
            "the add-on first, installing two past the shipped count, then the rotation",
            "session-addon-then-rotation",
            2,
            1,
            false,
        ),
    ];

    for (case, cluster, installed_above, reconfigured_above, rotation_first) in rows {
        let (case, cluster) = (*case, *cluster);
        let (router, engine, published) = published_cluster(cluster).await;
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

        // The count the build ships, read out of the document published for the build the
        // catalogue offers THIS cluster — the same way a client reads it.
        let kubernetes_version = default_cluster_version(&router).await;
        let build = catalog_builds(&router, ADDON, &kubernetes_version)
            .await
            .iter()
            .filter_map(|build| build["addonVersion"].as_str().map(str::to_string))
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the catalogue publishes a build of {ADDON}"));
        let document = configuration_schema(&router, ADDON, &build).await;
        let (replica_key, shipped) = shipped_replicas(case, &document);

        if *rotation_first {
            let after = drive_rotation(&router, case, cluster).await;
            drive_addon(
                &router,
                &after,
                case,
                cluster,
                shipped + installed_above,
                shipped + reconfigured_above,
                &replica_key,
            )
            .await;
        } else {
            drive_addon(
                &router,
                &published,
                case,
                cluster,
                shipped + installed_above,
                shipped + reconfigured_above,
                &replica_key,
            )
            .await;
            let after = drive_rotation(&router, case, cluster).await;
            // The address stays reachable after the rotation too: a client that adopts
            // the cluster then reads its Kubernetes API with what the control plane
            // publishes now.
            let served = dial(&after, case, "GET", "/api/v1/nodes", None).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: the rotated cluster still serves its Kubernetes API, got {served:?}"
            );
        }
    }
}
