// SPDX-License-Identifier: CC0-1.0

//! An alarm written over a Container Insights COUNT before the records it counts exist: it is
//! decided throughout by its own evaluation, so it follows the tasks the cluster really runs
//! rather than staying wherever it started.
//!
//! The rules under test, over the whole class rather than one request:
//!
//! > 1. A task Amazon ECS accepts SETTLES out of its transient statuses on the clock, whether a
//! >    service's scheduler placed it or a standalone launch did: `Task$lastStatus` is "the last
//! >    known status for the task", and a settled task is either `RUNNING` — carrying
//! >    `Task$startedAt`, "the Unix timestamp for the time when the task started", and nothing
//! >    about a stop — or `STOPPED` carrying `Task$stoppedReason`, "the reason that the task was
//! >    stopped". A task left in neither is not a state a caller is left in, so
//! >    `Service$runningCount` ("the number of tasks in the cluster that are in the `RUNNING`
//! >    state") reaches the `Service$desiredCount` its service was asked for.
//! > 2. A cluster whose `containerInsights` setting is on publishes those very counts into the
//! >    `ECS/ContainerInsights` namespace — service-level ones dimensioned by `ClusterName` and
//! >    `ServiceName`, cluster-level ones by `ClusterName` alone — and a metric alarm over such a
//! >    series is decided by its OWN evaluation at every stage: while that series holds nothing,
//! >    by the treatment its missing data was configured with ("`breaching` — Missing data points
//! >    are treated as breaching the threshold", `PutMetricAlarmInput$TreatMissingData`), and once
//! >    the records exist and the collection publishes them, by the datapoints themselves — so an
//! >    alarm whose published count FAILS its own comparison reports `OK`, and records that move as
//! >    a `StateUpdate` history item ("the type of alarm history item",
//! >    `AlarmHistoryItem$HistoryItemType`) whose `HistorySummary` ("a summary of the alarm
//! >    history, in text format") and `HistoryData` ("data about the alarm, in JSON format") name
//! >    the state it moved into.
//!
//! Which is to say: an alarm created AHEAD of the data — the order a client that alarms on
//! capacity before it deploys writes it in — starts on the side its missing-data treatment puts it
//! and then follows reality, instead of standing where it began.
//!
//! The rows differ along what the rules generalise over: WHICH series the alarm watches and at
//! which level it is dimensioned (a service's running task count, a service's desired count, a
//! cluster's own task count), the STATISTIC each period is folded by, the DIRECTION and the VALUE
//! of the comparison whose negation `OK` means, HOW MANY periods the look-back covers, and HOW MANY
//! tasks the service runs. The recorded case — one `desiredCount` 1 Fargate service whose running
//! task count a client alarms under, with `TreatMissingData` `breaching` — is the first row.
//! Beside them a NEGATIVE CONTROL: a service the scheduler holds at no tasks, whose published count
//! keeps standing on the breaching side, so the `OK` above is the data's doing and not the alarm's
//! age.
//!
//! Nothing here reaches into a state struct: the cluster, the revision, the service and the
//! standalone launch go through Amazon ECS's own API, the counts come back through
//! `DescribeServices`/`DescribeTasks`, and every alarm and datapoint through CloudWatch's own
//! `PutMetricAlarm`, `DescribeAlarms`, `DescribeAlarmHistory` and `GetMetricStatistics`. No call
//! forces a state: `SetAlarmState` is never used. Every wait polls the CONDITION rather than a
//! span, nothing asserts on how long a step took, and a wait for an alarm to report a state is
//! given a deadline wider than the span that alarm's own configuration needs to reach a verdict
//! about a count just published ([`alarm_budget`]) — so what the suite reports is what the
//! emulator did, not where the clock stood when it started.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, cloudwatch, count, emulator_with_cloudwatch_and_logs,
    list, ok, poll_until, poll_until_within, string, POLL_BUDGET,
};

