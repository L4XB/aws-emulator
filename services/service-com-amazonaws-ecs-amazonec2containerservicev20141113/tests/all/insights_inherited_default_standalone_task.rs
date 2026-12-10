// SPDX-License-Identifier: CC0-1.0

//! The Container Insights telemetry of a cluster whose workload is a STANDALONE task rather
//! than a service, and how long the task feeding that telemetry is counted for.
//!
//! The rule under test:
//!
//! > `ClusterSetting$value`: "If a cluster value is specified, it will override the
//! > `containerInsights` value set with PutAccountSetting or PutAccountSettingDefault", and
//! > `Cluster$settings` "indicates whether CloudWatch Container Insights is on or off for a
//! > cluster" — so a cluster publishes the `ECS/ContainerInsights` series of its own dimension,
//! > and keeps the Container Insights performance log group beside it, exactly when the value the
//! > cluster CARRIES turns the setting on, whatever placed the workload it reports on and wherever
//! > that value came from. That collection reads the tasks the cluster holds once a cadence of
//! > whole minutes, so the task it counts is what a client watching those minutes is reading: a
//! > container of such a task whose program names a long wait is up across several of those
//! > periods, and its `TaskCount` goes on being collected, rather than ending inside the window a
//! > client reading seconds apart samples a container over.
//!
//! The rows span what the rule generalises over: where the cluster's value came from (the
//! account-wide default it inherited at its create, the create's own `settings` list, a later
//! `UpdateClusterSettings`) and which value it is (`enabled`, `disabled`). The workload is a
//! standalone Fargate task placed by `RunTask` throughout, which is what tells this suite from
//! the sibling ones driven by a service's scheduler
//! ([`crate::container_insights_inherited_account_setting`] and
//! [`crate::insights_task_count_contrast_across_cluster_settings`]): nothing waits for the end of
//! a maintained task's program, so a maintained container's waits take no ceiling at all, while a
//! standalone one's do.
//!
//! Nothing here reaches into a state struct: the setting is written through
//! `PutAccountSettingDefault` and `UpdateClusterSettings`, the cluster read back through
//! `DescribeClusters`, and the telemetry read through CloudWatch's OWN `GetMetricStatistics` and
//! CloudWatch Logs' OWN `DescribeLogGroups`.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cloudwatch, emulator_with_cloudwatch_and_logs, list, logs, ok,
    poll_until, string,
};

/// The namespace Amazon ECS publishes Container Insights metrics in, the metric this suite
/// reads, the unit a count is published in and the dimension a cluster-level metric carries —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// a test pass.
const NAMESPACE: &str = "ECS/ContainerInsights";
const TASK_COUNT: &str = "TaskCount";
const COUNT_UNIT: &str = "Count";
const CLUSTER_DIMENSION: &str = "ClusterName";

/// The account setting, and the cluster setting, named `containerInsights`
/// (`smithy_query(query="shape", shape="ClusterSettingName")` — the single value that enum
/// holds), and the values the rows write.
const SETTING: &str = "containerInsights";
const ENABLED: &str = "enabled";
const DISABLED: &str = "disabled";

/// The image the task's container names, and a program that names a LONG WAIT with nothing
/// after it to do: the container is up for that wait, which is how a standalone task stays
/// running for as long as a client reads its cluster's series.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";
const WAITS: &str = "sleep 3600";

/// How often a poll re-reads, and how long one keeps trying before it gives up. Generous: a
/// collection is owed on the clock, this suite runs beside every other test of the workspace,
/// and every poll stops the instant its own condition holds.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLL_BUDGET: Duration = Duration::from_secs(180);

/// How many COLLECTIONS a WITNESS cluster of the same emulator — one the setting is ON for,
/// holding a standalone task of its own — must have taken before a row asserts that its silent
/// sibling published nothing. Anchoring the emptiness on the witness's own series rather than on
/// a span of wall clock is what makes it a window in which collections DID happen and the silent
/// cluster was passed over, rather than one in which nothing was collected at all.
const WITNESS_COLLECTIONS: f64 = 5.0;

