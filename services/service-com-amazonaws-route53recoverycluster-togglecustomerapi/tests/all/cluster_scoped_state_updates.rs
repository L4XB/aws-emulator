// SPDX-License-Identifier: CC0-1.0

//! WHICH routing-control switches a cluster endpoint of this API reads and MOVES, end to
//! end over both planes.
//!
//! The rule under test: this is Route 53 ARC's CLUSTER data plane and a client reaches it
//! at an endpoint of ONE cluster ("You access one of the endpoints for the cluster to get
//! or update the routing control state", "You must specify Regional endpoints when you
//! work with API cluster operations to get or update routing control states"), so which
//! cluster a request is about comes from the ADDRESS it was sent to: a routing control
//! another cluster hosts is served at THAT cluster's endpoint and is as unknown here as one
//! the control plane never minted, for a read and for a state update alike
//! (`smithy_query(query="doc",shape="UpdateRoutingControlStates",model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
//! `crate::cluster_scoped_listing` is the same rule's suite for the listing side, which the
//! update side cannot disagree with.
//!
//! Every call goes to the address the CONTROL plane published for the cluster
//! (`Cluster.ClusterEndpoints[].Endpoint`), which is how a client finds a cluster endpoint
//! at all, over the wire the real SDK uses (`POST` with
//! `X-Amz-Target: ToggleCustomerAPI.<Op>` and an awsJson1_0 body).
//!
//! The rows span what the rule generalises over: three clusters differing in how much they
//! host (two panels with three controls between them, one panel with two, and a cluster
//! whose only panel is the one it was created with, hosting nothing); every routing control
//! of every other cluster as the resource named; each of the three operations that take a
//! `RoutingControlArn` — the read, the single update and the batch — the batch at one and
//! two entries and in both entry orders; both path forms an SDK sends a published endpoint
//! under; and the address that names no cluster, which is this emulator's own endpoint.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;

use super::common::{
    call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    error_code, error_message, published_endpoint, Control, REGION, RESOURCE_NOT_FOUND_STATUS,
};

/// The base this emulator is reachable at for these rows: the published endpoints are
/// addresses on it, and every row dials exactly what was published.
const BASE: &str = "https://127.0.0.1:39617";

/// The member of a batch entry a refusal about one entry's ARN names, as a client reads it
/// (`UpdateRoutingControlStateEntries.RoutingControlArn`).
const ENTRY_ROUTING_CONTROL_ARN: &str = "UpdateRoutingControlStateEntries.RoutingControlArn";

/// The path forms an SDK sends a published endpoint under: the endpoint's own path, and
/// that path with this protocol's bare `/` request URI appended to it.
const SUFFIXES: &[&str] = &["", "/"];

/// One cluster of the fixture: its ARN, the address it publishes for this data plane, and
/// every routing control created on it.
struct Cluster {
    /// The name the cluster was created under, which names the case.
    name: &'static str,
    arn: String,
    /// The address `DescribeCluster` published for it.
    endpoint: String,
    controls: Vec<Control>,
}