/// The namespace Amazon ECS publishes Container Insights metrics in, the dimensions those metrics
/// carry and the three this suite watches — spelled out here rather than imported from the
/// implementation, so a wrong constant there cannot make a test pass.
///
/// SOURCE: the CloudWatch User Guide's "Amazon ECS Container Insights metrics" table, whose
/// service-level rows are dimensioned by `ClusterName, ServiceName` and whose cluster-level rows by
/// `ClusterName`.
const NAMESPACE: &str = "ECS/ContainerInsights";
const CLUSTER_DIMENSION: &str = "ClusterName";
const SERVICE_DIMENSION: &str = "ServiceName";
const RUNNING_TASK_COUNT: &str = "RunningTaskCount";
const DESIRED_TASK_COUNT: &str = "DesiredTaskCount";
const TASK_COUNT: &str = "TaskCount";

/// The cluster setting that decides whether that namespace is published at all
/// (`ClusterSetting$name`, `Cluster$settings`: "indicates whether CloudWatch Container Insights is
/// on or off for a cluster"), and the value every cluster below carries.
const CONTAINER_INSIGHTS: &str = "containerInsights";
const INSIGHTS_ENABLED: &str = "enabled";

/// The missing-data treatment every alarm below is written with, which is what decides it while
/// the series it watches holds nothing: "`breaching` — Missing data points are treated as
/// breaching the threshold" (`PutMetricAlarmInput$TreatMissingData`).
const TREAT_MISSING_BREACHING: &str = "breaching";

/// The period every alarm below is evaluated over, in seconds: the shortest a metric alarm may be
/// evaluated on at all ("Valid values are 10, 20, 30, and any multiple of 60",
/// `PutMetricAlarmInput$Period`), so the span an alarm here needs to reach a verdict about a count
/// just published — its period beside the look-back it grades ([`verdict_span`]) — is the smallest
/// a metric alarm has. What the rules generalise over is WHICH series an alarm watches and over
/// how many periods, not how wide one period is, so the narrowest one still carries every row.
const ALARM_PERIOD: i64 = 10;

/// The alarm kind a client polling for a metric alarm asks about (`DescribeAlarmsInput$AlarmTypes`,
/// `DescribeAlarmHistoryInput$AlarmTypes`), and the history item kind that records a state move
/// (`HistoryItemType`: ConfigurationUpdate | StateUpdate | Action | AlarmContributorStateUpdate |
/// AlarmContributorAction).
const METRIC_ALARM_TYPE: &str = "MetricAlarm";
const STATE_UPDATE: &str = "StateUpdate";

/// The two `StateValue` values this suite reads, of the modelled catalog
/// (`StateValue`: OK | ALARM | INSUFFICIENT_DATA).
const OK_STATE: &str = "OK";
const ALARM_STATE: &str = "ALARM";

/// The two settled `Task$lastStatus` values of the lifecycle, and the container status a running
/// task's container reports.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The image every container names, held in the one public gallery these suites pull through, and
/// the program it runs: a wait with nothing else to do, which is how the container of a maintained
/// service stays up while its count is collected and graded.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";
const STAYS_UP: [&str; 3] = ["sh", "-c", "sleep 1800"];

/// The Fargate task size every revision declares (`TaskDefinition$cpu`: "256 (.25 vCPU) -
/// Available memory values: 512 (0.5 GB), 1024 (1 GB), 2048 (2 GB)").
const TASK_CPU: &str = "256";
const TASK_MEMORY: &str = "512";

/// How often the negative control looks again, and how long it keeps looking, while asserting a
/// state NEVER arrives.
///
/// The window is the span the alarm it watches needs to reach a verdict about a count just
/// published ([`verdict_span`]) twice over, so a state the control says is never reported is one
/// that was never reported rather than one the alarm could not have reported yet.
const QUIET_POLL: Duration = Duration::from_millis(100);
const QUIET_VERDICT_SPANS: u32 = 2;

