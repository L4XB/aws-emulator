// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation-deployed metric-stream export pipeline is deployed, and then WORKS, in the
//! Region its caller addressed — whichever Region that is.
//!
//! The rule under test: **a stack is deployed in the Region the request that created it was
//! signed for, so every call a resource provider makes into the service owning one of its
//! resources is addressed at THAT Region's endpoint and signed for that same Region** — an AWS
//! client resolves its endpoint from its credential scope, so the two are one Region and never
//! two, and Amazon S3 answers a scope naming another Region than the endpoint it arrived at with
//! HTTP 400 `AuthorizationHeaderMalformed` ("The authorization header is malformed; the region
//! '<signed>' is wrong; expecting '<expected>'") instead of serving it. A provider that addressed
//! one fixed Region while signing for the stack's would fail its resource and roll the whole
//! stack back, which is what the reported deploys did outside the default Region.
//!
//! The consequence each row then asks for is the pipeline itself: the deployed
//! `AWS::CloudWatch::MetricStream` is a stream of the stack's own Region, `running` ("When you
//! use `PutMetricStream` to create a new metric stream, the stream is created in the `running`
//! state") with the filters the template declared, exporting the metric updates those filters
//! select through the `AWS::KinesisFirehose::DeliveryStream` its `FirehoseArn` names into the
//! bucket that stream's destination writes to; and a stack update rewriting `IncludeFilters`
//! updates the stream IN PLACE ("Creates or updates a metric stream … If you use it to update
//! an existing stream, the state of the stream is not changed"), so the namespace the first
//! filter left out is exported only from then on. Nothing is asked whether it is healthy: the
//! records are read where a client sees them, as objects of the bucket the stack created, off
//! Amazon S3's own `ListObjectsV2` / `GetObject` at the same Region's endpoint.
//!
//! Only a cross-service suite can ask this: the flow spans the five services `core/router/src`
//! mounts over ONE engine — CloudFormation to deploy and to update, IAM for the role the export
//! and the delivery are made under, CloudWatch for the stream and the publishes, Firehose for
//! the delivery stream and Amazon S3 for the objects. A crate-local test only ever sees one side
//! of each of those calls, and the defect was in the side one service makes on another.
//!
//! The rows differ along what the rule generalises over — the Region the caller addresses: the
//! emulator's default one (the control, which reaches the same endpoint whether or not the rule
//! holds), the Region of the reported deploys, and two Regions of other geographies. Each row
//! deploys into its OWN emulator and its own test, so no row's publishes are another's records.
//!
//! Nothing is waited out: each stack operation and each delivery is polled to the CONDITION it
//! is waiting for.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The XML readers and the SigV4 header builder this test crate writes ONCE
// (`tests/all/query_wire.rs`), plus its one awsQuery caller, which takes the Region to address
// and to sign for as an argument — which is exactly what these rows vary.
use crate::query_wire::{authorization, element, elements, outputs_of, query};

/// The Regions the rule is read over. The first is the emulator's default, and so the control.
const REGIONS: [&str; 4] = ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-2"];

/// CloudFormation's awsQuery version, from its model's service shape.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// CloudWatch's `X-Amz-Target` prefix, from its model's service shape
/// (`GraniteServiceVersion20100801`), and the signing name its credential scope carries
/// (`sigv4Name: monitoring`).
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The `State` a created metric stream is in ("The possible values are `running` and
/// `stopped`", `GetMetricStreamOutput$State`).
const RUNNING: &str = "running";

/// The `StackStatus` the deploy and the update settle at.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The one-minute period an exported record covers ("a period can be as short as one minute (60
/// seconds) and must be a multiple of 60", `MetricStat$Period`), which is the span one record
/// summarises and so the bucket a phase's publishes fall in.
const PERIOD_SECS: f64 = 60.0;

/// The unit every datapoint below is published with, and so the one its record reports.
const UNIT: &str = "Count";

/// The key prefix every destination below declares, so the records are read from where the
/// declaration puts them.
const PREFIX: &str = "metric-stream/";

/// How often a stack operation and a destination are asked whether they have settled or
/// received, and how long either is asked for before the row fails.
///
/// Both deadlines are WALL-CLOCK bounds on a poll loop rather than waits: what is waited for is
/// the CONDITION, and the bounds are generous so a loaded host is merely slower rather than
/// failing a row the clock would have served.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);

/// The trust policy each row's role carries: Firehose assumes the role its destination names,
/// and a metric stream exports under the role it is configured with.
const TRUST_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"#,
    r#"["firehose.amazonaws.com","streams.metrics.cloudwatch.amazonaws.com"]},"#,
    r#""Action":"sts:AssumeRole"}]}"#
);

