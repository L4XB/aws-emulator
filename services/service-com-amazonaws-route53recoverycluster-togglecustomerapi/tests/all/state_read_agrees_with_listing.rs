// SPDX-License-Identifier: CC0-1.0

//! WHETHER the two reporting operations of this API agree about what ONE cluster endpoint
//! serves, end to end over both planes.
//!
//! The rule under test: this is Route 53 ARC's CLUSTER data plane and a client reaches it at
//! an endpoint of ONE cluster ("You access one of the endpoints for the cluster to get or
//! update the routing control state", "You must specify Regional endpoints when you work
//! with API cluster operations to get or update routing control states"), so WHICH routing
//! controls an address serves is a property of the address and not of the operation asked
//! at it: at one address `GetRoutingControlState` answers a routing control exactly when the
//! unfiltered `ListRoutingControls` sent to that same address reports it, and refuses every
//! other routing control the account holds as one it serves none of
//! (`smithy_query(query="doc",shape="GetRoutingControlState",model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
//! `crate::cluster_scoped_listing` and `crate::cluster_scoped_state_updates` pin each side's
//! own answer against the fixture; this suite pins the two sides against EACH OTHER, which
//! is what makes one of them narrowing the registry while the other does not a failure here.
//!
//! Every call goes to the address the CONTROL plane published for the cluster
//! (`Cluster.ClusterEndpoints[].Endpoint`), over the wire the real SDK uses (`POST` with
//! `X-Amz-Target: ToggleCustomerAPI.<Op>` and an awsJson1_0 body).
//!
//! The rows span what the rule generalises over: three clusters differing in how much they
//! host (two panels with three controls between them, one panel with two, and a cluster
//! hosting nothing); every routing control of the account asked for at every one of those
//! addresses, so each row is asked both where it is served and where it is not; switches in
//! both modelled states, so agreement covers the value reported as well as the set; both
//! path forms an SDK sends a published endpoint under; and the address that names no
//! cluster, which is this emulator's own endpoint.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    error_code, error_message, listed_arns, published_endpoint, Control, REGION,
    RESOURCE_NOT_FOUND_STATUS,
};

/// The base this emulator is reachable at for these rows: the published endpoints are
/// addresses on it, and every row dials exactly what was published.
const BASE: &str = "https://127.0.0.1:39703";

/// The path forms an SDK sends a published endpoint under: the endpoint's own path, and that
/// path with this protocol's bare `/` request URI appended to it.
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

/// One address a row is asked at: how the case names it, the endpoint dialled and the path
/// suffix an SDK appends to it.
struct Address {
    label: String,
    endpoint: String,
    suffix: &'static str,
}

/// The fixture: three clusters created through the CONTROL plane — the only way a routing
/// control exists — each with the address it publishes for this data plane.
///
/// They differ in how much they host: two panels with three controls between them, one panel
/// with two, and a cluster whose only panel is the one it was created with, hosting nothing.
/// Control names repeat across clusters, so nothing can be told apart by name.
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
        let arn = create_cluster(router, &format!("agreeing-{name}")).await;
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

/// Every address the rows are asked at: each cluster's own published endpoint under both
/// path forms, and this emulator's own endpoint, which names no cluster.
fn addresses(clusters: &[Cluster]) -> Vec<Address> {
    let mut addresses: Vec<Address> = clusters
        .iter()
        .flat_map(|cluster| {
            SUFFIXES.iter().copied().map(move |suffix| Address {
                label: format!("cluster {}'s endpoint {}{suffix}", cluster.name, cluster.endpoint),
                endpoint: cluster.endpoint.clone(),
                suffix,
            })
        })
        .collect();
    addresses.push(Address {
        label: format!("this emulator's own endpoint {BASE}, which names no cluster"),
        endpoint: BASE.to_string(),
        suffix: "/",
    });
    addresses
}

/// Every `RoutingControl` an unfiltered `ListRoutingControls` reports at `address`, following
/// `NextToken` to the end of the set.
///
/// `bound` is one page more than the account's whole set can need, so a token that never
/// terminates fails the case instead of hanging.
async fn listed_at(router: &MultiServiceRouter, address: &Address, bound: usize) -> Vec<Value> {
    let mut collected = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..(bound + 2) {
        let mut request = serde_json::Map::new();
        if let Some(token) = &next_token {
            request.insert("NextToken".to_string(), json!(token));
        }
        let (status, body) = call_at(
            router,
            &address.endpoint,
            address.suffix,
            "ListRoutingControls",
            &Value::Object(request),
            &address.label,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: expected ListRoutingControls 200, got {status} with {body}",
            address.label
        );
        let page = body
            .get("RoutingControls")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {}: RoutingControls is required, got {body}",
                    address.label
                )
            })
            .clone();
        collected.extend(page);
        next_token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return collected;
        }
    }
    panic!(
        "case {}: ListRoutingControls kept issuing a NextToken past the end of the set",
        address.label
    );
}

