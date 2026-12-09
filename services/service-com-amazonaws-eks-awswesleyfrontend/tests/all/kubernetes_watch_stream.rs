// SPDX-License-Identifier: CC0-1.0

//! The WATCH a client opens on a collection of the cluster's Kubernetes API, over the
//! address the cluster itself publishes.
//!
//! The RULE under test: **a read of a collection that asks for `watch=true` is answered
//! with a STREAM rather than with a document — one `WatchEvent` per change, each naming
//! the `type` of change (`ADDED`, `MODIFIED`, `DELETED`) and carrying the `object` as it
//! then stands — and the events report every change of the collection the client asked
//! for, whether a client made it or the cluster's own controllers did. The stream stays
//! open until the window the client asked for has passed and is then closed cleanly.**
//!
//! Everything a Kubernetes client builds on a collection depends on that stream: a
//! rollout it waits for, a condition it waits on, a controller that reacts to a change. A
//! watch answered with a plain list is a stream the client cannot read, so it waits for
//! ever.
//!
//! The rows differ along what the rule generalises over: which change produced the event
//! (an object that was already there, one a client created afterwards, one whose status
//! the CLUSTER moved on its own, one a client deleted), and which collection is watched
//! (the pods of a namespace and its ConfigMaps). Every wait is for a CONDITION, read
//! again until it holds or a generous deadline passes; nothing here measures elapsed time.
//!
//! The client is the raw one the Kubernetes API suite dials with
//! ([`crate::kubernetes_api::tls_connection`]): a TLS connection to the published port
//! trusting nothing but the published certificate authority, an HTTP/1.1 request written
//! by hand, and the chunked body read as it arrives.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{account_bearer_token, dial, dial_as, tls_connection, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod-start spans, and nothing here measures
/// elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one read of the stream waits for more bytes before the reader looks at what
/// it has. Only a backstop between events, not a bound on the case: the loop keeps
/// reading until the events it waits for have arrived or [`DEADLINE`] has passed.
const READ_PAUSE: Duration = Duration::from_millis(100);

/// The namespace these objects live in — the one Kubernetes creates with the cluster.
const NAMESPACE: &str = "default";

/// The window the client asks the server to hold the stream open for, which is what the
/// clean close at the end of a watch is read from.
const WATCH_SECONDS: u64 = 3;

/// A watch opened on `path`, read as the events arrive.
///
/// The connection is held open by the server, so the body is read in pieces rather than
/// to the end: each read adds what has arrived, and the events are the lines of the
/// chunked body that are JSON objects — the chunk sizes between them are not.
struct Watching {
    stream: tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
    /// Everything read off the connection so far.
    read: String,
    /// How much of it has already been taken apart into events.
    taken: usize,
    /// Whether the server has closed the stream.
    closed: bool,
}

impl Watching {
    /// Open the watch `path` names on the published address of `config`.
    async fn open(config: &Kubeconfig, case: &str, path: &str) -> Self {
        let authority = config
            .endpoint
            .strip_prefix("https://")
            .unwrap_or_else(|| panic!("case {case:?}: the endpoint must be an https URL"))
            .to_string();
        let mut stream = tls_connection(&config.endpoint, &config.certificate_authority_pem)
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the published endpoint must accept a TLS client: {error}")
            });
        let head = format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: {}\r\nAccept: \
             application/json\r\nConnection: close\r\n\r\n",
            account_bearer_token()
        );
        stream
            .write_all(head.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the request must be written: {error}"));
        Self {
            stream,
            read: String::new(),
            taken: 0,
            closed: false,
        }
    }

    /// Read whatever has arrived since the last look, and answer the events it carries.
    async fn events(&mut self, case: &str) -> Vec<Value> {
        let mut buffer = [0u8; 8192];
        match tokio::time::timeout(READ_PAUSE, self.stream.read(&mut buffer)).await {
            Ok(Ok(0)) => self.closed = true,
            Ok(Ok(read)) => self
                .read
                .push_str(&String::from_utf8_lossy(&buffer[..read])),
            Ok(Err(error)) => panic!("case {case:?}: the stream must be readable: {error}"),
            // Nothing has arrived yet, which is what a watch with nothing to report
            // looks like.
            Err(_) => {}
        }
        // Only whole lines are taken apart: a line the connection has not finished
        // carrying is left for the next look.
        let mut events = Vec::new();
        while let Some(end) = self.read[self.taken..].find('\n') {
            let line = self.read[self.taken..self.taken + end].trim().to_string();
            self.taken += end + 1;
            if line.starts_with('{') {
                if let Ok(event) = serde_json::from_str::<Value>(&line) {
                    events.push(event);
                }
            }
        }
        events
    }

    /// The status line the watch was answered with, once the head has arrived.
    fn status(&self) -> Option<u16> {
        self.read
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
    }
}