/// The role's permissions: the record write the metric stream makes on the delivery stream
/// ("This IAM role must include the following permissions: firehose:PutRecord
/// firehose:PutRecordBatch" — `PutMetricStreamInput$RoleArn`) and the object write the delivery
/// itself makes on the bucket.
const ROLE_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"#,
    r#"["firehose:PutRecord","firehose:PutRecordBatch","s3:PutObject"],"Resource":"*"}]}"#
);

/// The namespace every row's first filter selects, and the one it leaves out until the update
/// adds it.
const SELECTED_NAMESPACE: &str = "Custom/Orders";
const UNLISTED_NAMESPACE: &str = "Custom/Fleet";

/// The metric each of those namespaces carries.
const SELECTED_METRIC: &str = "Placed";
const UNLISTED_METRIC: &str = "Trips";

/// One `(namespace, metric name)` pair, as a record reports it.
type Metric = (&'static str, &'static str);

/// Everything a row publishes, with the value it carries before the update and after it.
const PUBLISHED: [(Metric, f64, f64); 2] = [
    ((SELECTED_NAMESPACE, SELECTED_METRIC), 7.0, 11.0),
    ((UNLISTED_NAMESPACE, UNLISTED_METRIC), 3.0, 5.0),
];

/// Which side of the filter update a publish and its records belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Before,
    After,
}

impl Phase {
    /// How the phase is named in a failure.
    fn named(self) -> &'static str {
        match self {
            Self::Before => "before the filter update",
            Self::After => "after the filter update",
        }
    }

    /// The pairs this phase's filter selects.
    fn selected(self) -> Vec<Metric> {
        match self {
            Self::Before => vec![(SELECTED_NAMESPACE, SELECTED_METRIC)],
            Self::After => vec![
                (SELECTED_NAMESPACE, SELECTED_METRIC),
                (UNLISTED_NAMESPACE, UNLISTED_METRIC),
            ],
        }
    }

    /// The `IncludeFilters` the template declares in this phase.
    fn filters(self) -> Value {
        match self {
            Self::Before => json!([{"Namespace": SELECTED_NAMESPACE}]),
            Self::After => {
                json!([{"Namespace": SELECTED_NAMESPACE}, {"Namespace": UNLISTED_NAMESPACE}])
            }
        }
    }

    /// The filters a read must echo once this phase's template is deployed, in the spelling
    /// [`filters_of`] reads them in.
    fn echoed(self) -> Vec<(String, Vec<String>)> {
        self.selected()
            .iter()
            .map(|(namespace, _)| ((*namespace).to_string(), Vec::new()))
            .collect()
    }
}

/// The names one row's template declares, each derived from the Region it deploys in so a
/// failure names the row that produced it.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    delivery_stream: String,
    metric_stream: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("ms-pipeline-{region}"),
            bucket: format!("ms-pipeline-{region}-metrics"),
            role: format!("ms-pipeline-{region}-role"),
            delivery_stream: format!("ms-pipeline-{region}-firehose"),
            metric_stream: format!("ms-pipeline-{region}-stream"),
        }
    }
}

