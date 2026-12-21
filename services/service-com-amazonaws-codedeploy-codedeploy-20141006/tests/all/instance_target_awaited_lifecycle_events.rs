// SPDX-License-Identifier: CC0-1.0

//! The lifecycle events an EC2/on-premises deployment TARGET reports while no agent has
//! reported anything for it, driven over the wire.
//!
//! RULE: a `Server` deployment is work the CodeDeploy agent does ON the host, in the seven
//! lifecycle events of an in-place deployment (ApplicationStop, DownloadBundle, BeforeInstall,
//! Install, AfterInstall, ApplicationStart, ValidateService) — so a target reports that
//! sequence, which is the progress channel a client paces such a deployment by, rather than no
//! events at all. None of them has run on a host no agent has reported for: each is `Pending`
//! while the deployment is still going and `Skipped` once it is over — "if the deployment of a
//! revision fails on an instance, the remaining deployment lifecycle events are skipped" —
//! which is what a caller who STOPPED the deployment reads for a host it never reached. And
//! success on such a target is what the agent's run on that host came to, so a deployment still
//! in flight never reports one as `Succeeded`
//! (`smithy_query(query="shape",shape="TargetStatus")`: Pending | InProgress | Succeeded |
//! Failed | Skipped | Unknown | Ready).
//!
//! Every reader of a target answers from one projection, so each case reads the same target
//! through `GetDeploymentTarget`, `BatchGetDeploymentTargets` and the deprecated
//! `GetDeploymentInstance` and requires one answer.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::Emulator;
use crate::list_deployment_targets::{deploy, force_status, group_with, register};

/// The lifecycle events of an in-place EC2/on-premises deployment, in the order the agent runs
/// them (the AWS CodeDeploy User Guide's "Lifecycle event hook availability" for an in-place
/// deployment with no load balancer).
const SERVER_EVENTS: &[&str] = &[
    "ApplicationStop",
    "DownloadBundle",
    "BeforeInstall",
    "Install",
    "AfterInstall",
    "ApplicationStart",
    "ValidateService",
];

/// How long a condition is given before the case gives up on it. Generous by design: it is a
/// deadline, not a measurement.
const BUDGET: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses before asking again.
const POLL: Duration = Duration::from_millis(25);

/// The on-premises selector the group every case creates resolves its fleet with.
fn deployable() -> Value {
    json!({
        "onPremisesInstanceTagFilters": [
            {"Key": "Fleet", "Value": "deployable", "Type": "KEY_AND_VALUE"},
        ]
    })
}

/// The `(lifecycle event name, status)` pairs `target` reports, in order.
fn events_of(target: &Value) -> Vec<(String, String)> {
    target["lifecycleEvents"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| {
            (
                event["lifecycleEventName"].as_str().unwrap_or_default().to_string(),
                event["status"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The sequence every event of which reads `status`.
fn every_event(status: &str) -> Vec<(String, String)> {
    SERVER_EVENTS
        .iter()
        .map(|name| ((*name).to_string(), status.to_string()))
        .collect()
}

/// Read the instance target `instance` of `deployment` through the single-target reader,
/// waiting out the window in which the deployment holds no per-target record yet.
async fn instance_target(
    emulator: &Emulator,
    case: &str,
    deployment: &str,
    instance: &str,
) -> Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, body) = emulator
            .call(
                "GetDeploymentTarget",
                json!({"deploymentId": deployment, "targetId": instance}),
            )
            .await;
        if status == 200 {
            return body["deploymentTarget"]["instanceTarget"].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the deployment to resolve its targets, last read {body:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: see the module docs — a target no agent has reported for carries the platform's seven
/// lifecycle events, each `Pending`, and is never reported successful while the deployment
/// runs.
#[tokio::test]
async fn a_target_no_agent_reported_for_awaits_the_platforms_lifecycle_events() {
    let emulator = Emulator::new();
    // Rows differ along the size of the fleet the group resolves, so the rule holds for a
    // target read beside others as well as for an only target.
    let fleets: &[(&str, &[&str])] = &[
        ("one host", &["host-a"]),
        ("three hosts", &["host-b", "host-c", "host-d"]),
    ];
    for (index, (case, fleet)) in fleets.iter().enumerate() {
        let application = format!("awaited-{index}");
        for instance in *fleet {
            register(&emulator, instance, &[("Fleet", "deployable")]).await;
        }
        group_with(&emulator, &application, "Server", &deployable()).await;
        let deployment = deploy(&emulator, &application).await;
        // The deployment is held IN FLIGHT, so what every row reads is a deployment that is
        // still going whatever the machine's own timing: the clock's own completion is what
        // ends such a deployment, and that is pinned by its own suite.
        force_status(&emulator, &deployment, "InProgress", true);

        for instance in *fleet {
            let target = instance_target(&emulator, case, &deployment, instance).await;
            assert_eq!(
                events_of(&target),
                every_event("Pending"),
                "case {case:?}: expected {instance} to await the platform's events, got {target:?}"
            );
            // Every reader of a target answers from one projection.
            let batched = emulator
                .ok(
                    "BatchGetDeploymentTargets",
                    json!({"deploymentId": deployment, "targetIds": [instance]}),
                )
                .await;
            assert_eq!(
                batched["deploymentTargets"][0]["instanceTarget"], target,
                "case {case:?}: expected the batch reader to report the same target, got \
                 {batched:?}"
            );
            let summary = emulator
                .ok(
                    "GetDeploymentInstance",
                    json!({"deploymentId": deployment, "instanceId": instance}),
                )
                .await;
            assert_eq!(
                events_of(&summary["instanceSummary"]),
                events_of(&target),
                "case {case:?}: expected the instance summary to carry the same events, got \
                 {summary:?}"
            );
        }
    }
}

/// RULE: see the module docs — stopping the deployment skips every event of a host it never
/// reached, and the target reads `Skipped`; repeated reads do not advance them.
#[tokio::test]
async fn stopping_the_deployment_skips_every_event_of_an_unreached_host() {
    let emulator = Emulator::new();
    let case = "a stop while the fleet still awaits its events";
    let instance = "host-stopped";
    let application = "awaited-stop";
    register(&emulator, instance, &[("Fleet", "deployable")]).await;
    group_with(&emulator, application, "Server", &deployable()).await;
    let deployment = deploy(&emulator, application).await;
    // Held in flight for the same reason as the table above: the stop under test is a stop of
    // a deployment that is still going.
    force_status(&emulator, &deployment, "InProgress", true);
    // The target is readable once the deployment has resolved its targets, which is what a
    // client waits out before it stops anything.
    let awaiting = instance_target(&emulator, case, &deployment, instance).await;
    assert_eq!(
        events_of(&awaiting),
        every_event("Pending"),
        "case {case:?}: expected the events to be awaited before the stop, got {awaiting:?}"
    );

    let (status, stopped) = emulator
        .call(
            "StopDeployment",
            json!({"deploymentId": deployment, "autoRollbackEnabled": false}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the deployment to be stoppable, got {status} with {stopped:?}"
    );

    // Every event of the host the deployment never reached is skipped, and stays so however
    // many times the target is read.
    for attempt in 0..3 {
        let target = instance_target(&emulator, case, &deployment, instance).await;
        assert_eq!(
            events_of(&target),
            every_event("Skipped"),
            "case {case:?}: read {attempt}: expected every event to be skipped, got {target:?}"
        );
        assert_eq!(
            target["status"].as_str(),
            Some("Skipped"),
            "case {case:?}: read {attempt}: expected the target itself to read Skipped, got \
             {target:?}"
        );
    }
}