/// The span one row's alarm needs to reach a VERDICT about a count published now: a datapoint is
/// graded only once the period it lands in has closed, and the verdict is taken over the alarm's
/// `EvaluationPeriods` — "the number of periods over which data is compared to the specified
/// threshold" — so the alarm speaks about a count no earlier than `Period` x
/// (`EvaluationPeriods` + 1) after it was published.
fn verdict_span(row: &Row) -> Duration {
    let periods = u64::try_from(row.evaluation_periods.saturating_add(1)).unwrap_or(1);
    let period = u64::try_from(ALARM_PERIOD).unwrap_or(1);
    Duration::from_secs(period.saturating_mul(periods))
}

/// How long a wait for one row's alarm to REPORT a state keeps looking before it gives up.
///
/// The span that alarm's own configuration needs to reach the verdict ([`verdict_span`]), beside
/// the suite's generic budget — so the deadline is generous relative to the span the condition
/// really takes, rather than a race against it: a wait that can expire before the alarm could
/// possibly have spoken is decided by where the clock happened to stand when the test started
/// and by how fast the host runs, which is not what any of this is about.
fn alarm_budget(row: &Row) -> Duration {
    verdict_span(row) + POLL_BUDGET
}

/// How wide a window a statistics read asks about, in seconds: far enough back to hold every
/// collection this suite could have made, and far enough ahead to hold the period the clock is in.
const READ_BACK_SECS: f64 = 900.0;
const READ_AHEAD_SECS: f64 = 300.0;

/// One row: the cluster and the service whose records feed the series, and the alarm written over
/// that series before either exists.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The alarm's name, the cluster it watches, and the service whose name doubles as the
    /// task-definition family it runs.
    alarm: &'static str,
    cluster: &'static str,
    service: &'static str,
    /// The series: the metric, and whether its dimensions name the service beside the cluster or
    /// the cluster alone.
    metric: &'static str,
    per_service: bool,
    /// The statistic each period is folded by, the comparison that fold is graded with and the
    /// value it is compared against. The comparison is the BREACHING condition, so a row reaches
    /// `OK` by having its published data FAIL it.
    statistic: &'static str,
    comparison: &'static str,
    threshold: f64,
    /// How many periods the look-back covers.
    evaluation_periods: i64,
    /// How many tasks the scheduler holds the service at.
    desired: i64,
}

impl Row {
    /// The dimension list the row's series is identified by.
    fn dimensions(self) -> Value {
        if self.per_service {
            json!([
                { "Name": CLUSTER_DIMENSION, "Value": self.cluster },
                { "Name": SERVICE_DIMENSION, "Value": self.service },
            ])
        } else {
            json!([{ "Name": CLUSTER_DIMENSION, "Value": self.cluster }])
        }
    }

    /// Whether `value` BREACHES this row's comparison — the arithmetic the operators this table
    /// uses name, out of the modelled catalog (`ComparisonOperator`).
    fn breaches(self, value: f64) -> bool {
        match self.comparison {
            "LessThanThreshold" => value < self.threshold,
            "GreaterThanThreshold" => value > self.threshold,
            other => panic!("case {:?}: this suite writes no {other} alarm", self.case),
        }
    }
}