/// The template a row deploys, with `filters` as the metric stream's `IncludeFilters`.
///
/// Everything outside that one declaration is identical between a row's two templates, so its
/// update asks for exactly the filter change and nothing else.
fn template(names: &Names, filters: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a metric-stream export pipeline deployed in the caller's own Region",
        "Resources": {
            "DeliveryRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    "AssumeRolePolicyDocument": TRUST_POLICY,
                    "Policies": [{"PolicyName": "export", "PolicyDocument": ROLE_POLICY}],
                },
            },
            "MetricsBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": names.bucket},
            },
            "MetricsStream": {
                "Type": "AWS::KinesisFirehose::DeliveryStream",
                "Properties": {
                    "DeliveryStreamName": names.delivery_stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": {
                        "BucketARN": {"Fn::GetAtt": ["MetricsBucket", "Arn"]},
                        "RoleARN": {"Fn::GetAtt": ["DeliveryRole", "Arn"]},
                        "Prefix": PREFIX,
                        "CompressionFormat": "UNCOMPRESSED",
                        // The SHORTEST interval the hint admits
                        // (`BufferingHints$IntervalInSeconds`, published range 0 to 900):
                        // "buffer incoming data for the specified period of time, in seconds,
                        // before delivering it to the destination" is the wait a delivery is
                        // held for, and a row asserts what the destination HOLDS rather than
                        // waiting out an interval a consumer might configure instead.
                        "BufferingHints": {"SizeInMBs": 1, "IntervalInSeconds": 0},
                    },
                },
            },
            "MetricStream": {
                "Type": "AWS::CloudWatch::MetricStream",
                "Properties": {
                    "Name": names.metric_stream,
                    "FirehoseArn": {"Fn::GetAtt": ["MetricsStream", "Arn"]},
                    "RoleArn": {"Fn::GetAtt": ["DeliveryRole", "Arn"]},
                    "OutputFormat": "json",
                    "IncludeFilters": filters,
                },
            },
        },
        "Outputs": {
            "StreamName": {"Value": {"Ref": "MetricStream"}},
            "BucketName": {"Value": {"Ref": "MetricsBucket"}},
        },
    })
    .to_string()
}

/// The emulator one row drives: the five services the flow spans, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's concern, not any of these services'.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One request to the service `signing_name` serves in `region`, addressed at that Region's own
/// endpoint and signed for that same Region — the pair an AWS client always sends.
async fn send(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization(signing_name, region));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.body().to_vec())
}

/// One CloudWatch operation over its awsJson1_0 wire, as its answer.
async fn cloudwatch(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let target = format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}");
    let (status, answered) = send(
        router,
        region,
        CLOUDWATCH_SIGNING_NAME,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &target),
        ],
        request.to_string().into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "case {region:?}: expected HTTP 200 from {operation}, got {status} with {text}"
    );
    if text.trim().is_empty() {
        return Value::Null;
    }
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!("case {region:?}: {operation} must answer JSON, got {text}: {error}")
    })
}

