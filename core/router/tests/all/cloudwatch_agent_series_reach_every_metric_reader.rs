// SPDX-License-Identifier: CC0-1.0

//! The series a guest's CLOUDWATCH AGENT published, read back through EVERY metric reader of the
//! account, on the whole assembled emulator a client talks to.
//!
//! RULE under test: the Run Command invocation that configures and starts the agent in a guest
//! reaches a TERMINAL status — reporting the exit code of the script and what it wrote — and
//! each series that script's configuration declares is then one of the account's own metrics, so
//! every reader of the account's metrics answers from the same observations: `ListMetrics`
//! discovers it, and `GetMetricStatistics` and `GetMetricData` report the same figure over the
//! same window. A measurement the configuration never declared is reported by none of them.
//!
//! That is the composition a client monitoring a machine from inside it depends on: it sends one
//! command, reads the command's result to know the agent is running, and then reads the metric
//! through whichever reader it uses. An invocation that never leaves `Pending` or a series only
//! one reader can see leaves it unable to tell a non-publishing metric from a non-running agent.
//!
//! This suite drives the ASSEMBLED router — every service mounted on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour is derived across four of those
//! services: the role and instance profile through IAM, the machine through Amazon EC2, the
//! install and configure through Systems Manager's Run Command, and the readers through Amazon
//! CloudWatch. Nothing reaches into a state struct, and the agent's own work happens inside the
//! guest as the script's own commands. It shares the front-door helpers of
//!
//! [`super::cloudwatch_agent_publishes_its_configured_guest_series`] rather than keeping a
//! second copy of them.
//!
//! The rows span what the rule generalises over: the KIND of series the agent publishes — a
//! gauge it computes from the machine's memory, a gauge it computes from the machine's root
//! filesystem, and a counter its StatsD listener received from a program in the guest — each
//! read by each of the three readers, beside a measurement of each kind that no configuration
//! declared.
//!
//! Nothing here waits a fixed time: every span crossed — Amazon EC2's move to `running`, the
//! node's registration, the invocation's move off `Pending` and the arrival of a datapoint — is
//! a stored due instant, so a case LOOKS AGAIN until the condition holds or the shared
//! helpers' generous deadline passes, and no assertion is made about elapsed time. The agent is
//! STOPPED before the readers are compared, so the series they are compared over is one no
//! further collection is being added to.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_agent_publishes_its_configured_guest_series::{
    cloudwatch_ok, create_profile, ec2_ok, image_id, marker, now_secs, ran_in_guest, series,
    when_managed, when_published, written, AGENT_CONTROL, AGENT_PACKAGE, BOOT_STACK_SIZE,
    PERIOD_SECONDS, SUCCESS_STATUS,
};
use crate::query_wire::element;

/// The namespace this suite's configuration publishes under.
const NAMESPACE: &str = "Dcwreader/Agent";

/// The dimension the configuration appends to every series it publishes, whose value is the
/// machine the agent runs on.
const INSTANCE_DIMENSION: &str = "InstanceId";

/// How often the agent takes its measurements, in seconds — short, so a case reads a collection
/// the agent took rather than waiting out a minute of wall clock.
const COLLECTION_INTERVAL: u64 = 1;

/// Where the root filesystem is mounted, which is the resource the `disk` section names.
const ROOT_MOUNT: &str = "/";

/// Where the agent's configuration lives, which the documented procedure creates before writing
/// one.
const AGENT_PACKAGE_ETC: &str = "/opt/aws/amazon-cloudwatch-agent/etc";

/// The port the configuration's `statsd` section opens its listener on.
const STATSD_PORT: u16 = 8125;

/// The statistic every reader below asks for, so the two that take one ask for the same.
const STATISTIC: &str = "Maximum";

/// The id the `GetMetricData` query below ties its result to ("the valid characters are letters,
/// numbers, and underscore. The first character must be a lowercase letter",
/// `MetricDataQuery$Id`).
const QUERY_ID: &str = "m1";

/// The instance type the machine is launched as, which is what decides how much memory it has.
const INSTANCE_TYPE: &str = "t3.micro";

/// The measurement the `mem` section declares and the series it is published as, written without
/// its section's prefix — which is how the agent's configuration reference writes a measurement.
const MEM_MEASUREMENT: &str = "used_percent";

/// See [`MEM_MEASUREMENT`].
const MEM_SERIES: &str = "mem_used_percent";

/// The measurement the `disk` section declares and the series it is published as.
const DISK_MEASUREMENT: &str = "used_percent";

/// See [`DISK_MEASUREMENT`].
const DISK_SERIES: &str = "disk_used_percent";

/// The StatsD metric a program of the guest sends a value for, and the value it sends.
const STATSD_SERIES: &str = "checkouts_completed";

/// See [`STATSD_SERIES`].
const STATSD_VALUE: f64 = 17.0;