/// Read the stream until an event satisfying `holds` has arrived, and answer every event
/// read up to and including it.
async fn until(
    watching: &mut Watching,
    case: &str,
    what: &str,
    holds: impl Fn(&Value) -> bool,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    let mut collected: Vec<Value> = Vec::new();
    loop {
        collected.extend(watching.events(case).await);
        if collected.iter().any(&holds) {
            return collected;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} on the watch; the events read were {collected:?}"
        );
        assert!(
            !watching.closed,
            "case {case:?}: expected {what} on the watch before it closed; the events read \
             were {collected:?}"
        );
    }
}

/// Whether `event` reports the change `change` about the object named `name`.
fn reports(event: &Value, change: &str, name: &str) -> bool {
    event["type"] == json!(change) && event["object"]["metadata"]["name"] == json!(name)
}

/// RULE: a client that watches a Deployment while its rollout runs — the sequence
/// `kubectl rollout status` is: list the one workload by its name, then watch it — reads
/// the rollout REACH a terminal state, the workload reporting the generation its
/// controller observed and as many available replicas as its spec asks for.
#[tokio::test]
async fn a_watched_deployment_reaches_the_state_its_rollout_converges_to() {
    let config = cluster_with_a_node("k8s-watch-rollout").await;
    let case = "a watched Deployment rollout";
    let deployment = "watch-rollout";
    let replicas = 2;
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
        Some(&json!({
            "metadata": { "name": deployment },
            "spec": {
                "replicas": replicas,
                "selector": { "matchLabels": { "app": deployment } },
                "template": {
                    "metadata": { "labels": { "app": deployment } },
                    "spec": {
                        "containers": [{
                            "name": "app",
                            "image": "registry.example.com/probe:1",
                            // A server in the foreground, which is the program a workload
                            // that serves runs: the container keeps running, so the
                            // replica becomes available.
                            "command": ["httpd", "-f", "-p", "8080", "-h", "/www"],
                        }],
                    },
                },
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the Deployment must be created, got {created:?}"
    );
    // The LIST a client makes before it watches: the one workload, selected by its own
    // name, which is how a client that waits for one rollout asks for it.
    let listed = dial(
        &config,
        case,
        "GET",
        &format!(
            "/apis/apps/v1/namespaces/{NAMESPACE}/deployments\
             ?fieldSelector=metadata.name%3D{deployment}&limit=500"
        ),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the list a client makes before it watches must be answered, got \
         {listed:?}"
    );
    assert_eq!(
        listed.body["items"]
            .as_array()
            .map(|items| items.len())
            .unwrap_or_default(),
        1,
        "case {case:?}: the list selected by the workload's own name carries that \
         workload, got {listed:?}"
    );
    let mut watching = Watching::open(
        &config,
        case,
        &format!(
            "/apis/apps/v1/namespaces/{NAMESPACE}/deployments\
             ?fieldSelector=metadata.name%3D{deployment}&watch=true&timeoutSeconds=30"
        ),
    )
    .await;
    let read = until(
        &mut watching,
        case,
        "the rollout reported as converged",
        |event| {
            let object = &event["object"];
            object["metadata"]["name"] == json!(deployment)
                && object["status"]["availableReplicas"] == json!(replicas)
                && object["status"]["updatedReplicas"] == json!(replicas)
                && object["status"]["observedGeneration"] == object["metadata"]["generation"]
        },
    )
    .await;
    let converged = read
        .iter()
        .find(|event| event["object"]["status"]["availableReplicas"] == json!(replicas))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        converged["object"]["status"]["conditions"][0]["status"],
        json!("True"),
        "case {case:?}: a converged Deployment reports its availability, got {converged:?}"
    );
}

/// The node group every cluster of this suite runs its pods on: a pod's containers are
/// only started on a node, and a change the cluster makes on its own is what a watch has
/// to report beside the ones a client makes.
const NODEGROUP: &str = "watchers";

/// A cluster of this suite, with a node to run its pods on.
async fn cluster_with_a_node(name: &str) -> Kubeconfig {
    let (router, engine, config) = published_cluster(name).await;
    active_nodegroup(&router, name, NODEGROUP).await;
    register_nodes(
        &engine,
        name,
        NODEGROUP,
        std::slice::from_ref(&instance(
            "i-0watch0000000000",
            &format!("{REGION}a"),
            "t3.medium",
            "10.0.1.21",
        )),
    );
    config
}

#[tokio::test]
async fn a_watch_streams_every_change_of_the_collection_it_watches() {
    let config = cluster_with_a_node("k8s-watch-pods").await;
    let case = "a watch of the namespace's pods";

    // An object that is already there when the watch is opened, which a watch opened
    // without naming a revision reports first.
    let standing = "watch-standing";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        Some(&json!({
            "metadata": { "name": standing },
            "spec": {
                "containers": [{
                    "name": "app",
                    "image": "registry.example.com/probe:1",
                    "command": ["httpd", "-f", "-p", "8080", "-h", "/www"],
                }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the pod that is already there must be created, got {created:?}"
    );

    let mut watching = Watching::open(
        &config,
        case,
        &format!(
            "/api/v1/namespaces/{NAMESPACE}/pods?watch=true&timeoutSeconds={WATCH_SECONDS}"
        ),
    )
    .await;
    let read = until(
        &mut watching,
        case,
        "the object that is already there, reported as added",
        |event| reports(event, "ADDED", standing),
    )
    .await;
    assert_eq!(
        watching.status(),
        Some(200),
        "case {case:?}: a watch is answered with the stream, got {:?}",
        watching.read.lines().next()
    );
    assert_eq!(
        read.iter()
            .find(|event| reports(event, "ADDED", standing))
            .map(|event| event["object"]["kind"].clone()),
        Some(json!("Pod")),
        "case {case:?}: every event carries the object it reports, got {read:?}"
    );

    // A change the CLUSTER makes on its own: the pod's containers are started at an
    // instant no client calls at, so the watch reports the pod moving out of Pending
    // without anything being asked for.
    until(
        &mut watching,
        case,
        "the pod's own status, moved by the cluster and reported as modified",
        |event| {
            reports(event, "MODIFIED", standing)
                && event["object"]["status"]["phase"] == json!("Running")
        },
    )
    .await;

    // A change a CLIENT makes while the watch is open: a second pod created, and the
    // first one deleted.
    let added = "watch-added";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        Some(&json!({
            "metadata": { "name": added },
            "spec": {
                "containers": [{ "name": "app", "image": "registry.example.com/probe:1" }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the pod created while the watch is open must be created, got \
         {created:?}"
    );
    until(
        &mut watching,
        case,
        "the pod created while the watch was open, reported as added",
        |event| reports(event, "ADDED", added),
    )
    .await;
    let deleted = dial(
        &config,
        case,
        "DELETE",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods/{added}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: the pod must be deleted, got {deleted:?}"
    );
    until(
        &mut watching,
        case,
        "the deleted pod, reported as deleted",
        |event| reports(event, "DELETED", added),
    )
    .await;

    // The stream is CLOSED once the window the client asked for has passed, which is what
    // a client answers by listing and watching again. The close is waited for as a
    // condition, not timed.
    let deadline = Instant::now() + DEADLINE;
    while !watching.closed {
        let _ = watching.events(case).await;
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stream must be closed once the window the client asked \
             for has passed"
        );
    }
}

#[tokio::test]
async fn a_watch_of_a_second_collection_reports_that_collection_only() {
    let config = cluster_with_a_node("k8s-watch-configmaps").await;
    let case = "a watch of the namespace's ConfigMaps";
    let mut watching = Watching::open(
        &config,
        case,
        &format!(
            "/api/v1/namespaces/{NAMESPACE}/configmaps?watch=true&timeoutSeconds={WATCH_SECONDS}"
        ),
    )
    .await;
    let watched = "watch-config";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": watched },
            "data": { "mode": "first" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap must be created, got {created:?}"
    );
    until(
        &mut watching,
        case,
        "the ConfigMap created while the watch was open, reported as added",
        |event| reports(event, "ADDED", watched),
    )
    .await;
    // The object a PATCH changed is reported as modified, carrying the object as it now
    // stands — which is what a client that waits for a value to be promoted reads.
    let patched = dial_as(
        &config,
        case,
        "PATCH",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps/{watched}"),
        "application/merge-patch+json",
        Some(&json!({ "data": { "mode": "second" } })),
    )
    .await;
    assert_eq!(
        patched.status, 200,
        "case {case:?}: the patch must be answered with the stored object, got {patched:?}"
    );
    let read = until(
        &mut watching,
        case,
        "the patched ConfigMap, reported as modified",
        |event| {
            reports(event, "MODIFIED", watched)
                && event["object"]["data"]["mode"] == json!("second")
        },
    )
    .await;
    assert!(
        read.iter()
            .all(|event| event["object"]["kind"] == json!("ConfigMap")),
        "case {case:?}: a watch reports the collection it was opened on and nothing else, \
         got {read:?}"
    );
}
