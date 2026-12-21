// SPDX-License-Identifier: CC0-1.0

//! The work a client DRIVES INTO a workload: the file a container's own program watches
//! for, written and removed by commands run inside that container.
//!
//! The RULE under test: **a container has a file system of its OWN that outlives the
//! command that wrote it — a file one command leaves there is read back by the next one —
//! and the program the container is running with no end of its own is performed again over
//! that file system whenever a command changes it. So what the cluster observes that
//! container DO follows the file its program watches: a client that writes the marker a
//! burning loop waits for drives work into the workload and its autoscaler scales the
//! target out, and a client that removes the marker stops that work and the autoscaler
//! scales the target back in — one rule, both directions, with nothing of the figure
//! invented: it is the work the cluster really performed for the container.**
//!
//! The rows differ along what the rule generalises over: whether the marker is there at
//! all, which command of the client put it there or took it away, what the program
//! therefore does (waits between its commands, or performs them back to back), and which
//! bound of its autoscaler the target is then held at.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, and the
//! commands are run through the pod's own `exec` subresource over the switched connection
//! `kubernetes_pod_exec.rs` opens — so what is asserted is what a `kubectl exec` driving
//! load into a workload observes. Every wait is for a CONDITION, re-read until it holds or
//! a generous deadline passes; nothing here measures elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_pod_exec::{cluster_with_an_addressed_node, exec, exec_target, PROTOCOL};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod-start and controller-sync spans.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace every object of this suite lives in.
const NAMESPACE: &str = "default";

/// The workload under test, the container it declares and the image it names — a reference
/// no registry this emulator holds answers for, so nothing is decided about the pull and
/// what is measured is what the container's own program and request say.
const TARGET: &str = "driven";
const CONTAINER: &str = "app";
const IMAGE: &str = "registry.example.com/web:1";

/// The CPU one container of the target asks for, and the share of it its autoscaler
/// targets.
const CPU_REQUEST: &str = "100m";
const TARGETED_SHARE: i64 = 60;

/// The bounds the autoscaler holds the target between.
const MIN_REPLICAS: u64 = 1;
const MAX_REPLICAS: u64 = 4;

/// The file the target's program WATCHES for, and what a client writes into it: while it
/// is there the program performs its commands back to back, and while it is not the
/// program waits between them — which is the shape of a workload a client drives load into.
const MARKER_PATH: &str = "/tmp/burn";
const MARKER_VALUE: &str = "on";

/// The program the target's container runs: a loop with no end of its own that does work
/// while the marker is there and waits while it is not.
fn watching_program() -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("while true; do if [ -f {MARKER_PATH} ]; then : ; else sleep 1; fi; done"),
    ]
}

fn deployments_path() -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments")
}

fn autoscalers_path() -> String {
    format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers")
}

