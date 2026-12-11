// SPDX-License-Identifier: CC0-1.0

//! The weekly MAINTENANCE WINDOW a cluster carries: the span the service accepts, and what a
//! cluster keeps when a request names one it does not.
//!
//! The rule under test, over a SET of windows rather than one recorded request: a window is
//! written `ddd:hh24:mi-ddd:hh24:mi` in UTC and must span at least the published minimum, so a
//! shorter one is the modelled `InvalidParameterValueException` and leaves the cluster with the
//! window it already had — on the create that sets a window and on the update that replaces
//! one alike.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this service
//! mounted on one shared engine, driven over `awsJson1_1` exactly as a client drives it.

use serde_json::json;

use super::{call, error_code, error_message, ok, poll_cluster_status, router};

/// The fewest minutes a maintenance window may span, from the service's own published floor
/// (`MaintenanceWindow`: "The minimum maintenance window is a 60 minute period").
const MIN_MINUTES: i64 =
    service_com_amazonaws_memorydb_amazonmemorydb::state::MIN_MAINTENANCE_WINDOW_MINUTES;

/// One window to try: what it is written as, and whether the service accepts it.
struct Window {
    case: &'static str,
    written: &'static str,
    accepted: bool,
}

/// The windows the rule is read over: at the published bound, past it, one minute under it,
/// one that spans nothing at all, and one that wraps the week — so the span rather than the
/// spelling is what decides.
const WINDOWS: &[Window] = &[
    Window {
        case: "exactly the published minimum",
        written: "sun:05:00-sun:06:00",
        accepted: true,
    },
    Window {
        case: "longer than the minimum",
        written: "wed:22:30-thu:01:00",
        accepted: true,
    },
    Window {
        case: "a window that wraps the week",
        written: "sat:23:00-sun:01:00",
        accepted: true,
    },
    Window {
        case: "half the minimum",
        written: "mon:05:00-mon:05:30",
        accepted: false,
    },
    Window {
        case: "one minute under the minimum",
        written: "mon:05:00-mon:05:59",
        accepted: false,
    },
    Window {
        case: "a window that spans nothing",
        written: "tue:05:00-tue:05:00",
        accepted: false,
    },
];

/// The sentence the service refuses a too-short window with, built from the published floor
/// rather than from one recorded run.
fn too_short() -> String {
    format!("Maintenance window must be at least {MIN_MINUTES} minutes.")
}

/// RULE: a cluster's maintenance window must span at least the published minimum; a create
/// that names a shorter one is the modelled `InvalidParameterValueException` and persists no
/// cluster at all.
#[tokio::test]
async fn a_create_takes_only_a_window_at_or_over_the_published_minimum() {
    let router = router();
    for (index, window) in WINDOWS.iter().enumerate() {
        let case = window.case;
        let name = format!("window-{index}");
        let (status, body) = call(
            &router,
            "CreateCluster",
            &json!({
                "ClusterName": name,
                "NodeType": "db.t4g.small",
                "ACLName": "open-access",
                "MaintenanceWindow": window.written,
            }),
        )
        .await;
        if window.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: the window {:?} must be accepted, got {status} with {body}",
                window.written
            );
            let described = ok(
                &router,
                "DescribeClusters",
                &json!({ "ClusterName": name }),
                case,
            )
            .await;
            assert_eq!(
                described["Clusters"][0]["MaintenanceWindow"],
                json!(window.written),
                "case {case:?}: the cluster must carry the window it was created with, got \
                 {described}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: the window {:?} must be the modelled refusal, got {status} with \
             {body}",
            window.written
        );
        assert_eq!(
            error_message(&body, case),
            too_short(),
            "case {case:?}: expected the service's own sentence, got {body}"
        );
        let (status, body) = call(
            &router,
            "DescribeClusters",
            &json!({ "ClusterName": name }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ClusterNotFoundFault"),
            "case {case:?}: a refused create must persist no cluster, got {status} with {body}"
        );
    }
}

/// RULE: the same floor governs an update, and a refused update leaves the cluster with the
/// window it already had.
#[tokio::test]
async fn an_update_keeps_the_window_a_refused_request_did_not_replace() {
    let router = router();
    let case = "a window replaced, then a refused replacement";
    let held = "sun:05:00-sun:06:00";
    ok(
        &router,
        "CreateCluster",
        &json!({
            "ClusterName": "updated",
            "NodeType": "db.t4g.small",
            "ACLName": "open-access",
            "MaintenanceWindow": held,
        }),
        case,
    )
    .await;

    // A window the service accepts replaces the one the cluster carried — once the cluster
    // is serving, which is the only state a modification is served in.
    let replacement = "fri:01:00-fri:03:00";
    poll_cluster_status(&router, "updated", "available", case).await;
    let updated = ok(
        &router,
        "UpdateCluster",
        &json!({ "ClusterName": "updated", "MaintenanceWindow": replacement }),
        case,
    )
    .await;
    assert_eq!(
        updated["Cluster"]["MaintenanceWindow"],
        json!(replacement),
        "case {case:?}: an accepted update must report the window it set, got {updated}"
    );

    // Every window the create path refuses, the update path refuses too — and the cluster
    // keeps the window it has.
    for window in WINDOWS.iter().filter(|window| !window.accepted) {
        let case = window.case;
        let (status, body) = call(
            &router,
            "UpdateCluster",
            &json!({ "ClusterName": "updated", "MaintenanceWindow": window.written }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: the window {:?} must be the modelled refusal, got {status} with \
             {body}",
            window.written
        );
        assert_eq!(
            error_message(&body, case),
            too_short(),
            "case {case:?}: expected the service's own sentence, got {body}"
        );
        let described = ok(
            &router,
            "DescribeClusters",
            &json!({ "ClusterName": "updated" }),
            case,
        )
        .await;
        assert_eq!(
            described["Clusters"][0]["MaintenanceWindow"],
            json!(replacement),
            "case {case:?}: a refused update must leave the window the cluster had, got \
             {described}"
        );
    }
}