/// One control panel of the fixture's layout: its name and the routing controls created in
/// it.
type PanelLayout = (&'static str, &'static [&'static str]);

/// The fixture: three clusters created through the CONTROL plane — the only way a routing
/// control exists — each with the address it publishes for this data plane.
///
/// They differ in how much they host: two panels with three controls between them, one
/// panel with two, and a cluster hosting nothing at all. Control names repeat across
/// clusters, so nothing can be told apart by name.
async fn fixture(router: &MultiServiceRouter) -> Vec<Cluster> {
    let layout: &[(&'static str, &'static [PanelLayout])] = &[
        (
            "alpha",
            &[
                ("alpha-panel-one", &["control-a", "control-b"]),
                ("alpha-panel-two", &["control-a"]),
            ],
        ),
        ("beta", &[("beta-panel-one", &["control-a", "control-b"])]),
        ("gamma", &[]),
    ];

    let mut clusters = Vec::new();
    for (name, panels) in layout {
        let arn = create_cluster(router, &format!("toggle-scoped-{name}")).await;
        let mut controls = Vec::new();
        for (panel_name, control_names) in *panels {
            let panel = create_control_panel(router, &arn, panel_name).await;
            for control_name in *control_names {
                controls.push(create_routing_control(router, &panel, control_name).await);
            }
        }
        let endpoint = published_endpoint(router, &arn, REGION, name).await;
        clusters.push(Cluster {
            name,
            arn,
            endpoint,
            controls,
        });
    }
    clusters
}

/// One entry of a batch update.
fn entry(arn: &str, state: &str) -> Value {
    json!({ "RoutingControlArn": arn, "RoutingControlState": state })
}

/// A batch update request carrying `entries`.
fn batch(entries: Vec<Value>) -> Value {
    json!({ "UpdateRoutingControlStateEntries": entries })
}

/// The operation that addresses a SET of routing controls rather than any one of them, whose
/// not-found refusal therefore states that one or more of them was not found.
const BATCH_UPDATE: &str = "UpdateRoutingControlStates";

/// Assert that `status` and `body` are this API's answer for a routing control the endpoint
/// dialled does not serve: the not-found class, reporting the ARN the request carried, and
/// worded for how many resources `operation` addresses — the read and the single update name
/// that ARN, the batch states only that one or more of its entries was not found.
fn assert_not_served(case: &str, arn: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, RESOURCE_NOT_FOUND_STATUS,
        "case {case}: a routing control of another cluster is not served here, got {status} \
         with {body}"
    );
    assert_eq!(
        error_code(body),
        "ResourceNotFoundException",
        "case {case}: expected the not-found class, got {body}"
    );
    let expected = if operation == BATCH_UPDATE {
        "One or more resources not found".to_string()
    } else {
        format!("Routing Control '{arn}' not found")
    };
    assert_eq!(
        error_message(body),
        expected,
        "case {case}: expected the not-found sentence {expected:?}, got {body}"
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(arn),
        "case {case}: the refusal reports the ARN the request carried, got {body}"
    );
    assert_eq!(
        body["resourceType"].as_str(),
        Some("RoutingControl"),
        "case {case}: the refusal reports the kind of resource looked up, got {body}"
    );
}

/// The state `GetRoutingControlState` reports for `arn` at `endpoint`, expecting success.
async fn state_at(
    router: &MultiServiceRouter,
    endpoint: &str,
    arn: &str,
    case: &str,
) -> String {
    let (status, body) = call_at(
        router,
        endpoint,
        "/",
        "GetRoutingControlState",
        &json!({ "RoutingControlArn": arn }),
        case,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: GetRoutingControlState for {arn} must answer 200 at its own cluster's \
         {endpoint}, got {status} with {body}"
    );
    body["RoutingControlState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: RoutingControlState is required, got {body}"))
        .to_string()
}

/// Assert every routing control of the fixture reads `expected` at its own cluster's
/// endpoint — the check that a refused call moved nothing anywhere.
async fn assert_every_switch(
    router: &MultiServiceRouter,
    clusters: &[Cluster],
    expected: &str,
    case: &str,
) {
    for cluster in clusters {
        for control in &cluster.controls {
            let read = state_at(router, &cluster.endpoint, &control.arn, case).await;
            assert_eq!(
                read, expected,
                "case {case}: {} on cluster {} must read {expected}, got {read}",
                control.arn, cluster.name
            );
        }
    }
}

