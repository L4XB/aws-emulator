// SPDX-License-Identifier: CC0-1.0

//! WHAT a service's monitoring configuration changes: the RESOLUTION its own `AWS/ECS` series
//! are collected at.
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A service's monitoring configuration "defines the resolution for the service-level
//! > `CPUUtilization` and `MemoryUtilization` Amazon CloudWatch metrics. When not specified,
//! > Amazon ECS uses the default resolution of `60` seconds" — so the metrics a configuration
//! > names are COLLECTED at the resolution it states, one observation per collection interval,
//! > and every metric it does not name goes on being collected once a minute.
//!
//! So a minute of a series collected at twenty seconds aggregates three observations and a
//! minute of one collected at the default aggregates one, which is what a client reading the
//! series back sees — and what makes a twenty-second alarm period evaluable at all.
//!
//! The rows differ along which metrics the configuration names (the CPU series alone, both
//! series, and a service that names none), so each row asserts the per-minute observation count
//! of BOTH series rather than of the one it configured.
//!
//! Nothing here reaches into a state struct: the cluster, the revision and the services are
//! created through the ECS front door, and the series are read back through CloudWatch's OWN
//! `GetMetricStatistics` — the same store a client's `PutMetricData` writes into.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cloudwatch, emulator_with_cloudwatch_and_logs, ok, register_capacity};

/// The namespace a service's own utilization is published in, and the two metric names it
/// carries.
const NAMESPACE: &str = "AWS/ECS";
const CPU_METRIC: &str = "CPUUtilization";
const MEMORY_METRIC: &str = "MemoryUtilization";

/// The two resolutions a monitoring configuration may state, and the observations per minute
/// each of them collects.
const HIGH_RESOLUTION_SECONDS: i64 = 20;
const DEFAULT_RESOLUTION_SECONDS: i64 = 60;
const MINUTE_SECONDS: i64 = 60;

/// The cluster every service of this suite runs in, and the image its containers run.
const CLUSTER: &str = "resolutions";
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// How often a poll looks again, and how long one keeps looking. Generous: the series are
/// published as the clock moves the tasks they measure, this suite runs beside every other test
/// of the workspace, and every poll stops the instant its own condition holds.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// One row: a service, the configuration it states, and the resolution each of its two series is
/// then collected at.
struct Row {
    case: &'static str,
    service: &'static str,
    monitoring: Option<Value>,
    cpu_seconds: i64,
    memory_seconds: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the CPU series alone at the high resolution",
            service: "fastcpu",
            monitoring: Some(json!({
                "metricConfigurations": [
                    { "metricNames": [CPU_METRIC], "resolutionSeconds": HIGH_RESOLUTION_SECONDS },
                ],
            })),
            cpu_seconds: HIGH_RESOLUTION_SECONDS,
            memory_seconds: DEFAULT_RESOLUTION_SECONDS,
        },
        Row {
            case: "both series at the high resolution",
            service: "fastboth",
            monitoring: Some(json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC, MEMORY_METRIC],
                        "resolutionSeconds": HIGH_RESOLUTION_SECONDS,
                    },
                ],
            })),
            cpu_seconds: HIGH_RESOLUTION_SECONDS,
            memory_seconds: HIGH_RESOLUTION_SECONDS,
        },
        Row {
            case: "a service that states no configuration at all",
            service: "defaultboth",
            monitoring: None,
            cpu_seconds: DEFAULT_RESOLUTION_SECONDS,
            memory_seconds: DEFAULT_RESOLUTION_SECONDS,
        },
    ]
}

/// Epoch seconds, for the window a statistics read asks about.
fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// How many observations the busiest MINUTE of one series aggregates, and how many minutes of it
/// hold any observation at all.
///
/// Read at a one-minute period, so each window is one minute of the series whatever resolution
/// it was collected at: a minute of a twenty-second series holds three observations and a minute
/// of a per-minute series holds one.
async fn per_minute(router: &MultiServiceRouter, service: &str, metric: &str) -> (i64, usize) {
    let now = epoch_seconds();
    let body = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [
                { "Name": "ClusterName", "Value": CLUSTER },
                { "Name": "ServiceName", "Value": service },
            ],
            "StartTime": now - 1800.0,
            "EndTime": now + 1800.0,
            "Period": MINUTE_SECONDS,
            "Statistics": ["SampleCount"],
        }),
    )
    .await;
    let points = body["Datapoints"].as_array().cloned().unwrap_or_default();
    let busiest = points
        .iter()
        .filter_map(|point| point["SampleCount"].as_f64())
        .fold(0.0_f64, f64::max);
    (busiest as i64, points.len())
}

/// Create the cluster capacity, the revision and the service one row describes.
async fn set_up(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.service,
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                // A program that stays up, so the task it runs stays RUNNING and goes on being
                // measured, and a reservation for the memory percentage to be taken of.
                "command": ["sh", "-c", "sleep 1700"],
                "cpu": 128,
                "memory": 128,
            }],
        }),
        case,
    )
    .await;
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": row.service,
        "taskDefinition": row.service,
        "desiredCount": 1,
        "launchType": "EC2",
    });
    if let Some(monitoring) = row.monitoring.as_ref() {
        request["monitoring"] = monitoring.clone();
    }
    ok(router, "CreateService", request, case).await;
}

/// The observations per minute a series collected at `resolution_seconds` aggregates.
fn observations_per_minute(resolution_seconds: i64) -> i64 {
    MINUTE_SECONDS / resolution_seconds
}

/// RULE: each of a service's two series is collected at the resolution its monitoring
/// configuration states for it, and once a minute where it states none.
#[tokio::test]
async fn each_series_is_collected_at_the_resolution_its_configuration_states() {
    let router = emulator_with_cloudwatch_and_logs();
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        "the cluster",
    )
    .await;
    register_capacity(&router, CLUSTER, "capacity").await;
    // Every row is set up before any is read, so the clock-owed collections of all of them fall
    // due together rather than one row's budget after another's.
    let rows = rows();
    for row in &rows {
        set_up(&router, row).await;
    }

    for row in &rows {
        let case = row.case;
        for (metric, resolution) in [
            (CPU_METRIC, row.cpu_seconds),
            (MEMORY_METRIC, row.memory_seconds),
        ] {
            let wanted = observations_per_minute(resolution);
            // The collections are the CLOCK's work, so this waits for the CONDITION — a whole
            // minute of the series — rather than for a span.
            let deadline = Instant::now() + POLL_BUDGET;
            loop {
                let (busiest, minutes) = per_minute(&router, row.service, metric).await;
                if busiest >= wanted || Instant::now() >= deadline {
                    assert_eq!(
                        busiest, wanted,
                        "case {case:?}: expected a minute of {metric} to aggregate {wanted} \
                         observation(s) at {resolution}s resolution, got {busiest} over \
                         {minutes} minute(s)"
                    );
                    break;
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        }
    }
}
