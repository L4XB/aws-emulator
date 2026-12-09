// SPDX-License-Identifier: CC0-1.0

//! The SUBRESOURCES a client reads an object's status and a workload's own answer
//! through, over the address the cluster publishes for its Kubernetes API server.
//!
//! The RULES under test:
//!
//! * **`GET <object>/status` answers that object.** Every client library reads one
//!   object's status that way (`read_namespaced_deployment_status`,
//!   `read_namespaced_horizontal_pod_autoscaler_status`), and a path answered with `404`
//!   leaves such a client with nothing. The status of every object of this server is
//!   COMPUTED from the cluster's own state, so a WRITE of one is refused rather than
//!   taken: there is nothing of a computed status for a client's write to store.
//! * **`GET <service|pod>/proxy/<path>` carries the request to the workload and answers
//!   what the workload answered** — its status, its media type and its bytes. A
//!   `ClusterIP` Service is "reachable only from within the cluster", so this is how a
//!   client that holds a kubeconfig fetches the page a Deployment serves. A workload
//!   nothing of the cluster is listening for is answered `503`, naming what could not be
//!   reached, rather than with a body nothing served.
//!
//! The rows differ along what each rule generalises over: which object's status is read
//! (a pod, a Deployment, an autoscaler, a namespace, a Service), the verb it is read
//! with, and how the proxy target names its port (none at all, `name:port`,
//! `scheme:name:port`), whether a Service or a pod is addressed, and whether anything
//! stands ready behind it.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::kubernetes_api::dial;
use crate::kubernetes_pod_exec::cluster_with_an_addressed_node;

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod-start spans, and nothing here measures
/// elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace these objects live in.
const NAMESPACE: &str = "default";

/// The workload under test, the Service in front of it, and the port both answer on.
const DEPLOYMENT: &str = "sub-web";
const SERVICE: &str = "sub-web-svc";
const PORT: u16 = 8080;

/// The page the workload serves, which is what a request carried through the Service must
/// be answered with.
const PAGE: &str = "served through the api server\n";

/// The autoscaler whose status is read.
const AUTOSCALER: &str = "sub-web-hpa";