/// Move the switch of `arn` to `state` at `endpoint`, which must be the endpoint of the
/// cluster hosting it.
async fn set_state_at(router: &MultiServiceRouter, endpoint: &str, arn: &str, state: &str) {
    let case = format!("setting {arn} to {state} at {endpoint}");
    let (status, body) = call_at(
        router,
        endpoint,
        "/",
        "UpdateRoutingControlState",
        &json!({ "RoutingControlArn": arn, "RoutingControlState": state }),
        &case,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: a control this cluster hosts is served here, got {status} with {body}"
    );
}

/// RULE: at one address, the state read answers exactly the routing controls the unfiltered
/// listing at that same address reports — with the state and the name that listing reports
/// for them — and refuses every other routing control the account holds with this API's
/// not-found refusal.
#[tokio::test]
async fn the_state_read_serves_exactly_what_the_listing_at_the_same_address_reports() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;

    // Both modelled states are covered: a routing control is created `Off`, and the first
    // control of every cluster that hosts one is moved `On` at its own cluster's endpoint,
    // so the two operations are compared on a value an update wrote as well as on the
    // initial one.
    for cluster in &clusters {
        if let Some(control) = cluster.controls.first() {
            set_state_at(&router, &cluster.endpoint, &control.arn, "On").await;
        }
    }

    let account: Vec<&Control> = clusters
        .iter()
        .flat_map(|cluster| cluster.controls.iter())
        .collect();

    for address in addresses(&clusters) {
        let listed = listed_at(&router, &address, account.len() + 1).await;
        let served = listed_arns(&listed);

        // The listing is not vacuous: a cluster's endpoint reports exactly that cluster's
        // controls, and the address naming no cluster the account's whole set. Without this,
        // two operations that both served nothing would agree.
        let mut expected: Vec<String> = clusters
            .iter()
            .filter(|cluster| {
                address.endpoint == BASE || address.endpoint == cluster.endpoint
            })
            .flat_map(|cluster| cluster.controls.iter().map(|control| control.arn.clone()))
            .collect();
        expected.sort();
        let mut reported = served.clone();
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {}: the listing must report the routing controls this address serves, got \
             {reported:?}",
            address.label
        );

        for control in &account {
            let case = format!("{} at {}", control.arn, address.label);
            let (status, body) = call_at(
                &router,
                &address.endpoint,
                address.suffix,
                "GetRoutingControlState",
                &json!({ "RoutingControlArn": control.arn }),
                &case,
            )
            .await;

            if served.contains(&control.arn) {
                assert_eq!(
                    status, 200,
                    "case {case}: a routing control the listing reports here is served here, \
                     got {status} with {body}"
                );
                let entry = listed
                    .iter()
                    .find(|entry| entry["RoutingControlArn"].as_str() == Some(control.arn.as_str()))
                    .unwrap_or_else(|| {
                        panic!("case {case}: the listing reported it, got {listed:?}")
                    });
                assert_eq!(
                    body["RoutingControlArn"].as_str(),
                    Some(control.arn.as_str()),
                    "case {case}: the read answers the ARN it was asked for, got {body}"
                );
                assert_eq!(
                    body["RoutingControlName"].as_str(),
                    entry["RoutingControlName"].as_str(),
                    "case {case}: the read and the listing must report one name, got {body} \
                     beside {entry}"
                );
                assert_eq!(
                    body["RoutingControlState"].as_str(),
                    entry["RoutingControlState"].as_str(),
                    "case {case}: the read and the listing must report one state, got {body} \
                     beside {entry}"
                );
            } else {
                assert_eq!(
                    status, RESOURCE_NOT_FOUND_STATUS,
                    "case {case}: a routing control the listing does not report here is not \
                     served here, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: expected the not-found class, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!("Routing Control '{}' not found", control.arn),
                    "case {case}: expected the routing-control not-found sentence, got {body}"
                );
                assert_eq!(
                    body["resourceId"].as_str(),
                    Some(control.arn.as_str()),
                    "case {case}: the refusal reports the ARN the request carried, got {body}"
                );
                assert_eq!(
                    body["resourceType"].as_str(),
                    Some("RoutingControl"),
                    "case {case}: the refusal reports the kind of resource looked up, got {body}"
                );
            }
        }
    }

    // The fixture really does spread the account's controls over more than one cluster, so
    // the rows above include addresses where a control is NOT served.
    let hosts: Vec<&str> = clusters
        .iter()
        .filter(|cluster| !cluster.controls.is_empty())
        .map(|cluster| cluster.arn.as_str())
        .collect();
    assert!(
        hosts.len() > 1,
        "case \"the fixture\": the account's routing controls must span more than one \
         cluster, got {hosts:?}"
    );
}