/// The markers the script writes what the guest reports under.
const RPM_MARKER: &str = "READER-RPM";

/// See [`RPM_MARKER`].
const UNIT_MARKER: &str = "READER-UNIT";

/// See [`RPM_MARKER`].
const SENT_MARKER: &str = "READER-SENT";

/// See [`RPM_MARKER`].
const STOPPED_MARKER: &str = "READER-STOPPED";

/// What the init system's control program reports for a unit that is no longer running, which is
/// what the agent's unit reports once its own control program has stopped it.
const INACTIVE_UNIT: &str = "inactive";

/// Every member of `com.amazonaws.ssm#GetCommandInvocationResult` that says what a script
/// actually DID, which the issue's stuck invocation reported empty
/// (`smithy_query(query="operation",operation="GetCommandInvocation")`).
const EXECUTION_MEMBERS: &[&str] = &[
    "ExecutionStartDateTime",
    "ExecutionElapsedTime",
    "ExecutionEndDateTime",
];

/// One series the rule covers: whether the configuration declares it, and the name it is read
/// back by.
struct SeriesCase {
    /// The case, named in every assertion.
    case: &'static str,
    /// The metric name every reader asks for.
    metric: &'static str,
    /// What the agent must report for it, for a series the configuration declares.
    expected: Option<f64>,
}

/// The rows: one series of each kind the agent publishes, and one of each kind it was never
/// asked to.
const ROWS: &[SeriesCase] = &[
    SeriesCase {
        case: "the memory measurement the configuration declares",
        metric: MEM_SERIES,
        // A share of the machine's memory, which is a reading of the machine rather than a
        // figure stated here, so only the series' presence is pinned by a value.
        expected: None,
    },
    SeriesCase {
        case: "the filesystem measurement the configuration declares",
        metric: DISK_SERIES,
        expected: None,
    },
    SeriesCase {
        case: "the StatsD value the listener received",
        metric: STATSD_SERIES,
        expected: Some(STATSD_VALUE),
    },
];

/// The series no configuration declared, which must therefore reach no reader: one measurement
/// of each declared section, so neither section is published wholesale, and a StatsD metric no
/// datagram named.
const UNDECLARED: &[(&str, &str)] = &[
    (
        "a memory measurement the configuration never declared",
        "mem_total",
    ),
    (
        "a filesystem measurement the configuration never declared",
        "disk_free",
    ),
    (
        "a StatsD metric no datagram named",
        "checkouts_abandoned",
    ),
];

/// The configuration document a client writes for the agent: the namespace, the one dimension it
/// appends, the one `mem` and one `disk` measurement it declares, and its StatsD input.
fn agent_document() -> String {
    format!(
        "{{\n\
         \x20 \"agent\": {{\"metrics_collection_interval\": {COLLECTION_INTERVAL}}},\n\
         \x20 \"metrics\": {{\n\
         \x20   \"namespace\": \"{NAMESPACE}\",\n\
         \x20   \"append_dimensions\": {{\"{INSTANCE_DIMENSION}\": \"${{aws:InstanceId}}\"}},\n\
         \x20   \"metrics_collected\": {{\n\
         \x20     \"mem\": {{\"measurement\": [\"{MEM_MEASUREMENT}\"]}},\n\
         \x20     \"disk\": {{\"resources\": [\"{ROOT_MOUNT}\"], \
         \"measurement\": [\"{DISK_MEASUREMENT}\"]}},\n\
         \x20     \"statsd\": {{\"service_address\": \":{STATSD_PORT}\", \
         \"metrics_collection_interval\": {COLLECTION_INTERVAL}}}\n\
         \x20   }}\n\
         \x20 }}\n\
         }}"
    )
}

/// The ONE script this suite sends: it installs the agent, hands it the configuration, starts it,
/// reports what the guest holds and then sends a StatsD value to the listener that configuration
/// opened — the whole in-guest half of the composition, in one invocation.
fn install_script() -> Vec<String> {
    vec![
        "set -e".to_string(),
        format!("dnf install -y {AGENT_PACKAGE}"),
        format!("mkdir -p {AGENT_PACKAGE_ETC}"),
        format!("cat > /tmp/cwagent.json <<'EOF'\n{}\nEOF", agent_document()),
        format!("{AGENT_CONTROL} -a fetch-config -m ec2 -s -c file:/tmp/cwagent.json"),
        format!("echo \"{RPM_MARKER} $(rpm -q {AGENT_PACKAGE})\""),
        format!("echo \"{UNIT_MARKER} $(systemctl is-active {AGENT_PACKAGE} || true)\""),
        format!(
            "printf '%s\\n' '{STATSD_SERIES}:{STATSD_VALUE}|c' > /dev/udp/127.0.0.1/{STATSD_PORT}"
        ),
        format!("echo \"{SENT_MARKER} {STATSD_VALUE}\""),
    ]
}