/// One row: the cluster, the value its create NAMES (and `None` for a create that inherits the
/// account default), the value it therefore carries, and whether it publishes.
struct Row {
    case: &'static str,
    cluster: &'static str,
    family: &'static str,
    /// The `containerInsights` value the create's own `settings` list names, and `None` for a
    /// create that names nothing — the inheritance this suite is about.
    requested: Option<&'static str>,
    /// The value `Cluster$settings` is expected to report for it.
    effective: &'static str,
    /// Whether Container Insights is therefore ON for it.
    publishes: bool,
}

/// The account-wide default in force when every row's cluster is created.
const ACCOUNT_DEFAULT: &str = ENABLED;

const ROWS: &[Row] = &[
    Row {
        case: "a cluster that inherits the enabled account default",
        cluster: "insights-standalone-inherit",
        family: "insightsstandaloneinherit",
        requested: None,
        effective: ENABLED,
        publishes: true,
    },
    Row {
        case: "the sibling whose create names disabled over that default",
        cluster: "insights-standalone-control",
        family: "insightsstandalonecontrol",
        requested: Some(DISABLED),
        effective: DISABLED,
        publishes: false,
    },
    Row {
        case: "a cluster whose create names enabled itself",
        cluster: "insights-standalone-explicit",
        family: "insightsstandaloneexplicit",
        requested: Some(ENABLED),
        effective: ENABLED,
        publishes: true,
    },
];

/// RULE: a standalone task's cluster publishes the Container Insights series of its own
/// dimension, and keeps the performance log group, exactly when the `containerInsights` value
/// the cluster carries turns the setting on — the value it inherited at its create as much as
/// one its create named, and one a later update wrote as much as either.
#[tokio::test]
async fn an_inherited_setting_publishes_for_a_standalone_task_like_an_explicit_one() {
    for row in ROWS {
        let case = row.case;
        // Each row on its own emulator, so nothing another row created can be what it reads.
        let router = emulator_with_cloudwatch_and_logs();
        ok(
            &router,
            "PutAccountSettingDefault",
            json!({ "name": SETTING, "value": ACCOUNT_DEFAULT }),
            case,
        )
        .await;
        let mut create = json!({ "clusterName": row.cluster });
        if let Some(value) = row.requested {
            create["settings"] = json!([{ "name": SETTING, "value": value }]);
        }
        ok(&router, "CreateCluster", create, case).await;
        let reported = reported_setting(&router, row.cluster, case).await;
        assert_eq!(
            reported.as_deref(),
            Some(row.effective),
            "case {case:?}: expected {} to carry {:?}, got {reported:?}",
            row.cluster,
            row.effective
        );
        // The account default is rewritten AFTER the create, to the value that would reverse the
        // row's outcome if anything still read the account settings for that cluster: a cluster
        // takes that setting once, at its create.
        ok(
            &router,
            "PutAccountSettingDefault",
            json!({ "name": SETTING, "value": match row.publishes {
                true => DISABLED,
                false => ENABLED,
            } }),
            case,
        )
        .await;

        let task = run_task(&router, row.cluster, row.family, case).await;
        await_running(&router, row.cluster, &task, case).await;

        if row.publishes {
            assert_publishes(&router, row.cluster, case).await;
            continue;
        }
        // The witness: a cluster of the SAME emulator the setting is on for, holding a standalone
        // task of its own, so the silent cluster's emptiness is asserted across collections that
        // really happened rather than across a span of this host's clock.
        let witness = format!("{}-witness", row.cluster);
        ok(
            &router,
            "CreateCluster",
            json!({
                "clusterName": &witness,
                "settings": [{ "name": SETTING, "value": ENABLED }],
            }),
            case,
        )
        .await;
        let witness_family = format!("{}witness", row.family);
        let witness_task = run_task(&router, &witness, &witness_family, case).await;
        await_running(&router, &witness, &witness_task, case).await;
        assert_quiet_while(&router, row.cluster, &witness, case).await;
        // The cluster's own setting is the only suppressor: writing a value that turns it on
        // opens the very series its witness has had all along, for the tasks the cluster holds.
        ok(
            &router,
            "UpdateClusterSettings",
            json!({
                "cluster": row.cluster,
                "settings": [{ "name": SETTING, "value": ENABLED }],
            }),
            case,
        )
        .await;
        assert_publishes(&router, row.cluster, case).await;
    }
}