/// The `DescribeStacks` body of the row's stack.
async fn describe_stack(router: &MultiServiceRouter, region: &str, names: &Names) -> String {
    let (status, body) = query(
        router,
        "cloudformation",
        region,
        CLOUDFORMATION_VERSION,
        "DescribeStacks",
        &[("StackName", &names.stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
    );
    body
}

/// Every reason the row's stack events carry, which is where a refused resource says what
/// refused it — read only to NAME the failure when a stack did not settle where it had to.
async fn failure_reasons(router: &MultiServiceRouter, region: &str, names: &Names) -> Vec<String> {
    let (_, body) = query(
        router,
        "cloudformation",
        region,
        CLOUDFORMATION_VERSION,
        "DescribeStackEvents",
        &[("StackName", &names.stack)],
    )
    .await;
    elements(&body, "ResourceStatusReason")
}

/// Create or update the row's stack with the phase's filter, and answer the `DescribeStacks`
/// body of the first SETTLED observation of it — the observation a client acts on.
async fn deploy(
    router: &MultiServiceRouter,
    region: &str,
    names: &Names,
    action: &str,
    filters: &Value,
) -> String {
    let (status, body) = query(
        router,
        "cloudformation",
        region,
        CLOUDFORMATION_VERSION,
        action,
        &[
            ("StackName", &names.stack),
            ("TemplateBody", &template(names, filters)),
            // The template declares the IAM role the export and the delivery are made under, by
            // name, so the request acknowledges its named IAM resources.
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = describe_stack(router, region, names).await;
        let stack_status = element(&described, "StackStatus");
        if stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {region:?}: the {action} must settle, it is still {stack_status} with body \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert the row's stack settled at `expected`, naming the resource reasons when it did not:
/// a provider that addressed another Region than it signed for fails its resource with the
/// refusal it was answered, and that sentence is what a client is left holding.
async fn assert_settled_at(
    router: &MultiServiceRouter,
    region: &str,
    names: &Names,
    described: &str,
    expected: &str,
) {
    let stack_status = element(described, "StackStatus");
    if stack_status == expected {
        return;
    }
    let reasons = failure_reasons(router, region, names).await;
    panic!(
        "case {region:?}: the pipeline's stack must be {expected} in the Region it was deployed \
         in, got {stack_status} with resource reasons {reasons:?}"
    );
}

/// Every key the row's bucket holds, read through `ListObjectsV2` at the same Region's endpoint.
///
/// The listing is read in one page and each key is used in a request path as written: a row
/// delivers a handful of objects, and a delivered object's key is the destination's prefix plus
/// the automatic time segments plus the object's own name, which carry nothing a path has to
/// escape.
async fn keys(router: &MultiServiceRouter, region: &str, names: &Names) -> Vec<String> {
    let bucket = &names.bucket;
    let (status, body) = send(
        router,
        region,
        "s3",
        "GET",
        &format!("/{bucket}?list-type=2"),
        &[],
        Vec::new(),
    )
    .await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "case {region:?}: expected HTTP 200 from ListObjectsV2 on {bucket}, got {status} with \
         {text}"
    );
    let mut found = elements(&text, "Key");
    found.sort();
    found
}

/// Every record the row's bucket holds: a delivered object is the records of one buffer
/// concatenated, each record one JSON document on its own line.
async fn delivered(router: &MultiServiceRouter, region: &str, names: &Names) -> Vec<Value> {
    let bucket = &names.bucket;
    let mut records = Vec::new();
    for key in keys(router, region, names).await {
        assert!(
            key.starts_with(PREFIX),
            "case {region:?}: a delivered object must be written under {PREFIX:?}, got {key:?}"
        );
        let (status, body) = send(
            router,
            region,
            "s3",
            "GET",
            &format!("/{bucket}/{key}"),
            &[],
            Vec::new(),
        )
        .await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "case {region:?}: expected HTTP 200 from GetObject for {key:?}, got {status} with \
             {text}"
        );
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let record: Value = serde_json::from_str(line).unwrap_or_else(|error| {
                panic!(
                    "case {region:?}: every line of {key:?} must be a JSON record, got {line:?}: \
                     {error}"
                )
            });
            records.push(record);
        }
    }
    records
}

/// The records of ONE phase — the ones stamped with the instant that phase's period opens at —
/// once at least `want` of them have arrived, or a failure naming the row and the phase.
async fn delivered_in(
    router: &MultiServiceRouter,
    region: &str,
    names: &Names,
    phase: Phase,
    period: f64,
    want: usize,
) -> Vec<Value> {
    let stamped = (period * 1_000.0) as i64;
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let records = delivered(router, region, names).await;
        let of_phase: Vec<Value> = records
            .iter()
            .filter(|record| record.get("timestamp").and_then(Value::as_i64) == Some(stamped))
            .cloned()
            .collect();
        if of_phase.len() >= want {
            return of_phase;
        }
        assert!(
            Instant::now() < deadline,
            "case {region:?}: expected at least {want} record(s) stamped {stamped} ({}) in {}, \
             got {of_phase:?} of {records:?}",
            phase.named(),
            names.bucket
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A string member of a record.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `(namespace, metric_name)` a record reports.
fn metric_of(record: &Value) -> (String, String) {
    (text(record, "namespace"), text(record, "metric_name"))
}

/// One statistic of a record's `value` object.
fn statistic(record: &Value, name: &str) -> Option<f64> {
    record.get("value")?.get(name)?.as_f64()
}

/// The pairs a set of records reports.
fn pairs_of(records: &[Value]) -> BTreeSet<(String, String)> {
    records.iter().map(metric_of).collect()
}

/// The pairs a phase expects, as the same set.
fn expected_pairs(selected: &[Metric]) -> BTreeSet<(String, String)> {
    selected
        .iter()
        .map(|(namespace, metric_name)| ((*namespace).to_string(), (*metric_name).to_string()))
        .collect()
}

/// The filters a `GetMetricStream` answer reports under `member`, as `(namespace, metric names)`
/// in the order reported: a filter narrowed to no metric name is the whole namespace ("If you
/// omit this parameter, all metrics in the namespace are included or excluded",
/// `MetricStreamFilter$MetricNames`).
fn filters_of(answer: &Value, member: &str) -> Vec<(String, Vec<String>)> {
    answer
        .get(member)
        .and_then(Value::as_array)
        .map(|filters| {
            filters
                .iter()
                .map(|filter| {
                    let names = filter
                        .get("MetricNames")
                        .and_then(Value::as_array)
                        .map(|names| {
                            names
                                .iter()
                                .filter_map(|name| name.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    (text(filter, "Namespace"), names)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The Region an ARN names: its fourth colon-separated field
/// (`arn:aws:cloudwatch:<Region>:<account>:metric-stream/<name>`).
fn arn_region(arn: &str) -> String {
    arn.split(':').nth(3).unwrap_or_default().to_string()
}

/// The instant the period `back` periods before the current one opens at, as the epoch seconds
/// the awsJson protocols carry a timestamp as.
///
/// Read ONCE per phase and every expectation built from it, so a period boundary the clock
/// crosses while a row waits for a delivery cannot move what a record is expected to be stamped
/// with.
fn period_start(back: f64) -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    (now / PERIOD_SECS).floor() * PERIOD_SECS - back * PERIOD_SECS
}

/// Read the deployed stream and assert what the phase's declaration makes of it: it is a stream
/// of the Region the stack was deployed in, `running`, carrying exactly the filters the template
/// declared.
async fn assert_stream(
    router: &MultiServiceRouter,
    region: &str,
    names: &Names,
    phase: Phase,
) -> Value {
    let answer = cloudwatch(
        router,
        region,
        "GetMetricStream",
        &json!({"Name": names.metric_stream}),
    )
    .await;
    assert_eq!(
        text(&answer, "Name"),
        names.metric_stream,
        "case {region:?}: {} the read must answer the deployed stream, got {answer:?}",
        phase.named()
    );
    assert_eq!(
        text(&answer, "State"),
        RUNNING,
        "case {region:?}: {} the deployed stream must be {RUNNING}, got {answer:?}",
        phase.named()
    );
    assert_eq!(
        filters_of(&answer, "IncludeFilters"),
        phase.echoed(),
        "case {region:?}: {} the stream must report the filters its declaration states, got \
         {answer:?}",
        phase.named()
    );
    assert!(
        filters_of(&answer, "ExcludeFilters").is_empty(),
        "case {region:?}: {} a stream declaring only IncludeFilters has no ExcludeFilters, got \
         {answer:?}",
        phase.named()
    );
    // Both regional addresses the stream reports belong to the Region the stack was deployed
    // in: the stream's own, and the delivery stream it exports through.
    for member in ["Arn", "FirehoseArn"] {
        let arn = text(&answer, member);
        assert_eq!(
            arn_region(&arn),
            region,
            "case {region:?}: {} {member} must name the Region the pipeline was deployed in, got \
             {arn:?}",
            phase.named()
        );
    }
    // An IAM role is global, so its ARN names no Region — only the role the stack created.
    let role_arn = text(&answer, "RoleArn");
    assert!(
        role_arn.ends_with(&format!("/{}", names.role)),
        "case {region:?}: {} the stream must name the role it exports under, got {role_arn:?}",
        phase.named()
    );
    answer
}

/// Publish one phase's datapoints and assert the destination then holds a record for exactly the
/// pairs that phase's filter selects, each reporting the Region the pipeline was deployed in.
///
/// The publishes the filter does NOT select are made FIRST: an export is pushed into the delivery
/// stream from the publish that owes it, and a buffer is delivered in arrival order, so a record
/// this phase must not export would be in the destination by the time the ones it must export
/// are — which is what makes the absence below an assertion rather than a race.
async fn assert_phase(
    router: &MultiServiceRouter,
    region: &str,
    names: &Names,
    phase: Phase,
    period: f64,
) {
    let stamp = period + PERIOD_SECS / 2.0;
    let selected = phase.selected();
    let mut order: Vec<&(Metric, f64, f64)> = PUBLISHED.iter().collect();
    order.sort_by_key(|(metric, _, _)| selected.contains(metric));
    for ((namespace, metric_name), before, after) in order {
        let value = match phase {
            Phase::Before => *before,
            Phase::After => *after,
        };
        cloudwatch(
            router,
            region,
            "PutMetricData",
            &json!({
                "Namespace": namespace,
                "MetricData": [{
                    "MetricName": metric_name,
                    "Value": value,
                    "Unit": UNIT,
                    "Timestamp": stamp,
                }],
            }),
        )
        .await;
    }

    let records = delivered_in(router, region, names, phase, period, selected.len()).await;
    let seen = pairs_of(&records);
    let expected = expected_pairs(&selected);
    assert_eq!(
        seen,
        expected,
        "case {region:?}: {} the stream exports exactly {expected:?}, got records for {seen:?} \
         in {records:?}",
        phase.named()
    );
    assert_eq!(
        records.len(),
        selected.len(),
        "case {region:?}: {} one selected metric of one period owes one record, got {records:?}",
        phase.named()
    );

    let account = engine::emulator_account_id();
    for ((namespace, metric_name), before, after) in PUBLISHED {
        if !selected.contains(&(namespace, metric_name)) {
            continue;
        }
        let value = match phase {
            Phase::Before => before,
            Phase::After => after,
        };
        let reported = (namespace.to_string(), metric_name.to_string());
        let record = records
            .iter()
            .find(|record| metric_of(record) == reported)
            .unwrap_or_else(|| {
                panic!(
                    "case {region:?}: {} the destination must hold a record for \
                     {namespace}/{metric_name}, got {records:?}",
                    phase.named()
                )
            });
        assert_eq!(
            text(record, "metric_stream_name"),
            names.metric_stream,
            "case {region:?}: {} the record of {namespace}/{metric_name} must name the deployed \
             stream, got {record:?}",
            phase.named()
        );
        assert_eq!(
            text(record, "region"),
            region,
            "case {region:?}: {} the record of {namespace}/{metric_name} must name the Region it \
             was published in, got {record:?}",
            phase.named()
        );
        assert_eq!(
            text(record, "account_id"),
            account,
            "case {region:?}: {} the record of {namespace}/{metric_name} must name this account, \
             got {record:?}",
            phase.named()
        );
        assert_eq!(
            text(record, "unit"),
            UNIT,
            "case {region:?}: {} the record of {namespace}/{metric_name} must report the unit it \
             was published with, got {record:?}",
            phase.named()
        );
        // "a metric stream always sends the `MAX`, `MIN`, `SUM`, and `SAMPLECOUNT` statistics
        // for each metric that is streamed" (`PutMetricStream`), over the one datapoint this
        // phase published for the pair.
        for (name, expected_value) in [("max", value), ("min", value), ("sum", value), ("count", 1.0)]
        {
            assert_eq!(
                statistic(record, name),
                Some(expected_value),
                "case {region:?}: {} the record of {namespace}/{metric_name} must report \
                 {name}={expected_value}, got {record:?}",
                phase.named()
            );
        }
    }
}

/// The whole rule, read in ONE Region: deploy the pipeline there, use it, rewrite its filter
/// through a stack update, and use it again.
async fn the_pipeline_deploys_and_exports_in(region: &str) {
    let names = Names::of(region);
    let router = emulator();

    // The pipeline, deployed exactly as a client deploys it — addressed at this Region's
    // endpoint and signed for this Region.
    let described = deploy(
        &router,
        region,
        &names,
        "CreateStack",
        &Phase::Before.filters(),
    )
    .await;
    assert_settled_at(&router, region, &names, &described, CREATE_COMPLETE).await;
    let outputs = outputs_of(&described);
    assert_eq!(
        outputs.get("StreamName").map(String::as_str),
        Some(names.metric_stream.as_str()),
        "case {region:?}: the stack must report the deployed metric stream, got {outputs:?}"
    );
    assert_eq!(
        outputs.get("BucketName").map(String::as_str),
        Some(names.bucket.as_str()),
        "case {region:?}: the stack must report the destination bucket it created, got {outputs:?}"
    );

    let created = assert_stream(&router, region, &names, Phase::Before).await;

    // Each phase publishes into its own one-minute period, so the records of one are told from
    // the other's by the instant they are stamped with rather than by their arrival.
    let (first, second) = (period_start(2.0), period_start(1.0));
    assert_phase(&router, region, &names, Phase::Before, first).await;

    // The filter, rewritten by a stack update: the stream is updated IN PLACE, so it keeps its
    // identity and its state while what it exports changes.
    let updated = deploy(
        &router,
        region,
        &names,
        "UpdateStack",
        &Phase::After.filters(),
    )
    .await;
    assert_settled_at(&router, region, &names, &updated, UPDATE_COMPLETE).await;

    let after = assert_stream(&router, region, &names, Phase::After).await;
    assert_eq!(
        text(&after, "Arn"),
        text(&created, "Arn"),
        "case {region:?}: the filter update must update the same stream, got {after:?} after \
         {created:?}"
    );
    let creation = created.get("CreationDate").and_then(Value::as_f64);
    assert_eq!(
        after.get("CreationDate").and_then(Value::as_f64),
        creation,
        "case {region:?}: the filter update must not re-create the stream, got {after:?} after \
         {created:?}"
    );
    let last_update = after.get("LastUpdateDate").and_then(Value::as_f64);
    let updated_after_creation = last_update
        .is_some_and(|updated_at| creation.is_some_and(|created_at| updated_at >= created_at));
    assert!(
        updated_after_creation,
        "case {region:?}: the updated stream must report when it was last updated, got {after:?}"
    );

    assert_phase(&router, region, &names, Phase::After, second).await;
}

#[tokio::test]
async fn a_metric_stream_pipeline_deploys_and_exports_in_the_default_region() {
    the_pipeline_deploys_and_exports_in(REGIONS[0]).await;
}

#[tokio::test]
async fn a_metric_stream_pipeline_deploys_and_exports_in_the_reported_region() {
    the_pipeline_deploys_and_exports_in(REGIONS[1]).await;
}

#[tokio::test]
async fn a_metric_stream_pipeline_deploys_and_exports_in_another_geographys_region() {
    the_pipeline_deploys_and_exports_in(REGIONS[2]).await;
}

#[tokio::test]
async fn a_metric_stream_pipeline_deploys_and_exports_on_the_other_side_of_the_world() {
    the_pipeline_deploys_and_exports_in(REGIONS[3]).await;
}
