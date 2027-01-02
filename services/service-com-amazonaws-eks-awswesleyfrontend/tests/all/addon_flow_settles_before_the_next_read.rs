// SPDX-License-Identifier: CC0-1.0

//! The add-on install → reconfigure → remove flow as a POLLING client meets it: how many
//! reads each move of it costs.
//!
//! The RULE under test: **every move this service owes an add-on that its own accepting call
//! reports is settled by the time the client's NEXT request arrives — the call that ACCEPTS
//! the move answers the transitional status (`CREATING`, `UPDATING`), and the FIRST read made
//! after it answers the settled one, with the add-on's in-cluster workload already carrying
//! what the move configured.** A client waits on such a move by polling, and a poll loop
//! probes before it sleeps: a probe that still finds the move owed costs the flow not the
//! span but the whole interval it then sleeps through, sized for a service that takes
//! minutes. A flow of four such moves therefore reaches no verdict at all inside the session
//! a client gives it, while a flow whose every move is settled by the next probe reaches its
//! verdict in one pass. The REMOVAL is the one move this cannot hold of: every call that
//! observes a teardown arrives after the one that accepted it, so the first read after
//! `DeleteAddon` reports the add-on `DELETING` and it is gone once the clock has finished
//! the removal.
//!
//! What this adds to the suites beside it: `addon_configuration_reaches_the_workload.rs`
//! drives the same install, reconfiguration and removal but waits for each state in a poll
//! loop, so it would still pass if every move cost a client a whole interval;
//! `addon_install_settles_its_in_cluster_workload.rs` pins the FIRST read of the WORKLOAD
//! after the control plane has settled; `addon_flow_owes_one_chosen_span_per_move.rs` pins the
//! SPANS those moves are owed in, as durations of this service's own records; and
//! `addon_transitional_state.rs` pins the transitional statuses themselves with their due
//! instants held open. This suite is the CLIENT's side of the same rule: it reads each move
//! its accepting call reports settled exactly ONCE — no loop over those — which is what says
//! the flow costs a polling client no interval per move, and it ends where a client's session
//! does, on the refusal a change to the removed add-on is answered with.
//!
//! The rows differ along what the rule generalises over: the replica count the install asks
//! for, the direction the reconfiguration then moves it (up and down), and whether the
//! install pins a build of the catalogue or takes the default one.
//!
//! Nothing here sleeps, waits a span out or measures elapsed time: the one move a later
//! request has to observe — the removal — is followed by LOOKING AGAIN until the add-on is
//! gone, and every other assertion is about what ONE request answers.

use serde_json::{json, Value};

use crate::addon_catalog_publication::configuration_schema;
use crate::addon_configuration_reaches_the_workload::{
    deployment_path, shipped_replicas, update_addon, ADDON,
};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{error_code, read_until, Answer};

/// The statuses the accepting call of each move answers, as `AddonStatus` carries them.
const CREATING: &str = "CREATING";
const DELETING: &str = "DELETING";

/// The status an install and a change settle in.
const ACTIVE: &str = "ACTIVE";

/// The status the asynchronous `Update` an `UpdateAddon` answers with carries while the
/// change it tracks is still in flight.
const IN_PROGRESS: &str = "InProgress";

/// The workload the add-on of this suite runs, read back over the cluster's own API exactly
/// ONCE.
async fn read_workload(config: &Kubeconfig, case: &str) -> (u16, Value) {
    let read = dial(config, case, "GET", &deployment_path(), None).await;
    (read.status, read.body)
}

/// The `configurationValues` document an install or a change carries: the replica count the
/// published schema declares, set to `replicas`.
fn configured(replica_key: &str, replicas: u64) -> String {
    json!({ replica_key: replicas }).to_string()
}

/// The status the add-on of `answer` reports, read through the accessor this crate's harness
/// already exposes for that member ([`Answer::addon`]).
fn reported_status(answer: &Answer) -> &Value {
    &answer.addon()["status"]
}

