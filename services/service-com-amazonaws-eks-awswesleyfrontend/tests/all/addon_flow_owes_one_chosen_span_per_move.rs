// SPDX-License-Identifier: CC0-1.0

//! WHAT AN ADD-ON FLOW COSTS A CLIENT THAT DRIVES IT: the settlement each of its
//! asynchronous moves is owed.
//!
//! The RULE under test: **each asynchronous move this service owes an add-on is owed in
//! the span the thing a client does next can OBSERVE it in. The install and the change are
//! observed in the accepting call's own answer (`CREATING`, `InProgress`), so they are owed
//! in the span a client's next call lands inside and the PROBE after that call already
//! finds settled — the span this service owes the other moves a client waits on (a
//! cluster's activation, a node group's, a cluster update's). A REMOVAL is not: every call
//! that observes a teardown — the read that reports the add-on `DELETING`, the repeat
//! delete, the install of the same name refused while it is still on the cluster — arrives
//! AFTER the accepting one, so it is owed a span that OUTLASTS that call, and inside the
//! window every owed move of this service falls due in. A client drives such a flow by
//! making the accepting call and then polling for its terminal state, on an interval of its
//! own sized for a service that takes minutes over these moves: only the moves whose span
//! closes before the probe cost the flow none of those intervals.**
//!
//! The rows differ along what the rule generalises over: WHICH move of the flow is owed —
//! the install `CreateAddon` answers `CREATING` with, the change `UpdateAddon` answers
//! `InProgress` with, and the removal `DeleteAddon` answers `DELETING` with. Each row's
//! bounds are WRITTEN OUT rather than named, so a change to any of the constants in the
//! alias chain behind them cannot keep this suite green.
//!
//! The other half of the rule — that the span still OUTLASTS the calls made inside the
//! accepting call's own reply, so the transitional status and the state refusals it carries
//! stay readable — is pinned next door by `addon_owed_move_spans.rs`, which reads each of
//! them back with no wait at all; and that the configured replica count reaches the
//! workload is pinned by `addon_configuration_reaches_the_workload.rs`, whose helpers the
//! driven case below reuses rather than copying.
//!
//! Nothing here measures elapsed time or sleeps a span out: the spans are compared with
//! bounds this file states, and every settled state is reached by re-reading until it holds
//! or a generous deadline passes.

use std::time::Duration;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ADDON_ACTIVATION_DELAY, ADDON_DELETION_DELAY, ADDON_UPDATE_COMPLETION_DELAY,
    DRIVEN_MOVE_SETTLEMENT_DELAY, OWED_MOVE_SETTLEMENT_WINDOW, UPDATE_COMPLETION_DELAY,
};

use crate::addon_catalog_publication::configuration_schema;
use crate::addon_configuration_reaches_the_workload::{
    addon_until, deployment_path, deployment_until, shipped_replicas, update_addon, ADDON,
};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version};
use crate::kubernetes_api::dial;
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// The shortest gap there can be before the accepting caller's NEXT request: that caller
/// has to be answered first, so nothing it sends arrives sooner than one round trip.
/// Written out rather than named — see the module docs.
const SHORTEST_GAP_BEFORE_THE_NEXT_REQUEST: Duration = Duration::from_millis(10);

/// RULE: each move of the add-on flow is owed in a span bounded on BOTH sides — NON-ZERO,
/// so the accepting call answers with the transitional status and the refusals that status
/// carries stand for the whole span, and bounded above by the LAST call that has to
/// observe that move: the probe after the accepting call for the moves it reports settled,
/// and the window every owed move falls due in for the removal, whose observers all arrive
/// after the call that accepted it.
#[test]
fn every_move_of_an_addon_flow_is_owed_in_the_span_this_service_owes_its_chosen_moves() {
    // The rows: the two moves an add-on's clock owes that the accepting call itself
    // reports, with the span each is owed in.
    let settled_for_the_probe: [(&str, Duration); 2] = [
        ("the install, answered CREATING", ADDON_ACTIVATION_DELAY),
        (
            "the change, answered InProgress",
            ADDON_UPDATE_COMPLETION_DELAY,
        ),
    ];
    for (case, span) in settled_for_the_probe {
        assert!(
            span > Duration::ZERO,
            "case {case:?}: a move owed at the instant of the call that accepted it reports \
             no transitional status at all, got {span:?}"
        );
        assert!(
            span <= SHORTEST_GAP_BEFORE_THE_NEXT_REQUEST,
            "case {case:?}: a move owed in more than {SHORTEST_GAP_BEFORE_THE_NEXT_REQUEST:?} \
             is not settled when the client's probe arrives, which costs the flow a whole \
             poll interval, got {span:?}"
        );
        assert_eq!(
            span, UPDATE_COMPLETION_DELAY,
            "case {case:?}: expected the span a cluster update is owed in \
             ({UPDATE_COMPLETION_DELAY:?}), got {span:?}"
        );
        assert_eq!(
            span, DRIVEN_MOVE_SETTLEMENT_DELAY,
            "case {case:?}: expected the span this service owes every move a client drives a \
             flow through ({DRIVEN_MOVE_SETTLEMENT_DELAY:?}), got {span:?}"
        );
    }

    // And the removal, whose observers are all later REQUESTS: the span has to outlast
    // the accepting call for any of them to find the add-on at all, and stay inside the
    // window every owed move of this service falls due in.
    let case = "the removal, answered DELETING";
    assert!(
        ADDON_DELETION_DELAY > SHORTEST_GAP_BEFORE_THE_NEXT_REQUEST,
        "case {case:?}: a removal owed within {SHORTEST_GAP_BEFORE_THE_NEXT_REQUEST:?} is over \
         before the first call that reads it arrives, so the add-on is never observed \
         DELETING, got {ADDON_DELETION_DELAY:?}"
    );
    assert!(
        ADDON_DELETION_DELAY < OWED_MOVE_SETTLEMENT_WINDOW,
        "case {case:?}: every move this service owes falls due inside \
         {OWED_MOVE_SETTLEMENT_WINDOW:?}, got {ADDON_DELETION_DELAY:?}"
    );
}