/// The table: one row per shape the rules generalise over.
const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a client alarms on the running task count falling under one task,
        // before the service that runs it exists, and waits for OK once it really runs one.
        case: "the recorded shape: the running task count of a one-task service",
        alarm: "insights-count-running-one",
        cluster: "insightscountone",
        service: "countrunsone",
        metric: RUNNING_TASK_COUNT,
        per_service: true,
        statistic: "Maximum",
        comparison: "LessThanThreshold",
        threshold: 1.0,
        evaluation_periods: 1,
        desired: 1,
    },
    Row {
        case: "a two-task service watched under two tasks, over two periods",
        alarm: "insights-count-running-two",
        cluster: "insightscounttwo",
        service: "countrunstwo",
        metric: RUNNING_TASK_COUNT,
        per_service: true,
        statistic: "Maximum",
        comparison: "LessThanThreshold",
        threshold: 2.0,
        evaluation_periods: 2,
        desired: 2,
    },
    Row {
        case: "the cluster's own task count, dimensioned by the cluster alone",
        alarm: "insights-count-cluster-tasks",
        cluster: "insightscountcluster",
        service: "countclustertasks",
        metric: TASK_COUNT,
        per_service: false,
        statistic: "Maximum",
        comparison: "LessThanThreshold",
        threshold: 1.0,
        evaluation_periods: 1,
        desired: 1,
    },
    Row {
        // A count of tasks is never below none, so what decides this alarm once its series opens
        // is that the series carries data at all.
        case: "the count the service was asked for, folded by its Minimum",
        alarm: "insights-count-desired",
        cluster: "insightscountdesired",
        service: "countdesired",
        metric: DESIRED_TASK_COUNT,
        per_service: true,
        statistic: "Minimum",
        comparison: "LessThanThreshold",
        threshold: 0.0,
        evaluation_periods: 1,
        desired: 1,
    },
    Row {
        case: "a running task count watched from ABOVE rather than below",
        alarm: "insights-count-ceiling",
        cluster: "insightscountceiling",
        service: "countceiling",
        metric: RUNNING_TASK_COUNT,
        per_service: true,
        statistic: "Maximum",
        comparison: "GreaterThanThreshold",
        threshold: 10.0,
        evaluation_periods: 1,
        desired: 1,
    },
];

/// The NEGATIVE CONTROL: a service the scheduler holds at no tasks at all, whose published running
/// task count therefore keeps standing on the breaching side of the first row's comparison.
const IDLE: Row = Row {
    case: "a service the scheduler holds at no tasks",
    alarm: "insights-count-idle",
    cluster: "insightscountidle",
    service: "countidle",
    metric: RUNNING_TASK_COUNT,
    per_service: true,
    statistic: "Maximum",
    comparison: "LessThanThreshold",
    threshold: 1.0,
    evaluation_periods: 1,
    desired: 0,
};

/// The task-definition family the STANDALONE launch of the first row's cluster runs — a launch no
/// service placed, which is the other half of rule 1.
const STANDALONE_FAMILY: &str = "countstandalone";

/// Epoch seconds, for the window a statistics read asks about.
fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// One row's cluster, created with Container Insights ON, and the setting read back off it — the
/// precondition the whole collection rests on.
async fn given_cluster(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ok(
        router,
        "CreateCluster",
        json!({
            "clusterName": row.cluster,
            "settings": [{ "name": CONTAINER_INSIGHTS, "value": INSIGHTS_ENABLED }],
        }),
        case,
    )
    .await;
    let described = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [row.cluster], "include": ["SETTINGS"] }),
        case,
    )
    .await;
    let cluster = list(&described, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster back, got {described}"));
    let reported = list(&cluster, "settings", case)
        .into_iter()
        .find(|setting| setting["name"] == json!(CONTAINER_INSIGHTS))
        .and_then(|setting| setting["value"].as_str().map(str::to_string));
    assert_eq!(
        reported.as_deref(),
        Some(INSIGHTS_ENABLED),
        "case {case:?}: the cluster must report the collection it was created with, got {cluster}"
    );
}

/// The alarm one row configures over its own series, written BEFORE the service whose records feed
/// it exists. `DatapointsToAlarm` is deliberately left out, so it takes its documented default of
/// `EvaluationPeriods` ("the number of data points that must be breaching to trigger the alarm").
async fn put_alarm(router: &MultiServiceRouter, row: &Row) {
    cloudwatch(
        router,
        "PutMetricAlarm",
        json!({
            "AlarmName": row.alarm,
            "Namespace": NAMESPACE,
            "MetricName": row.metric,
            "Dimensions": row.dimensions(),
            "Statistic": row.statistic,
            "Period": ALARM_PERIOD,
            "EvaluationPeriods": row.evaluation_periods,
            "Threshold": row.threshold,
            "ComparisonOperator": row.comparison,
            "TreatMissingData": TREAT_MISSING_BREACHING,
        }),
    )
    .await;
}