/// RULE: a state call sent to a cluster's endpoint serves only the routing controls that
/// cluster hosts, so one hosted on another cluster is answered the not-found refusal and
/// its switch is not moved — whichever of the three operations named it, and whatever else
/// the batch carried.
#[tokio::test]
async fn a_routing_control_of_another_cluster_is_not_served_at_this_endpoint() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;

    for cluster in &clusters {
        // One of the dialled cluster's OWN controls, to pair a foreign entry with — a
        // cluster hosting none contributes only the foreign-only rows.
        let own = cluster.controls.first().map(|control| control.arn.clone());

        for other in &clusters {
            if other.arn == cluster.arn {
                continue;
            }
            for foreign in &other.controls {
                for suffix in SUFFIXES {
                    // (how the request named it, the operation, the request body)
                    let mut rows: Vec<(String, &str, Value)> = vec![
                        (
                            "the read".to_string(),
                            "GetRoutingControlState",
                            json!({ "RoutingControlArn": foreign.arn }),
                        ),
                        (
                            "the single update".to_string(),
                            "UpdateRoutingControlState",
                            json!({
                                "RoutingControlArn": foreign.arn,
                                "RoutingControlState": "On",
                            }),
                        ),
                        (
                            "a one-entry batch".to_string(),
                            "UpdateRoutingControlStates",
                            batch(vec![entry(&foreign.arn, "On")]),
                        ),
                    ];
                    if let Some(own) = &own {
                        // Both orders: which cluster the batch is held to is the address
                        // dialled, so the entry order cannot change the answer.
                        rows.push((
                            "a batch whose second entry is the other cluster's".to_string(),
                            "UpdateRoutingControlStates",
                            batch(vec![entry(own, "On"), entry(&foreign.arn, "On")]),
                        ));
                        rows.push((
                            "a batch whose first entry is the other cluster's".to_string(),
                            "UpdateRoutingControlStates",
                            batch(vec![entry(&foreign.arn, "On"), entry(own, "On")]),
                        ));
                    }

                    for (named, operation, request) in rows {
                        let case = format!(
                            "{named} of {}'s {} at cluster {}'s {}{suffix}",
                            other.name, foreign.name, cluster.name, cluster.endpoint
                        );
                        let (status, body) =
                            call_at(&router, &cluster.endpoint, suffix, operation, &request, &case)
                                .await;
                        assert_not_served(&case, &foreign.arn, operation, status, &body);
                    }
                }
            }
        }
    }

    // Every row above was refused, so no switch of the fixture moved — not the foreign
    // control the request named, and not the own control a mixed batch carried beside it.
    assert_every_switch(&router, &clusters, "Off", "a refused request").await;
}

/// RULE: a state update sent to the endpoint of the cluster that hosts the routing control
/// moves that switch, and the state it leaves is the one read back at that same endpoint —
/// one entry or several, the single update or the batch.
#[tokio::test]
async fn a_switch_is_moved_and_read_back_at_its_own_clusters_endpoint() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;

    // The state every switch of the fixture is expected to be in: a routing control is
    // created `Off`, and only an update at its own cluster's endpoint moves it.
    let mut expected: BTreeMap<String, &str> = clusters
        .iter()
        .flat_map(|cluster| cluster.controls.iter())
        .map(|control| (control.arn.clone(), "Off"))
        .collect();

    for cluster in &clusters {
        if cluster.controls.is_empty() {
            continue;
        }
        let arns: Vec<String> = cluster
            .controls
            .iter()
            .map(|control| control.arn.clone())
            .collect();

        // The batch moves every one of this cluster's controls at its own endpoint.
        let case = format!(
            "a batch of cluster {}'s {} controls at {}",
            cluster.name,
            arns.len(),
            cluster.endpoint
        );
        let (status, body) = call_at(
            &router,
            &cluster.endpoint,
            "",
            "UpdateRoutingControlStates",
            &batch(arns.iter().map(|arn| entry(arn, "On")).collect()),
            &case,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a batch of this cluster's own controls is served here, got {status} \
             with {body}"
        );
        for arn in &arns {
            let read = state_at(&router, &cluster.endpoint, arn, &case).await;
            assert_eq!(
                read, "On",
                "case {case}: {arn} must read On after the batch, got {read}"
            );
            expected.insert(arn.clone(), "On");
        }

        // And the single update, the one-entry case of the same write path, moves one back.
        let case = format!(
            "the single update of cluster {}'s {} at {}",
            cluster.name, cluster.controls[0].name, cluster.endpoint
        );
        let (status, body) = call_at(
            &router,
            &cluster.endpoint,
            "/",
            "UpdateRoutingControlState",
            &json!({ "RoutingControlArn": arns[0], "RoutingControlState": "Off" }),
            &case,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a control this cluster hosts is served here, got {status} with {body}"
        );
        let read = state_at(&router, &cluster.endpoint, &arns[0], &case).await;
        assert_eq!(
            read, "Off",
            "case {case}: the state set at this endpoint is the state read back here, got {read}"
        );
        expected.insert(arns[0].clone(), "Off");

        // Nothing else moved: every other switch of the fixture — on this cluster and on
        // every other — still reads the state its own endpoint was last told to set.
        for other in &clusters {
            for control in &other.controls {
                let read = state_at(&router, &other.endpoint, &control.arn, &case).await;
                assert_eq!(
                    read,
                    expected[&control.arn],
                    "case {case}: {} on cluster {} must read {}, got {read}",
                    control.arn,
                    other.name,
                    expected[&control.arn]
                );
            }
        }
    }
}

