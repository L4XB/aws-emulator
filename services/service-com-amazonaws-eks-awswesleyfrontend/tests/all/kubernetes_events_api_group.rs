// SPDX-License-Identifier: CC0-1.0

//! The EVENTS of a cluster, read through the group they have had their own resource in
//! since they were moved out of the core API.
//!
//! The RULE under test: **one event the cluster recorded is served by BOTH of the resources
//! Kubernetes serves events through — `events` of the core group and `events` of
//! `events.k8s.io/v1`, which a current client reads them with — and the two carry the same
//! event in each group's own vocabulary: what the core shape calls `message`,
//! `involvedObject` and `source`, the later group calls `note`, `regarding` and
//! `deprecatedSource`, beside the `eventTime` and `reportingController` that group added.
//! The group is discoverable the way every other group this server serves is — it is in the
//! `/apis` group list, its own discovery document names its served version, and its resource
//! list names the resource — because a client resolves the kind it asks for against those
//! documents before it addresses anything.**
//!
//! The rows differ along what the rule generalises over: WHICH of the cluster's own
//! components recorded the event (the scheduler, for a pod it could place nowhere, and the
//! node's kubelet, for the containers it started), and HOW a client narrows the collection
//! (the whole collection, a selector on the object an event is about, a selector on its
//! reason, and one naming a value no event of the namespace carries).
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched for
//! it, and no Amazon EC2 service is mounted in this crate's harness — so the rows write them
//! into the same `NodegroupCapacity::nodes` the node-group create fills from those services,
//! through the crate's public `state` module. Every call under test is a real request to the
//! published Kubernetes API address.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::nodegroup_lifecycle::create_nodegroup_in;

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod spans, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace every pod of this suite is created in.
const NAMESPACE: &str = "default";

/// The group the later resource lives in, and the version of it this server serves.
const GROUP: &str = "events.k8s.io";
const VERSION: &str = "v1";

/// The reason the scheduler records for a pod it could place on no node, and the one the
/// node's kubelet records once it has started a container.
const FAILED_SCHEDULING: &str = "FailedScheduling";
const STARTED: &str = "Started";

/// The pod that RUNS on the node the node group registered, and the one nothing can take.
const RUNNING_POD: &str = "runs-here";
const PENDING_POD: &str = "waits-for-capacity";

/// The path of the collection in each group.
fn core_path() -> String {
    format!("/api/v1/namespaces/{NAMESPACE}/events")
}

fn events_api_path() -> String {
    format!("/apis/{GROUP}/{VERSION}/namespaces/{NAMESPACE}/events")
}

/// A pod whose container runs a program this emulator performs, so its node's kubelet
/// records what it started.
fn pod(name: &str, tolerations: Value) -> Value {
    let mut spec = json!({
        "restartPolicy": "Never",
        "containers": [{
            "name": "app",
            "image": "public.ecr.aws/docker/library/busybox:1.36",
            "command": ["sh", "-c", "echo ran"],
        }],
    });
    if !tolerations.is_null() {
        spec["tolerations"] = tolerations;
    }
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": name },
        "spec": spec,
    })
}