/// The script that STOPS the agent, so the series the readers are then compared over is one no
/// further collection is being added to.
fn stop_script() -> Vec<String> {
    vec![
        "set -e".to_string(),
        format!("{AGENT_CONTROL} -a stop -m ec2"),
        format!("echo \"{STOPPED_MARKER} $(systemctl is-active {AGENT_PACKAGE} || true)\""),
    ]
}

/// Launch one instance running as `profile`, as the instance id Amazon EC2 answered with.
fn launch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    image: &str,
    profile: &str,
) -> String {
    let launched = ec2_ok(
        router,
        runtime,
        case,
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", INSTANCE_TYPE),
            ("IamInstanceProfile.Name", profile),
        ],
    );
    element(&launched, "instanceId")
}

/// What `GetMetricData` reports for one series over a window the whole suite falls in: the
/// values it answered, beside how many timestamps it answered with — "the number of values always
/// matches the number of timestamps" (`MetricDataResult$Values`).
#[derive(Debug, Default)]
struct DataResult {
    values: Vec<f64>,
    timestamps: usize,
}

impl DataResult {
    /// The largest value the read answered with, for a result that answered any.
    fn maximum(&self) -> Option<f64> {
        self.values
            .iter()
            .copied()
            .fold(None, |held: Option<f64>, value| {
                Some(held.map_or(value, |held| held.max(value)))
            })
    }
}

/// Read one series through `GetMetricData`, over the same window and at the same period and
/// statistic as [`series`] reads it with `GetMetricStatistics`.
fn metric_data(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    metric: &str,
    instance_id: &str,
) -> DataResult {
    let now = now_secs();
    let answered = cloudwatch_ok(
        router,
        runtime,
        case,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": QUERY_ID,
                "MetricStat": {
                    "Metric": {
                        "Namespace": NAMESPACE,
                        "MetricName": metric,
                        "Dimensions": [
                            {"Name": INSTANCE_DIMENSION, "Value": instance_id},
                        ],
                    },
                    "Period": PERIOD_SECONDS,
                    "Stat": STATISTIC,
                },
                "ReturnData": true,
            }],
            // The same window the statistics read asks for: an hour back and a minute on, so
            // every datapoint taken by now is inside it whatever minute it was taken in.
            "StartTime": now - 3_600.0,
            "EndTime": now + 60.0,
        }),
    );
    let results = answered["MetricDataResults"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        results.len(),
        1,
        "case {case:?}: one query must be answered by one result, got {answered}"
    );
    let result = &results[0];
    assert_eq!(
        result["Id"].as_str(),
        Some(QUERY_ID),
        "case {case:?}: the result must be tied to the query's own id, got {result}"
    );
    DataResult {
        values: result["Values"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_f64)
                    .collect()
            })
            .unwrap_or_default(),
        timestamps: result["Timestamps"].as_array().map_or(0, Vec::len),
    }
}

/// The series `ListMetrics` discovers in [`NAMESPACE`] for `instance_id`, as their metric names.
fn listed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) -> Vec<String> {
    let answered = cloudwatch_ok(
        router,
        runtime,
        case,
        "ListMetrics",
        &json!({ "Namespace": NAMESPACE }),
    );
    assert!(
        answered["NextToken"].as_str().is_none(),
        "case {case:?}: this namespace holds one page of series, got {answered}"
    );
    answered["Metrics"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|metric| dimensioned_on(metric, instance_id))
        .filter_map(|metric| {
            metric["MetricName"]
                .as_str()
                .map(std::string::ToString::to_string)
        })
        .collect()
}

/// Whether one listed metric carries the appended dimension naming `instance_id`.
fn dimensioned_on(metric: &Value, instance_id: &str) -> bool {
    metric["Dimensions"]
        .as_array()
        .is_some_and(|dimensions| {
            dimensions.iter().any(|dimension| {
                dimension["Name"].as_str() == Some(INSTANCE_DIMENSION)
                    && dimension["Value"].as_str() == Some(instance_id)
            })
        })
}

/// How far two readings of ONE stored datapoint may differ: they are the same number, so only
/// the float arithmetic of folding periods is allowed for.
const TOLERANCE: f64 = 1e-9;