/// RULE (the window such a task is counted over): the Container Insights collection of a cluster
/// reads the tasks it holds once a cadence of whole minutes, so a standalone task whose program
/// names a long wait is up — and counted — across those periods, rather than ending inside the
/// seconds-scale window a container nothing publishes a series off is bounded over.
#[tokio::test]
async fn the_series_of_an_insights_cluster_outlives_the_seconds_scale_wait_window() {
    let case = "two standalone tasks of one revision, one cluster collected for and one not";
    let router = emulator_with_cloudwatch_and_logs();
    // Two clusters of ONE emulator, so the two tasks run against the same clock: the contrast is
    // read rather than inferred from two runs.
    for (cluster, value) in [("insights-window-on", ENABLED), ("insights-window-off", DISABLED)] {
        ok(
            &router,
            "CreateCluster",
            json!({
                "clusterName": cluster,
                "settings": [{ "name": SETTING, "value": value }],
            }),
            case,
        )
        .await;
    }
    let collected = run_task(&router, "insights-window-on", "insightswindowon", case).await;
    let unwatched = run_task(&router, "insights-window-off", "insightswindowoff", case).await;
    await_running(&router, "insights-window-on", &collected, case).await;
    await_running(&router, "insights-window-off", &unwatched, case).await;

    // The task of the cluster nothing publishes a series off reaches its own verdict: its
    // program's wait is bounded over the window a client reading seconds apart samples it over,
    // and the container's end stops the task.
    let stopped = await_status(&router, "insights-window-off", &unwatched, "STOPPED", case).await;
    assert_eq!(
        stopped["stopCode"],
        json!("EssentialContainerExited"),
        "case {case:?}: expected the unwatched task to stop on its container's end, got {stopped}"
    );

    // The COLLECTED cluster's task is still running at that instant, and its series takes a
    // further collection after it: what a client watching whole published minutes reads.
    let running = described(&router, "insights-window-on", &collected, case).await;
    assert_eq!(
        running["lastStatus"],
        json!("RUNNING"),
        "case {case:?}: expected the collected cluster's task to be RUNNING while its program's \
         wait stands, got {running}"
    );
    let taken = observations(&router, "insights-window-on").await;
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let again = observations(&router, "insights-window-on").await;
        if again > taken {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a further {TASK_COUNT} collection for the watched cluster \
             past the seconds-scale window, got {again} observations against {taken}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let point = latest_task_count(&router, "insights-window-on", case).await;
    assert_eq!(
        point["Maximum"],
        json!(1.0),
        "case {case:?}: expected the watched cluster to still count its one running task, got \
         {point}"
    );
}

/// The `containerInsights` value `DescribeClusters` reports for one cluster
/// (`DescribeClusters$include`: the `SETTINGS` field).
async fn reported_setting(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Option<String> {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster], "include": ["SETTINGS"] }),
        case,
    )
    .await;
    let described = list(&body, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster back, got {body}"));
    list(&described, "settings", case)
        .into_iter()
        .find(|setting| setting["name"] == json!(SETTING))
        .map(|setting| string(&setting, "value", case))
}

/// Register a FARGATE/`awsvpc` revision of `family` and place ONE standalone task of it in
/// `cluster`, answering the task's ARN.
async fn run_task(router: &MultiServiceRouter, cluster: &str, family: &str, case: &str) -> String {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", WAITS],
            }],
        }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let task = list(&placed, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected RunTask to place one task, got {placed}")
        });
    string(&task, "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn described(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// Wait until `DescribeTasks` reports the task in `status`, and answer it as it then stands.
async fn await_status(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    status: &str,
    case: &str,
) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let task = described(router, cluster, task_arn, case).await;
        if task["lastStatus"] == json!(status) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {task_arn} to reach {status}, got {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same for the status a placed task reaches first.
async fn await_running(router: &MultiServiceRouter, cluster: &str, task_arn: &str, case: &str) {
    await_status(router, cluster, task_arn, "RUNNING", case).await;
}

/// Epoch seconds, for the window a statistics read asks about.
fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Every `TaskCount` datapoint CloudWatch holds for one cluster, read the way a client reads it:
/// the cluster dimension alone, at the one-minute period those series are published at.
async fn task_count_datapoints(router: &MultiServiceRouter, cluster: &str) -> Vec<Value> {
    let now = epoch_seconds();
    let stats = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": TASK_COUNT,
            "Dimensions": [{ "Name": CLUSTER_DIMENSION, "Value": cluster }],
            "StartTime": now - 1200.0,
            "EndTime": now + 1200.0,
            "Period": 60,
            "Statistics": ["Maximum", "SampleCount"],
        }),
    )
    .await;
    stats["Datapoints"].as_array().cloned().unwrap_or_default()
}