#[tokio::test]
async fn the_status_and_proxy_subresources_answer_for_the_objects_they_address() {
    let cluster = "k8s-subresources";
    let (_router, _engine, config) = cluster_with_an_addressed_node(cluster).await;
    let case = "the suite's own workload";

    // The workload: a container whose program writes the page and then replaces itself
    // with a server, so the pod runs and the Service has a backend standing ready.
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
        Some(&json!({
            "metadata": { "name": DEPLOYMENT },
            "spec": {
                "replicas": 1,
                "selector": { "matchLabels": { "app": DEPLOYMENT } },
                "template": {
                    "metadata": { "labels": { "app": DEPLOYMENT } },
                    "spec": {
                        "containers": [{
                            "name": "app",
                            "image": "registry.example.com/probe:1",
                            "command": [
                                "sh",
                                "-c",
                                format!(
                                    "mkdir -p /www && printf '%s' \"$PAGE\" > /www/index.html \
                                     && exec httpd -f -p {PORT} -h /www"
                                ),
                            ],
                            "env": [{ "name": "PAGE", "value": PAGE }],
                            "ports": [{ "containerPort": PORT }],
                            "resources": { "requests": { "cpu": "100m" } },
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
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/services"),
        Some(&json!({
            "metadata": { "name": SERVICE },
            "spec": {
                "selector": { "app": DEPLOYMENT },
                "ports": [{ "port": PORT, "targetPort": PORT }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the Service must be created, got {created:?}"
    );
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers"),
        Some(&json!({
            "metadata": { "name": AUTOSCALER },
            "spec": {
                "scaleTargetRef": {
                    "apiVersion": "apps/v1",
                    "kind": "Deployment",
                    "name": DEPLOYMENT,
                },
                "minReplicas": 1,
                "maxReplicas": 4,
                "metrics": [{
                    "type": "Resource",
                    "resource": {
                        "name": "cpu",
                        "target": { "type": "Utilization", "averageUtilization": 60 },
                    },
                }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the autoscaler must be created, got {created:?}"
    );

    // The pod the Deployment runs, once it is ready: the Service's backend.
    let pod = until(case, "the Deployment's pod to be ready", || async {
        let listed = dial(
            &config,
            case,
            "GET",
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=app%3D{DEPLOYMENT}"
            ),
            None,
        )
        .await;
        listed.body["items"]
            .as_array()
            .and_then(|items| {
                items.iter().find(|item| {
                    item["status"]["phase"] == json!("Running")
                        && item["status"]["podIP"].is_string()
                })
            })
            .and_then(|item| item["metadata"]["name"].as_str().map(str::to_string))
    })
    .await;

    // RULE: `GET <object>/status` answers the object, and a write of it is refused.
    let rows: &[(&str, String)] = &[
        (
            "a pod",
            format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}/status"),
        ),
        (
            "a Deployment",
            format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{DEPLOYMENT}/status"),
        ),
        (
            "an autoscaler",
            format!(
                "/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers/\
                 {AUTOSCALER}/status"
            ),
        ),
        (
            "a Service",
            format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}/status"),
        ),
        (
            "a namespace",
            format!("/api/v1/namespaces/{NAMESPACE}/status"),
        ),
    ];
    for (what, path) in rows {
        let read = dial(&config, what, "GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case {what:?}: its status must be readable at {path:?}, got {read:?}"
        );
        assert!(
            read.body["status"].is_object(),
            "case {what:?}: the answer carries the object's own status, got {read:?}"
        );
        assert!(
            read.body["metadata"]["name"].is_string(),
            "case {what:?}: the answer is the object itself, got {read:?}"
        );
        let written = dial(&config, what, "PUT", path, Some(&json!({}))).await;
        assert_eq!(
            written.status, 405,
            "case {what:?}: a write of a computed status is refused, got {written:?}"
        );
    }
    // The autoscaler's status is the controller's own decision, which it reports once it
    // has taken one: the target's live replica count.
    let decided = until(case, "the autoscaler's own decision", || async {
        let read = dial(
            &config,
            case,
            "GET",
            &format!(
                "/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers/\
                 {AUTOSCALER}/status"
            ),
            None,
        )
        .await;
        read.body["status"]["currentReplicas"]
            .as_u64()
            .filter(|replicas| *replicas > 0)
    })
    .await;
    assert!(
        decided >= 1,
        "case {case:?}: the autoscaler reports the replica count its target runs, got \
         {decided}"
    );

    // RULE: a request carried through the Service is answered by the workload behind it.
    let targets: &[(&str, String)] = &[
        (
            "a Service naming its port",
            format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}:{PORT}/proxy/index.html"),
        ),
        (
            "a Service whose single port needs no naming",
            format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}/proxy/index.html"),
        ),
        (
            "a Service addressed with a scheme",
            format!(
                "/api/v1/namespaces/{NAMESPACE}/services/http:{SERVICE}:{PORT}/proxy/index.html"
            ),
        ),
        (
            "the pod itself",
            format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}:{PORT}/proxy/index.html"),
        ),
        (
            "the root of the server",
            format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}:{PORT}/proxy"),
        ),
    ];
    for (what, path) in targets {
        let read = dial(&config, what, "GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case {what:?}: the request must be carried to the workload, got {read:?}"
        );
        assert_eq!(
            read.text, PAGE,
            "case {what:?}: expected the page the workload serves, got {:?}",
            read.text
        );
    }
    // A path the workload serves nothing at is the workload's own answer, and a target
    // nothing stands ready behind is the refusal the API server answers a proxy it could
    // not reach with.
    let missing = dial(
        &config,
        "a path the workload serves nothing at",
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}:{PORT}/proxy/absent.html"),
        None,
    )
    .await;
    assert_eq!(
        missing.status, 404,
        "case \"a path the workload serves nothing at\": expected the workload's own \
         answer, got {missing:?}"
    );
    let unreachable = dial(
        &config,
        "a Service nothing stands ready behind",
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}:9999/proxy/index.html"),
        None,
    )
    .await;
    assert_eq!(
        unreachable.status, 503,
        "case \"a Service nothing stands ready behind\": expected the refusal the API \
         server answers a proxy it could not reach with, got {unreachable:?}"
    );
    assert_eq!(
        unreachable.body["reason"],
        json!("ServiceUnavailable"),
        "case \"a Service nothing stands ready behind\": expected that reason, got \
         {unreachable:?}"
    );
    let absent = dial(
        &config,
        "a Service the cluster does not hold",
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/services/no-such-service:8080/proxy/"),
        None,
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "case \"a Service the cluster does not hold\": expected it not found, got {absent:?}"
    );

    // RULE: the API server reports its own health, and REGISTERS the group versions it
    // serves — which is what a client that has just been handed an endpoint reads before
    // it addresses anything.
    for endpoint in ["/healthz", "/livez", "/readyz"] {
        let read = dial(&config, endpoint, "GET", endpoint, None).await;
        assert_eq!(
            read.status, 200,
            "case {endpoint:?}: the API server must report its health, got {read:?}"
        );
        assert_eq!(
            read.text, "ok",
            "case {endpoint:?}: expected the text the endpoint answers, got {:?}",
            read.text
        );
    }
    let registered = dial(
        &config,
        "the registrations",
        "GET",
        "/apis/apiregistration.k8s.io/v1/apiservices",
        None,
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "case \"the registrations\": the group versions this server serves must be \
         registered, got {registered:?}"
    );
    let names: Vec<String> = registered.body["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["metadata"]["name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    for expected in ["v1.", "v1.apps", "v2.autoscaling"] {
        assert!(
            names.iter().any(|held| held == expected),
            "case \"the registrations\": expected {expected:?} among {names:?}"
        );
    }
    let one = dial(
        &config,
        "one registration",
        "GET",
        "/apis/apiregistration.k8s.io/v1/apiservices/v1.apps",
        None,
    )
    .await;
    assert_eq!(
        one.body["status"]["conditions"][0]["status"],
        json!("True"),
        "case \"one registration\": a group this server serves itself reports a server \
         that answers, got {one:?}"
    );
    let unregistered = dial(
        &config,
        "the aggregated registration of an add-on the cluster does not run",
        "GET",
        "/apis/apiregistration.k8s.io/v1/apiservices/v1beta1.metrics.k8s.io",
        None,
    )
    .await;
    assert_eq!(
        unregistered.status, 404,
        "case \"the aggregated registration of an add-on the cluster does not run\": the \
         registration is the add-on's own, so it must not be held, got {unregistered:?}"
    );
}

/// Poll `read` until it answers a value, and answer that value.
///
/// The wait is for the CONDITION, re-read until it holds or a generous deadline passes;
/// nothing here measures elapsed time.
async fn until<T, F, Fut>(case: &str, what: &str, read: F) -> T
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(answered) = read().await {
            return answered;
        }
        assert!(Instant::now() < deadline, "case {case:?}: expected {what}");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