/// RULE: each move of the install → reconfigure → remove flow is settled for the client's
/// next request, so the flow costs a polling client no interval per move.
#[tokio::test]
async fn every_move_of_the_add_on_flow_is_settled_for_the_next_read() {
    let cluster = "addon-flow-settles-before-the-next-read";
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

    // The builds the catalogue offers THIS cluster, and the replica count the build ships,
    // both read the way a client reads them.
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
    let document = configuration_schema(&router, ADDON, &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);

    // Rows: the count the install asks for, the count the change then asks for, and the
    // build the install pins.
    let rows: &[(&str, Option<String>, u64, u64)] = &[
        (
            "installed one past the shipped count, changed back down to it, at a pinned build",
            Some(pinned.clone()),
            shipped + 1,
            shipped,
        ),
        (
            "installed at the shipped count, changed upward, at the catalogue's default build",
            None,
            shipped,
            shipped + 2,
        ),
    ];

    for (case, build, installed, reconfigured) in rows {
        let case = *case;

        // THE INSTALL. The accepting call answers the transitional status: a caller acting
        // straight after it still sees the install running.
        let mut request = json!({
            "addonName": ADDON,
            "configurationValues": configured(&replica_key, *installed),
            "resolveConflicts": "OVERWRITE",
        });
        if let Some(build) = build {
            request["addonVersion"] = json!(build);
        }
        let created = create_addon(&router, cluster, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {created:?}"
        );
        assert_eq!(
            reported_status(&created),
            &json!(CREATING),
            "case {case:?}: the call that accepted the install reports it running, got {:?}",
            reported_status(&created)
        );

        // ONE read: the install is settled by the time it arrives.
        let described = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (described.status, reported_status(&described)),
            (200, &json!(ACTIVE)),
            "case {case:?}: the first read after the install must find it settled, got \
             {described:?}"
        );
        assert_eq!(
            described.body["addon"]["configurationValues"],
            request["configurationValues"],
            "case {case:?}: that read reports the configuration installed, got {described:?}"
        );

        // And ONE read of the workload it applied, over the cluster's own API.
        let (status, workload) = read_workload(&config, case).await;
        assert_eq!(
            (
                status,
                &workload["spec"]["replicas"],
                &workload["status"]["readyReplicas"],
            ),
            (200, &json!(installed), &json!(installed)),
            "case {case:?}: the first read of the workload must run the configured replicas, \
             got {status} with {workload:?}"
        );

        // THE CHANGE. The accepted update is answered in flight, and is settled for the next
        // read — both on the add-on and on the workload it reconciles.
        let updated = update_addon(
            &router,
            cluster,
            &json!({
                "configurationValues": configured(&replica_key, *reconfigured),
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
        );
        assert_eq!(
            updated.body["update"]["status"],
            json!(IN_PROGRESS),
            "case {case:?}: the call that accepted the change answers it in flight, got \
             {updated:?}"
        );
        let changed = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (changed.status, reported_status(&changed)),
            (200, &json!(ACTIVE)),
            "case {case:?}: the first read after the change must find it settled, got {changed:?}"
        );
        let (status, workload) = read_workload(&config, case).await;
        assert_eq!(
            (
                status,
                &workload["spec"]["replicas"],
                &workload["status"]["readyReplicas"],
            ),
            (200, &json!(reconfigured), &json!(reconfigured)),
            "case {case:?}: the first read of the workload after the change must run the \
             reconfigured replicas, got {status} with {workload:?}"
        );

        // THE REMOVAL. The accepting call answers the removal running, and so does the read
        // a client makes straight after it: every call that observes a teardown arrives
        // after the one that accepted it. Once the clock has finished the removal the add-on
        // is gone, the workload is off the cluster, and a change to the add-on is refused as
        // the API models a resource it does not hold.
        let deleted = delete_addon(&router, cluster, ADDON, Some(false)).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
        );
        assert_eq!(
            reported_status(&deleted),
            &json!(DELETING),
            "case {case:?}: the call that accepted the removal reports it running, got {:?}",
            reported_status(&deleted)
        );
        let deleting = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (deleting.status, reported_status(&deleting)),
            (200, &json!(DELETING)),
            "case {case:?}: the read made inside the removal must still find the add-on, got \
             {deleting:?}"
        );
        let gone = read_until(
            case,
            "the removal to finish",
            || describe_addon(&router, cluster, ADDON),
            |answer| answer.status != 200,
        )
        .await;
        assert_eq!(
            (gone.status, error_code(&gone).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: once the clock has finished the removal the add-on is gone, got \
             {gone:?}"
        );
        let (status, workload) = read_workload(&config, case).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the first read of the workload after the removal must find it off \
             the cluster, got {status} with {workload:?}"
        );
        let refused = update_addon(
            &router,
            cluster,
            &json!({ "configurationValues": configured(&replica_key, shipped) }),
        )
        .await;
        assert_eq!(
            (refused.status, error_code(&refused).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a change to an add-on that is gone is refused as a missing \
             resource, got {refused:?}"
        );
    }
}