/// RULE: an address that names no cluster — this emulator's own endpoint, which is no
/// cluster's — is held to none, so a batch there is held to the single cluster its own
/// entries name, and which cluster that is never depends on the order they were listed in.
#[tokio::test]
async fn an_address_that_names_no_cluster_holds_a_batch_to_one_cluster() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;
    let first = &clusters[0];
    let second = &clusters[1];

    // A batch inside ONE cluster is served at an address naming no cluster.
    let within: Vec<Value> = first
        .controls
        .iter()
        .map(|control| entry(&control.arn, "On"))
        .collect();
    let case = format!("a batch inside cluster {} at {BASE}", first.name);
    let (status, body) = call_at(
        &router,
        BASE,
        "/",
        "UpdateRoutingControlStates",
        &batch(within),
        &case,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: a batch inside one cluster is served at an address naming none, got \
         {status} with {body}"
    );
    for control in &first.controls {
        let read = state_at(&router, &first.endpoint, &control.arn, &case).await;
        assert_eq!(
            read, "On",
            "case {case}: {} must read On after the batch, got {read}",
            control.arn
        );
    }

    // A batch spanning two clusters is refused there, in either order, with the same
    // sentence: the refusal is about the entry ARNs and names that member.
    let across = [
        (
            "with the other cluster's entry second",
            vec![
                entry(&first.controls[0].arn, "Off"),
                entry(&second.controls[0].arn, "On"),
            ],
        ),
        (
            "with the other cluster's entry first",
            vec![
                entry(&second.controls[0].arn, "On"),
                entry(&first.controls[0].arn, "Off"),
            ],
        ),
    ];
    let mut messages = Vec::new();
    for (ordering, entries) in across {
        let case = format!("a batch spanning two clusters at {BASE} {ordering}");
        let (status, body) = call_at(
            &router,
            BASE,
            "/",
            "UpdateRoutingControlStates",
            &batch(entries),
            &case,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            "All routing controls in the request must be in the same cluster",
            "case {case}: expected the one-cluster sentence, got {body}"
        );
        assert_eq!(
            body["fields"][0]["name"].as_str(),
            Some(ENTRY_ROUTING_CONTROL_ARN),
            "case {case}: the refusal names the member that carried the ARN, got {body}"
        );
        messages.push(error_message(&body));
    }
    assert_eq!(
        messages[0], messages[1],
        "case \"both entry orders\": the refusal must not depend on the order the entries \
         were listed in, got {messages:?}"
    );

    // The refused batches wrote nothing: the first cluster's controls are still as the
    // served batch left them, and the second cluster's are untouched.
    for control in &first.controls {
        let read = state_at(&router, &first.endpoint, &control.arn, "a refused batch").await;
        assert_eq!(
            read, "On",
            "case \"a refused batch\": {} must keep the state the served batch left, got {read}",
            control.arn
        );
    }
    for control in &second.controls {
        let read = state_at(&router, &second.endpoint, &control.arn, "a refused batch").await;
        assert_eq!(
            read, "Off",
            "case \"a refused batch\": {} must be untouched, got {read}",
            control.arn
        );
    }
}