#[test]
fn every_metric_reader_answers_from_the_series_a_guests_agent_published() {
    std::thread::Builder::new()
        .name("cloudwatch-agent-readers".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            // Signatures are not what this suite is about; the router still reads the SigV4
            // credential scope, which is where each call's Region comes from.
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            let case = "the agent a Run Command invocation configured";
            create_profile(&router, &runtime, "cwreader-node", "cwreader-node-role");
            let image = image_id(&router, &runtime);
            let node = launch(&router, &runtime, case, &image, "cwreader-node");
            when_managed(&router, &runtime, case, &node);

            // The invocation that configures and feeds the agent reaches a TERMINAL status, and
            // reports the exit code of the script and what it wrote — which is what lets a client
            // know the agent is running before it reads a metric at all.
            let report = ran_in_guest(&router, &runtime, case, &node, &install_script());
            assert_eq!(
                report["Status"].as_str(),
                Some(SUCCESS_STATUS),
                "case {case:?}: the install and configure script must succeed, got {report}"
            );
            assert_eq!(
                report["ResponseCode"].as_i64(),
                Some(0),
                "case {case:?}: a script that ran to success reports its own exit code, got \
                 {report}"
            );
            for member in EXECUTION_MEMBERS {
                let reported = report[*member].as_str().unwrap_or_default();
                assert!(
                    !reported.is_empty(),
                    "case {case:?}: a finished invocation reports {member}, got {reported:?} in \
                     {report}"
                );
            }
            let output = written(&report);
            assert!(
                !output.is_empty(),
                "case {case:?}: a finished invocation reports what the script wrote, got \
                 {output:?}"
            );
            let rpm = marker(&output, RPM_MARKER).unwrap_or_default();
            assert!(
                rpm.starts_with(&format!("{AGENT_PACKAGE}-")),
                "case {case:?}: the guest must report the installed agent package, got {rpm:?}; \
                 stdout was {output:?}"
            );
            assert_eq!(
                marker(&output, UNIT_MARKER).as_deref(),
                Some("active"),
                "case {case:?}: the agent's unit must be active once it is started, stdout was \
                 {output:?}"
            );
            assert_eq!(
                marker(&output, SENT_MARKER).as_deref(),
                Some(format!("{STATSD_VALUE}").as_str()),
                "case {case:?}: the guest must report the value it sent, stdout was {output:?}"
            );

            // Each declared series arrives; only then is the agent stopped, so what the readers
            // are compared over is a series no further collection is being added to.
            for row in ROWS {
                let held =
                    when_published(&router, &runtime, row.case, NAMESPACE, row.metric, &node);
                assert!(
                    !held.is_empty(),
                    "case {:?}: expected the declared series to be published, got {held:?}",
                    row.case
                );
            }
            let stopped = ran_in_guest(&router, &runtime, case, &node, &stop_script());
            assert_eq!(
                stopped["Status"].as_str(),
                Some(SUCCESS_STATUS),
                "case {case:?}: the stop script must succeed, got {stopped}"
            );
            assert_eq!(
                marker(&written(&stopped), STOPPED_MARKER).as_deref(),
                Some(INACTIVE_UNIT),
                "case {case:?}: the agent's unit must report itself no longer active once it is \
                 stopped, got {stopped}"
            );

            let discovered = listed(&router, &runtime, case, &node);
            for row in ROWS {
                let statistics =
                    series(&router, &runtime, row.case, NAMESPACE, row.metric, &node);
                let data = metric_data(&router, &runtime, row.case, row.metric, &node);
                let by_statistics = statistics.maximum.unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the statistics read must still answer the published series \
                         once the agent is stopped, got {statistics:?}",
                        row.case
                    )
                });
                let by_data = data.maximum().unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the data read must still answer the published series once the \
                         agent is stopped, got {data:?}",
                        row.case
                    )
                });
                assert!(
                    (by_statistics - by_data).abs() <= TOLERANCE,
                    "case {:?}: expected both readers to answer the same figure for \
                     {NAMESPACE}/{}, got {by_statistics} by statistics and {by_data} by data",
                    row.case,
                    row.metric
                );
                assert_eq!(
                    data.timestamps,
                    data.values.len(),
                    "case {:?}: a data result answers one timestamp per value, got {data:?}",
                    row.case
                );
                if let Some(expected) = row.expected {
                    assert!(
                        (by_data - expected).abs() <= TOLERANCE,
                        "case {:?}: expected the value the guest sent ({expected}), got {by_data}",
                        row.case
                    );
                }
                assert!(
                    discovered.iter().any(|name| name == row.metric),
                    "case {:?}: expected the listing to discover {}, got {discovered:?}",
                    row.case,
                    row.metric
                );
            }

            for (case, metric) in UNDECLARED {
                let statistics = series(&router, &runtime, case, NAMESPACE, metric, &node);
                assert!(
                    statistics.is_empty(),
                    "case {case:?}: a measurement no configuration declares must reach no \
                     statistics read, got {statistics:?}"
                );
                let data = metric_data(&router, &runtime, case, metric, &node);
                assert!(
                    data.values.is_empty(),
                    "case {case:?}: a measurement no configuration declares must reach no data \
                     read, got {data:?}"
                );
                assert!(
                    !discovered.iter().any(|name| name == metric),
                    "case {case:?}: a measurement no configuration declares must not be \
                     discovered, got {discovered:?}"
                );
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}