/// One row's revision and the service the scheduler then holds at the row's count.
async fn given_service(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.service,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": TASK_CPU,
            "memory": TASK_MEMORY,
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                "command": STAYS_UP,
            }],
        }),
        case,
    )
    .await;
    let created = ok(
        router,
        "CreateService",
        json!({
            "cluster": row.cluster,
            "serviceName": row.service,
            "taskDefinition": row.service,
            "desiredCount": row.desired,
            "launchType": "FARGATE",
            "networkConfiguration": public_network(),
        }),
        case,
    )
    .await;
    assert_eq!(
        created["service"]["desiredCount"].as_i64(),
        Some(row.desired),
        "case {case:?}: the create keeps the count the caller asked for, got {created}"
    );
}

/// The `awsvpc` placement every launch below names: the subnets these suites hold, with
/// `AwsVpcConfiguration$assignPublicIp` ENABLED — "whether the task's elastic network interface
/// receives a public IP address" — which is how a placement into a public subnet reaches the
/// gallery its image is held in.
fn public_network() -> Value {
    let mut network = awsvpc_network_configuration();
    network["awsvpcConfiguration"]["assignPublicIp"] = json!("ENABLED");
    network
}

/// One row's alarm, as `DescribeAlarms` reports it.
async fn described(router: &MultiServiceRouter, row: &Row) -> Value {
    let answer = cloudwatch(
        router,
        "DescribeAlarms",
        json!({ "AlarmNames": [row.alarm], "AlarmTypes": [METRIC_ALARM_TYPE] }),
    )
    .await;
    answer["MetricAlarms"][0].clone()
}

/// That alarm once it REPORTS `wanted`, looked for until it does. NOTHING forces the state: the
/// reads are reads, and what moves the alarm is the evaluation the clock owes it.
async fn settled_in(router: &MultiServiceRouter, row: &Row, wanted: &str) -> Value {
    let reported = poll_until_within(
        row.case,
        &format!(
            "the alarm {} over {} {} to reach {wanted} on its own evaluation",
            row.alarm, NAMESPACE, row.metric
        ),
        alarm_budget(row),
        || described(router, row),
        |alarm| alarm["StateValue"] == json!(wanted),
    )
    .await;
    assert!(
        reported["StateReason"]
            .as_str()
            .is_some_and(|reason| !reason.trim().is_empty()),
        "case {:?}: the settled alarm must report why it is in {wanted}, got {reported}",
        row.case
    );
    reported
}

/// Every datapoint CloudWatch holds for one row's series, folded by that row's own statistic —
/// what a client watching that series reads.
async fn datapoints(router: &MultiServiceRouter, row: &Row) -> Vec<Value> {
    let now = epoch_seconds();
    let stats = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": row.metric,
            "Dimensions": row.dimensions(),
            "StartTime": now - READ_BACK_SECS,
            "EndTime": now + READ_AHEAD_SECS,
            "Period": ALARM_PERIOD,
            "Statistics": [row.statistic],
        }),
    )
    .await;
    stats["Datapoints"].as_array().cloned().unwrap_or_default()
}

/// Assert that the series one row's alarm watches holds NO datapoint — the precondition its first
/// state rests on, so what put it there is the treatment its missing data was configured with.
async fn assert_empty_series(router: &MultiServiceRouter, row: &Row, when: &str) {
    let points = datapoints(router, row).await;
    assert!(
        points.is_empty(),
        "case {:?}: {when}, the series {} of {} must hold no datapoint, got {points:?}",
        row.case,
        row.metric,
        row.dimensions()
    );
}