/// RULE, driven: a client that makes all three accepting calls on one cluster in ONE
/// session reads the transitional status off each of them and then reaches each terminal
/// state by looking again — the half the sibling suites do not assert, over the helpers
/// they own.
#[tokio::test]
async fn one_session_reads_the_transitional_status_of_every_move_it_drives() {
    let cluster = "addon-flow-owes-one-chosen-span-per-move";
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

    // The build the catalogue offers THIS cluster, and the replica count that build
    // ships — both read the way a client reads them.
    let kubernetes_version = default_cluster_version(&router).await;
    let builds = catalog_builds(&router, ADDON, &kubernetes_version).await;
    let pinned = builds
        .first()
        .and_then(|build| build["addonVersion"].as_str())
        .unwrap_or_else(|| panic!("setup: the catalogue publishes a build of {ADDON}"))
        .to_string();
    let document = configuration_schema(&router, ADDON, &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);
    let installed = shipped + 1;

    // The install.
    let created = create_addon(
        &router,
        cluster,
        &serde_json::json!({
            "addonName": ADDON,
            "addonVersion": pinned,
            "configurationValues":
                serde_json::json!({ replica_key.as_str(): installed }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the install: expected 200 from CreateAddon, got {created:?}"
    );
    assert_eq!(
        created.body["addon"]["status"],
        serde_json::json!("CREATING"),
        "the install: the accepting call reports the transitional status, got {created:?}"
    );
    addon_until(&router, cluster, "the install", "the install settled", |answer| {
        answer.body["addon"]["status"] == serde_json::json!("ACTIVE")
    })
    .await;
    deployment_until(
        &config,
        "the install",
        "the installed count reached the workload",
        |status, body| {
            status == 200
                && body["spec"]["replicas"] == serde_json::json!(installed)
                && body["status"]["readyReplicas"] == serde_json::json!(installed)
        },
    )
    .await;

    // The change, on the very same session.
    let updated = update_addon(
        &router,
        cluster,
        &serde_json::json!({
            "configurationValues": serde_json::json!({ replica_key.as_str(): shipped }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "the change: expected 200 from UpdateAddon, got {updated:?}"
    );
    assert_eq!(
        updated.body["update"]["status"],
        serde_json::json!("InProgress"),
        "the change: the accepting call reports the transitional status, got {updated:?}"
    );
    addon_until(&router, cluster, "the change", "the change settled", |answer| {
        answer.body["addon"]["status"] == serde_json::json!("ACTIVE")
            && answer.body["addon"]["configurationValues"]
                == serde_json::json!(
                    serde_json::json!({ replica_key.as_str(): shipped }).to_string()
                )
    })
    .await;
    deployment_until(
        &config,
        "the change",
        "the changed count reached the workload",
        |status, body| {
            status == 200
                && body["spec"]["replicas"] == serde_json::json!(shipped)
                && body["status"]["readyReplicas"] == serde_json::json!(shipped)
        },
    )
    .await;

    // And the removal, still inside it.
    let deleted = delete_addon(&router, cluster, ADDON, Some(false)).await;
    assert_eq!(
        deleted.status, 200,
        "the removal: expected 200 from DeleteAddon, got {deleted:?}"
    );
    assert_eq!(
        deleted.body["addon"]["status"],
        serde_json::json!("DELETING"),
        "the removal: the accepting call reports the transitional status, got {deleted:?}"
    );
    addon_until(&router, cluster, "the removal", "the removal finished", |answer| {
        answer.status == 404
    })
    .await;
    let gone = dial(&config, "the removal", "GET", &deployment_path(), None).await;
    assert_eq!(
        gone.status, 404,
        "the removal: the workload leaves the cluster with the add-on, got {gone:?}"
    );
}