/// How many OBSERVATIONS the cluster's `TaskCount` series holds in the window read: one per
/// collection taken, which is what grows while the collection goes on.
async fn observations(router: &MultiServiceRouter, cluster: &str) -> f64 {
    task_count_datapoints(router, cluster)
        .await
        .iter()
        .filter_map(|point| point["SampleCount"].as_f64())
        .sum()
}

/// The `TaskCount` datapoint of the LAST period the series holds one for.
async fn latest_task_count(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let mut points = task_count_datapoints(router, cluster).await;
    points.sort_by(|left, right| {
        left["Timestamp"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&right["Timestamp"].as_f64().unwrap_or_default())
    });
    points
        .pop()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {TASK_COUNT} datapoint for {cluster}"))
}

/// The names of the log groups CloudWatch Logs holds under the Container Insights prefix.
async fn insights_log_groups(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogGroups",
        json!({ "logGroupNamePrefix": "/aws/ecs/containerinsights/" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CloudWatch Logs DescribeLogGroups to answer 200, got {status} with {body}"
    );
    body["logGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| group["logGroupName"].as_str().map(str::to_string))
        .collect()
}

/// The performance log group of one cluster, by the naming Container Insights keeps it under —
/// spelled out here rather than imported.
fn performance_group(cluster: &str) -> String {
    format!("/aws/ecs/containerinsights/{cluster}/performance")
}

/// Everything a cluster the setting is ON for owes while a task runs in it: a count of the tasks
/// it holds, in the unit a count is published in, and the performance log group beside it.
async fn assert_publishes(router: &MultiServiceRouter, cluster: &str, case: &str) {
    let point = poll_until(
        case,
        &format!("a {TASK_COUNT} datapoint counting the running task of {cluster}"),
        || async {
            json!(task_count_datapoints(router, cluster)
                .await
                .into_iter()
                .find(|point| point["Maximum"].as_f64().is_some_and(|maximum| maximum >= 1.0)))
        },
        |answered| !answered.is_null(),
    )
    .await;
    assert_eq!(
        point["Unit"],
        json!(COUNT_UNIT),
        "case {case:?}: expected {TASK_COUNT} in {COUNT_UNIT} for {cluster}, got {point}"
    );
    let wanted = performance_group(cluster);
    poll_until(
        case,
        &format!("the performance log group {wanted}"),
        || async { json!(insights_log_groups(router).await) },
        |answered| answered.as_array().is_some_and(|groups| groups.contains(&json!(wanted))),
    )
    .await;
}

/// Assert that one cluster publishes NOTHING over a window in which collections DID happen: the
/// `witness` cluster of the same emulator — one the setting is ON for, holding a standalone task
/// of its own — is read until its series has taken [`WITNESS_COLLECTIONS`] of them, and the
/// silent cluster is re-read on every look. An emptiness that holds across another cluster's
/// collections is one the SETTING suppressed rather than one read before the clock had anything
/// to publish at all.
async fn assert_quiet_while(
    router: &MultiServiceRouter,
    cluster: &str,
    witness: &str,
    case: &str,
) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let points = task_count_datapoints(router, cluster).await;
        assert!(
            points.is_empty(),
            "case {case:?}: expected no {TASK_COUNT} datapoint for {cluster}, got {points:?}"
        );
        let groups = insights_log_groups(router).await;
        assert!(
            !groups.contains(&performance_group(cluster)),
            "case {case:?}: expected no performance log group for {cluster}, got {groups:?}"
        );
        let collections = observations(router, witness).await;
        if collections >= WITNESS_COLLECTIONS {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the witness cluster {witness} to take at least \
             {WITNESS_COLLECTIONS} collections, got {collections}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