/// Poll `path` until `holds` answers true of the document, and answer it.
async fn api_until(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    path: &str,
    holds: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = dial(config, case, "GET", path, None).await;
        if answered.status == 200 && holds(&answered.body) {
            return answered.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The items of a collection whose `reason` is `reason`.
fn with_reason(listed: &Value, reason: &str) -> Vec<Value> {
    listed["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|event| event["reason"] == json!(reason))
        .cloned()
        .collect()
}

/// Read `path` once.
async fn read(config: &Kubeconfig, case: &str, path: &str) -> ApiAnswer {
    dial(config, case, "GET", path, None).await
}

/// The node group the rows create, and the taint it applies to its nodes — which is what
/// makes one pod of the pair unschedulable and the other's toleration matter.
const NODEGROUP: &str = "runners";
const TAINT_KEY: &str = "dedicated";
const TAINT_VALUE: &str = "batch";

#[tokio::test]
async fn one_recorded_event_is_served_by_both_of_the_resources_events_live_in() {
    let cluster = "events-api-cluster";
    let (router, engine, config) = published_cluster(cluster).await;
    let created = create_nodegroup_in(
        &router,
        REGION,
        cluster,
        &json!({
            "nodegroupName": NODEGROUP,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
            "taints": [{ "key": TAINT_KEY, "value": TAINT_VALUE, "effect": "NO_SCHEDULE" }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateNodegroup, got {created:?}"
    );
    register_nodes(
        &engine,
        cluster,
        NODEGROUP,
        std::slice::from_ref(&instance(
            "i-0e2e2e2e2e2e2e2e2",
            "us-west-2a",
            "t3.medium",
            "10.0.8.88",
        )),
    );

    // THE GROUP IS DISCOVERABLE: a client resolves the kind it asks for against these
    // documents before it addresses anything.
    let groups = read(&config, "the group list", "/apis").await;
    assert_eq!(
        groups.status, 200,
        "the group list must be served, got {groups:?}"
    );
    let entry = groups.body["groups"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|group| group["name"] == json!(GROUP))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        entry["preferredVersion"]["groupVersion"],
        json!(format!("{GROUP}/{VERSION}")),
        "the group list must name the events group and the version it serves, got {groups:?}"
    );
    let document = read(&config, "the group document", &format!("/apis/{GROUP}")).await;
    assert_eq!(
        (
            document.status,
            document.body["name"].clone(),
            document.body["preferredVersion"]["version"].clone()
        ),
        (200, json!(GROUP), json!(VERSION)),
        "the group's own discovery document must name its served version, got {document:?}"
    );
    let resources = read(
        &config,
        "the resource list",
        &format!("/apis/{GROUP}/{VERSION}"),
    )
    .await;
    let row = resources.body["resources"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|row| row["name"] == json!("events"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (resources.status, row["kind"].clone(), row["namespaced"].clone()),
        (200, json!("Event"), json!(true)),
        "the resource list must name the events resource and its scope, got {resources:?}"
    );

    // THE EVENTS THEMSELVES: one pod the node takes — its toleration is the taint's — and
    // one the cluster can place nowhere, which is the pod that tolerates nothing.
    for (name, manifest) in [
        (
            RUNNING_POD,
            pod(
                RUNNING_POD,
                json!([{ "key": TAINT_KEY, "operator": "Exists" }]),
            ),
        ),
        (PENDING_POD, pod(PENDING_POD, Value::Null)),
    ] {
        let created = dial(
            &config,
            name,
            "POST",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
            Some(&manifest),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {name:?}: expected 201 from the pod create, got {created:?}"
        );
    }

    // The kubelet's own events are recorded once the clock owes the pod's containers their
    // start, so the collection is polled for them.
    let listed = api_until(
        &config,
        "the later group's collection",
        "the cluster's own components to have recorded what they did",
        &events_api_path(),
        |body| !with_reason(body, STARTED).is_empty(),
    )
    .await;
    let core = read(&config, "the core collection", &core_path()).await;
    assert_eq!(
        core.status, 200,
        "the core group's collection must be served, got {core:?}"
    );

    // THE SAME EVENTS, IN EACH GROUP'S VOCABULARY. The rows are the components that
    // recorded them: the scheduler for the pod it could place nowhere, and the kubelet for
    // the container it started.
    for (case, reason, component) in [
        ("the kubelet's own event", STARTED, "kubelet"),
        ("the scheduler's own event", FAILED_SCHEDULING, "default-scheduler"),
    ] {
        let modern = with_reason(&listed, reason);
        let classic = with_reason(&core.body, reason);
        assert_eq!(
            modern.len(),
            classic.len(),
            "case {case:?}: both resources must serve the same events, got {modern:?} and \
             {classic:?}"
        );
        let modern = modern.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected an event with reason {reason:?}, got {listed:?}")
        });
        let classic = classic.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected an event with reason {reason:?}, got {core:?}")
        });
        assert_eq!(
            modern["apiVersion"],
            json!(format!("{GROUP}/{VERSION}")),
            "case {case:?}: the later group's event names its own group version, got {modern:?}"
        );
        // The renamed members carry what the core shape carries under its own names.
        assert_eq!(
            (
                modern["note"].clone(),
                modern["regarding"].clone(),
                modern["deprecatedSource"].clone(),
            ),
            (
                classic["message"].clone(),
                classic["involvedObject"].clone(),
                classic["source"].clone(),
            ),
            "case {case:?}: the two readings must carry one event, got {modern:?} and \
             {classic:?}"
        );
        assert_eq!(
            modern["reportingController"],
            json!(component),
            "case {case:?}: the event names the component that recorded it, got {modern:?}"
        );
        assert!(
            modern["eventTime"]
                .as_str()
                .is_some_and(|written| written.ends_with('Z') && written.contains('.')),
            "case {case:?}: the later group's event is written to the microsecond, got \
             {modern:?}"
        );
        assert_eq!(
            modern["deprecatedCount"],
            classic["count"].clone(),
            "case {case:?}: the count the core shape reports is kept under its later name, \
             got {modern:?}"
        );
        // ... and the event is readable BY NAME in that group too.
        let name = modern["metadata"]["name"].as_str().unwrap_or_default();
        let one = read(&config, case, &format!("{}/{name}", events_api_path())).await;
        assert_eq!(
            (one.status, one.body["reason"].clone()),
            (200, json!(reason)),
            "case {case:?}: the event must be readable by name, got {one:?}"
        );
    }

    // HOW A CLIENT NARROWS THE COLLECTION, in the member names this group renamed them to:
    // every event the answer carries satisfies the selector that asked for it, and a
    // selector nothing satisfies asks for none.
    //
    // (the case, the selector, the member it narrows and the value it names)
    let narrowings: [(&str, String, &[&str], Option<&str>); 3] = [
        (
            "a selector on the object the event is about",
            format!("?fieldSelector=regarding.name%3D{PENDING_POD}"),
            &["regarding", "name"],
            Some(PENDING_POD),
        ),
        (
            "a selector on the reason",
            format!("?fieldSelector=reason%3D{FAILED_SCHEDULING}"),
            &["reason"],
            Some(FAILED_SCHEDULING),
        ),
        (
            "a selector no event of the namespace satisfies",
            "?fieldSelector=regarding.name%3Dnothing-here".to_string(),
            &["regarding", "name"],
            None,
        ),
    ];
    for (case, query, member, expected) in narrowings {
        let narrowed = read(&config, case, &format!("{}{query}", events_api_path())).await;
        assert_eq!(
            narrowed.status, 200,
            "case {case:?}: the narrowed collection must be served, got {narrowed:?}"
        );
        let items = narrowed.body["items"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        match expected {
            None => assert!(
                items.is_empty(),
                "case {case:?}: expected no event, got {narrowed:?}"
            ),
            Some(named) => {
                assert!(
                    !items.is_empty(),
                    "case {case:?}: expected the events the selector names, got {narrowed:?}"
                );
                for event in items {
                    let mut held = &event;
                    for segment in member {
                        held = &held[*segment];
                    }
                    assert_eq!(
                        held,
                        &json!(named),
                        "case {case:?}: every event the selector asked for must carry \
                         {member:?} {named:?}, got {event:?}"
                    );
                }
            }
        }
    }

    // The resource is READ, so a write to it is the method refusal this API server answers
    // a verb it does not serve with.
    let written = dial(
        &config,
        "a write to the collection",
        "POST",
        &events_api_path(),
        Some(&json!({ "apiVersion": format!("{GROUP}/{VERSION}"), "kind": "Event" })),
    )
    .await;
    assert_eq!(
        written.status, 405,
        "case \"a write to the collection\": the resource is read, got {written:?}"
    );
}