/// Create the target Deployment: one replica whose container asks for CPU and runs the
/// watching program, and which keeps running whatever its program does.
async fn create_target(config: &Kubeconfig, case: &str) {
    let created = dial(
        config,
        case,
        "POST",
        &deployments_path(),
        Some(&json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": { "name": TARGET },
            "spec": {
                "replicas": 1,
                "selector": { "matchLabels": { "app": TARGET } },
                "template": {
                    "metadata": { "labels": { "app": TARGET } },
                    "spec": {
                        "restartPolicy": "Always",
                        "containers": [{
                            "name": CONTAINER,
                            "image": IMAGE,
                            "command": watching_program(),
                            "resources": { "requests": { "cpu": CPU_REQUEST } },
                        }],
                    },
                },
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the target Deployment must be created, got {created:?}"
    );
}

/// Create the autoscaler over the target: the share of its request it targets, between the
/// bounds it states.
async fn create_autoscaler(config: &Kubeconfig, case: &str) {
    let created = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&json!({
            "apiVersion": "autoscaling/v2",
            "kind": "HorizontalPodAutoscaler",
            "metadata": { "name": TARGET },
            "spec": {
                "scaleTargetRef": {
                    "apiVersion": "apps/v1",
                    "kind": "Deployment",
                    "name": TARGET,
                },
                "minReplicas": MIN_REPLICAS,
                "maxReplicas": MAX_REPLICAS,
                "metrics": [{
                    "type": "Resource",
                    "resource": {
                        "name": "cpu",
                        "target": { "type": "Utilization", "averageUtilization": TARGETED_SHARE },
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
}

/// The name of one pod the target runs, once it has one that is RUNNING — which is the pod
/// a client runs its commands inside.
async fn running_pod(config: &Kubeconfig, case: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=app%3D{TARGET}"),
            None,
        )
        .await;
        let running = listed.body["items"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .find(|pod| pod["status"]["phase"] == json!("Running"))
            .and_then(|pod| pod["metadata"]["name"].as_str())
            .map(str::to_string);
        if let Some(pod) = running {
            return pod;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the target to run a pod; the last answer was {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll the autoscaler until `holds` answers true, and answer the last read.
async fn autoscaler_until(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("{}/{TARGET}", autoscalers_path()),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `command` inside the target's container and answer what it wrote on standard
/// output.
async fn run_inside(config: &Kubeconfig, case: &str, pod: &str, command: &[&str]) -> String {
    let target = exec_target(
        pod,
        Some(CONTAINER),
        command,
        &[("stdout", "true"), ("stderr", "true")],
    );
    let carried = exec(config, case, &target, PROTOCOL, None)
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case:?}: the command must be carried, got {refusal:?}")
        });
    carried.output()
}

/// The replica count the target Deployment states, which is what the autoscaler writes.
async fn target_replicas(config: &Kubeconfig, case: &str) -> Value {
    let read = dial(
        config,
        case,
        "GET",
        &format!("{}/{TARGET}", deployments_path()),
        None,
    )
    .await;
    read.body["spec"]["replicas"].clone()
}

#[tokio::test]
async fn the_work_a_container_does_follows_the_file_a_client_writes_inside_it() {
    let (_router, _engine, config) = cluster_with_an_addressed_node("driven-load").await;
    let case = "a target whose program watches for a marker";
    create_target(&config, case).await;
    let pod = running_pod(&config, case).await;
    create_autoscaler(&config, case).await;

    // (the case, the command the client runs inside the container, what a read of the
    // marker then answers, the count the autoscaler settles the target at)
    let rows: [(&str, Option<&[&str]>, &str, u64); 3] = [
        (
            "no marker at all: the program waits between its commands and the target is \
             held at its lower bound",
            None,
            "",
            MIN_REPLICAS,
        ),
        (
            "the marker a client writes: the program performs its commands back to back \
             and the target is scaled out",
            Some(&["sh", "-c", "echo on > /tmp/burn"]),
            MARKER_VALUE,
            MAX_REPLICAS,
        ),
        (
            "the marker a client removes: the program waits again and the target is \
             scaled back in",
            Some(&["rm", "/tmp/burn"]),
            "",
            MIN_REPLICAS,
        ),
    ];
    for (row, command, held, settles) in rows {
        if let Some(command) = command {
            run_inside(&config, row, &pod, command).await;
            // The container's own file system outlives that command: a later command
            // reads exactly what it left there.
            let read = run_inside(&config, row, &pod, &["cat", MARKER_PATH]).await;
            assert_eq!(
                read.trim(),
                held,
                "case {row:?}: expected the container to hold {held:?} at {MARKER_PATH}, got \
                 {read:?}"
            );
        }
        let settled = autoscaler_until(
            &config,
            row,
            &format!("the autoscaler to settle the target at {settles} replicas"),
            |read| {
                read.body["status"]["desiredReplicas"] == json!(settles)
                    && read.body["status"]["currentReplicas"] == json!(settles)
            },
        )
        .await;
        assert_eq!(
            target_replicas(&config, row).await,
            json!(settles),
            "case {row:?}: the count the measurement computes is written to the target, got \
             {settled:?}"
        );
        let measured = settled.body["status"]["currentMetrics"][0]["resource"]["current"]
            ["averageUtilization"]
            .as_i64()
            .unwrap_or_default();
        let loaded = settles == MAX_REPLICAS;
        assert_eq!(
            loaded,
            measured > TARGETED_SHARE,
            "case {row:?}: expected the share measured to be {} the share targeted, got \
             {measured}",
            if loaded { "above" } else { "at or under" }
        );
    }
}