/// The values the evaluation that decided the reported state really GRADED, out of "an explanation
/// for the alarm state, in JSON format" (`MetricAlarm$StateReasonData`).
fn graded_values(row: &Row, reported: &Value) -> Vec<f64> {
    let case = row.case;
    let text = reported["StateReasonData"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a StateReasonData on {reported}"));
    let record: Value = serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: StateReasonData is not JSON: {error}"));
    record["recentDatapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_f64)
        .collect()
}

/// The `StateUpdate` history items one row's alarm holds, oldest first, as `DescribeAlarmHistory`
/// reports them — "the type of alarm history item" (`AlarmHistoryItem$HistoryItemType`) read back
/// through the operation a client audits transitions with.
async fn state_updates(router: &MultiServiceRouter, row: &Row) -> Vec<Value> {
    let answer = cloudwatch(
        router,
        "DescribeAlarmHistory",
        json!({
            "AlarmName": row.alarm,
            "AlarmTypes": [METRIC_ALARM_TYPE],
            "HistoryItemType": STATE_UPDATE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await;
    answer["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Whether one history item records a move INTO `state`: the `HistoryData` document names it as
/// the new state, and the `HistorySummary` text says so too.
fn records_move_into(item: &Value, state: &str) -> bool {
    let data: Option<Value> = item["HistoryData"]
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok());
    let new_state = data
        .as_ref()
        .and_then(|data| data["newState"]["stateValue"].as_str().map(str::to_string));
    let summary = item["HistorySummary"].as_str().unwrap_or_default();
    new_state.as_deref() == Some(state) && summary.contains(state)
}

/// One row's service once it holds exactly the tasks it wants, every one of them asserted to be a
/// SETTLED task — which is rule 1 read through the records a service keeps.
async fn converged(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let service = poll_until(
        case,
        &format!("the service to hold the {} task(s) it wants", row.desired),
        || async {
            let body = ok(
                router,
                "DescribeServices",
                json!({ "cluster": row.cluster, "services": [row.service] }),
                case,
            )
            .await;
            list(&body, "services", case)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {body}"))
        },
        |service| {
            service["runningCount"] == json!(row.desired) && service["pendingCount"] == json!(0)
        },
    )
    .await;
    assert_eq!(
        count(&service, "desiredCount", case),
        row.desired,
        "case {case:?}: the converged service still wants the count it was asked for, got {service}"
    );

    let listed = ok(
        router,
        "ListTasks",
        json!({
            "cluster": row.cluster,
            "serviceName": row.service,
            "desiredStatus": RUNNING,
        }),
        case,
    )
    .await;
    let arns: Vec<Value> = list(&listed, "taskArns", case);
    assert_eq!(
        arns.len() as i64,
        row.desired,
        "case {case:?}: the service holds one task per task it wants, got {listed}"
    );
    if arns.is_empty() {
        return;
    }
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": row.cluster, "tasks": arns }),
        case,
    )
    .await;
    for task in list(&body, "tasks", case) {
        assert_settled(&task, case, "a task of a converged service");
        assert_eq!(
            task["lastStatus"],
            json!(RUNNING),
            "case {case:?}: a task of a converged service is running, got {task}"
        );
    }
}

/// Everything rule 1 says of a SETTLED task: it is `RUNNING` with the instant it started and
/// nothing recorded about a stop, or `STOPPED` with the reason that stopped it — and never left in
/// a transient status.
fn assert_settled(task: &Value, case: &str, what: &str) {
    match task["lastStatus"].as_str() {
        Some(RUNNING) => {
            assert!(
                task["startedAt"].is_number(),
                "case {case:?}: {what} that is {RUNNING} carries the instant it started, got {task}"
            );
            for member in ["stopCode", "stoppedReason", "stoppedAt"] {
                assert_absent(task, member, case);
            }
        }
        Some(STOPPED) => {
            assert!(
                task["stoppedReason"]
                    .as_str()
                    .is_some_and(|reason| !reason.trim().is_empty()),
                "case {case:?}: {what} that is {STOPPED} carries the reason it stopped, got {task}"
            );
        }
        other => panic!(
            "case {case:?}: {what} must settle at {RUNNING} or {STOPPED}, got {other:?} in {task}"
        ),
    }
}

/// RULE: every row's alarm, written over its Container Insights series BEFORE the service that
/// feeds it exists, starts on the side its missing data puts it and then follows the tasks the
/// cluster really runs — reaching `OK` over published datapoints its own comparison fails, and
/// recording that move as a `StateUpdate` history item that names the state moved into.
#[tokio::test]
async fn an_insights_count_alarm_written_before_its_service_follows_the_tasks_it_counts() {
    let router = emulator_with_cloudwatch_and_logs();

    // Every cluster and every alarm first, so each alarm is written while the series it names is
    // empty and the clock-owed evaluations of all of them fall due together.
    for row in ROWS {
        given_cluster(&router, row).await;
        put_alarm(&router, row).await;
    }
    for row in ROWS {
        settled_in(&router, row, ALARM_STATE).await;
        // And it was decided over nothing: the series holds no datapoint, so what put the alarm
        // there is the treatment its missing data was configured with.
        assert_empty_series(&router, row, "while the records it counts do not exist").await;
    }

    // Now the records: every row's service up front, so each row's clock-owed placements run
    // beside the others rather than one row's wait after another's.
    for row in ROWS {
        given_service(&router, row).await;
    }
    // Beside the first row's service, a STANDALONE launch no service placed — the other half of
    // rule 1. Its tasks carry no `ServiceName`, so the first row's own series counts none of them.
    let standalone = standalone_launch(&router, &ROWS[0]).await;

    for row in ROWS {
        let case = row.case;
        converged(&router, row).await;

        let reported = settled_in(&router, row, OK_STATE).await;
        // The state is the alarm's own, over the series the row named...
        assert_eq!(
            reported["MetricName"],
            json!(row.metric),
            "case {case:?}: expected the alarm to watch {}, got {reported}",
            row.metric
        );
        assert_eq!(
            reported["Namespace"],
            json!(NAMESPACE),
            "case {case:?}: expected the alarm to watch {NAMESPACE}, got {reported}"
        );
        // ...and it rests on datapoints the comparison does NOT hold for, which is what `OK` means
        // for this alarm: the count that was published, not a state nothing graded.
        let graded = graded_values(row, &reported);
        assert!(
            graded.iter().any(|value| !row.breaches(*value)),
            "case {case:?}: expected {OK_STATE} to rest on a {} the comparison {} {} fails for, got \
             {graded:?}",
            row.statistic,
            row.comparison,
            row.threshold
        );
        // The series really carries that count, read back the way a client reads it.
        let points = datapoints(&router, row).await;
        assert!(
            points
                .iter()
                .filter_map(|point| point[row.statistic].as_f64())
                .any(|value| !row.breaches(value)),
            "case {case:?}: the published {} of {} must carry a {} the comparison fails for, got \
             {points:?}",
            row.metric,
            row.dimensions(),
            row.statistic
        );

        // And the move is auditable: one `StateUpdate` item naming the state it moved into.
        let history = state_updates(&router, row).await;
        assert!(
            history
                .iter()
                .any(|item| records_move_into(item, OK_STATE)),
            "case {case:?}: the move into {OK_STATE} owes a {STATE_UPDATE} history item naming it, \
             got {history:?}"
        );
        for item in &history {
            assert_eq!(
                item["AlarmName"],
                json!(row.alarm),
                "case {case:?}: every history item names its own alarm, got {item}"
            );
            assert_eq!(
                item["HistoryItemType"],
                json!(STATE_UPDATE),
                "case {case:?}: the read asked for {STATE_UPDATE} items alone, got {item}"
            );
        }
    }

    // The standalone launch settled too, on the clock and with nothing but reads made of it.
    let case = ROWS[0].case;
    let settled = poll_until(
        case,
        "the standalone launch to settle out of its transient statuses",
        || describe_task(&router, ROWS[0].cluster, &standalone, case),
        |task| task["lastStatus"] == json!(RUNNING) || task["lastStatus"] == json!(STOPPED),
    )
    .await;
    assert_settled(&settled, case, "a task a standalone launch placed");
}

/// One standalone `RunTask` of the row's cluster, answering the ARN of the task it placed: a launch
/// no service's scheduler made, whose settle is rule 1's other half.
async fn standalone_launch(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": STANDALONE_FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": TASK_CPU,
            "memory": TASK_MEMORY,
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                "command": STAYS_UP,
            }],
        }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": row.cluster,
            "taskDefinition": STANDALONE_FAMILY,
            "launchType": "FARGATE",
            "networkConfiguration": public_network(),
            "count": 1,
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: a launch into a cluster that can take it reports no failure, got {placed}"
    );
    let tasks = list(&placed, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the placed task back, got {placed}"));
    string(task, "taskArn", case)
}

/// One task of `cluster`, as `DescribeTasks` reports it.
async fn describe_task(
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

/// RULE, the other half: an alarm whose PUBLISHED count keeps standing on the breaching side of
/// its comparison reports `ALARM` and never `OK`, and its history records no move into `OK` — so
/// the recovery above is the data's doing and not the alarm's age.
#[tokio::test]
async fn an_insights_count_alarm_whose_published_count_keeps_breaching_never_reports_ok() {
    let router = emulator_with_cloudwatch_and_logs();
    let row = &IDLE;
    let case = row.case;

    given_cluster(&router, row).await;
    put_alarm(&router, row).await;
    // A service the scheduler holds at no tasks: its records exist, so the collection publishes
    // its count as the nothing it is — under the one task this alarm's comparison breaches below.
    given_service(&router, row).await;
    converged(&router, row).await;

    // The series really carries that count, so what keeps the alarm where it is is the published
    // data rather than an absent series.
    let points = poll_until(
        case,
        "the running task count of an idle service to be published",
        || async { json!(datapoints(&router, row).await) },
        |points| {
            points
                .as_array()
                .is_some_and(|points| !points.is_empty())
        },
    )
    .await;
    for point in points.as_array().into_iter().flatten() {
        let value = point[row.statistic].as_f64();
        assert!(
            value.is_some_and(|value| row.breaches(value)),
            "case {case:?}: every published {} of an idle service breaches {} {}, got {point}",
            row.metric,
            row.comparison,
            row.threshold
        );
    }

    settled_in(&router, row, ALARM_STATE).await;
    // And it STAYS there: looked at again and again over a window covering the span this alarm
    // needs to reach a verdict about a count just published, twice over, so a move into `OK`
    // that the data could have caused would have been reported inside it.
    let quiet_looks = (u128::from(QUIET_VERDICT_SPANS) * verdict_span(row).as_millis())
        .div_ceil(QUIET_POLL.as_millis().max(1));
    for _ in 0..quiet_looks {
        tokio::time::sleep(QUIET_POLL).await;
        let reported = described(&router, row).await;
        assert_ne!(
            reported["StateValue"],
            json!(OK_STATE),
            "case {case:?}: an alarm whose published {} keeps breaching must never report \
             {OK_STATE}, got {reported}",
            row.metric
        );
    }
    let history = state_updates(&router, row).await;
    assert!(
        !history
            .iter()
            .any(|item| records_move_into(item, OK_STATE)),
        "case {case:?}: no {STATE_UPDATE} item may record a move into {OK_STATE}, got {history:?}"
    );
}
