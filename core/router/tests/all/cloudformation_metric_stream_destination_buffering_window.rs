// SPDX-License-Identifier: CC0-1.0

//! WHEN a metric-stream estate's destination holds its records and when it writes them: the
//! buffering the destination's own configuration declares is the wait those records get.
//!
//! The rule under test: **a delivery stream holds the records a running metric stream exports
//! into it until the buffering its destination declares comes due — "Firehose buffers incoming
//! data … before delivering it to the destination", up to `SizeInMBs` or for
//! `IntervalInSeconds`, "whichever condition is satisfied first" (`BufferingHints`) — so a
//! destination whose declared interval has not turned yet holds every record it has been handed
//! and is observably EMPTY, while the delivery stream's own ingestion counters already account
//! for them; once the interval turns the records are written, and once every stream delivering
//! into the destination is STOPPED the records the delivery stream had already accepted are the
//! last ones it ever writes — so a teardown that empties the destination reaches a lasting empty
//! state once that same interval has turned on them.**
//!
//! That last clause is the span a teardown is bounded by, and it is the destination's own: a stop
//! does not reach into the delivery stream's buffer, so the records handed over before it are
//! still written at the next turn of the interval the destination declares. A client that empties
//! the destination has to go on looking for that long, which is why the loop every row below runs
//! requires the destination to STAY empty past the interval its own template asked for rather
//! than merely to read empty once.
//!
//! Why a suite of its own: every sibling suite driving this pipeline declares the SHORTEST
//! interval the hint admits, so that what the destination holds can be asserted without waiting
//! (`crate::cloudformation_metric_stream_exports_to_s3`,
//! `crate::cloudformation_metric_stream_estate_is_drainable`). None of them asks what a
//! destination does while a LONGER declared interval is still running — which is what a client
//! that deploys an estate, publishes into it and then empties the destination before tearing the
//! stack down actually observes, and the span every such teardown is bounded by.
//!
//! Only a cross-service suite can ask this: the flow spans the five services `core/router/src/
//! lib.rs` mounts over ONE engine — CloudFormation to deploy the estate, Amazon S3 for the
//! destination bucket and its policy, IAM for the roles the export and the delivery are made
//! under, Firehose for the delivery stream and its own `AWS/Firehose` counters, and CloudWatch
//! for the streams, the publishes, the stop and the read of those counters.
//!
//! The rows differ along what the rule generalises over: the `IntervalInSeconds` the destination
//! declares (the shortest the hint admits, a couple of seconds, a minute, and the documented
//! default), both spellings of the Amazon S3 destination, compressed and uncompressed objects,
//! a declared key prefix and none, and which filter half the stream delivering into it carries.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The five-service router this flow spans, the one request sender and the CloudFormation wire are
// the sibling suite's (`crate::cloudformation_metric_stream_exports_to_s3`, which drives the same
// pipeline): one definition of each, so the suites cannot drift apart.
use crate::cloudformation_metric_stream_exports_to_s3::{
    cloudformation, emulator, send, CLOUDWATCH_SIGNING_NAME, CLOUDWATCH_TARGET_PREFIX,
};
use crate::query_wire::{element, elements, form_encode, outputs_of};

/// How often a deployment is asked whether it has settled, and how long any condition a row waits
/// for is waited for. Generous against every span these services choose: what a row waits for is
/// the CONDITION, re-read in a poll loop, so a loaded or slower host cannot fail a row the clock
/// would have served.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How often the `AWS/Firehose` counters are re-read while waiting for one: coarser than
/// [`POLL_INTERVAL`] because each read is a CloudWatch call, and a call of this service is itself a
/// metric update a running stream exports.
const METRIC_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// How long a destination is WATCHED while a negative observation is made of it — that it holds
/// its records, or that it stays empty. A negative observation has no condition to wait for, so it
/// is made repeatedly throughout the window rather than once at its end, and the window is far
/// shorter than the intervals the held rows declare (60 s and 300 s), so a slower host can only
/// strengthen it.
const WATCH_WINDOW: Duration = Duration::from_secs(3);

/// How many of its own declared intervals a destination must stay empty for before a teardown is
/// satisfied: the records the delivery stream accepted before the stop are written at the next
/// turn of that interval, so a window of one interval already covers them and this is generous
/// against a host that takes longer to get there.
const QUIET_INTERVALS: u32 = 3;

/// The one-minute period a published datapoint is aggregated in ("a period can be as short as one
/// minute (60 seconds) and must be a multiple of 60", `MetricStat$Period`).
const PERIOD_SECS: f64 = 60.0;

/// How many periods either side of now a counter is read over, so a read spans the period the
/// observation landed in whenever in that period the row runs.
const READ_PERIODS: f64 = 5.0;

/// The XML namespace an Amazon S3 request body carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The namespace, metric name and dimension of the series Firehose publishes about its own data
/// plane: what a put ACCEPTED, and what a delivery WROTE to the Amazon S3 destination.
const FIREHOSE_NAMESPACE: &str = "AWS/Firehose";
const DELIVERY_STREAM_DIMENSION: &str = "DeliveryStreamName";
const INCOMING_RECORDS: &str = "IncomingRecords";
const DELIVERY_TO_S3_RECORDS: &str = "DeliveryToS3.Records";

/// The namespace every row publishes into and whose metric every row's filter half admits, and a
/// second one an exclude half drops, so no row can pass by delivering nothing at all.
const STREAMED_NAMESPACE: &str = "Custom/Mstrx/Window";
const STREAMED_METRIC: &str = "Deliveries";
const DROPPED_NAMESPACE: &str = "Custom/Mstrx/Window/Noise";

/// What every row publishes before it looks at its destination: `(namespace, metric name, values)`.
const PUBLISHED: &[(&str, &str, &[f64])] = &[
    (STREAMED_NAMESPACE, STREAMED_METRIC, &[3.0, 5.0, 11.0]),
    (DROPPED_NAMESPACE, "Chatter", &[7.0]),
];

/// One row: the estate one `CreateStack` deploys, and the buffering its destination declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    bucket: &'static str,
    firehose: &'static str,
    stream: &'static str,
    /// `BufferingHints$IntervalInSeconds` the destination declares.
    interval: u32,
    /// The member the delivery stream declares its Amazon S3 destination under.
    destination_member: &'static str,
    /// `CompressionFormat` the destination declares.
    compression: &'static str,
    /// The key prefix the destination writes under, where it declares one.
    prefix: Option<&'static str>,
    /// The filter half the stream declares — `(member, value)` — or `None` for a stream declaring
    /// neither, which streams every namespace of the account.
    filters: Option<fn() -> (&'static str, Value)>,
}

/// The estates whose destination's declared interval TURNS while the row watches: the records are
/// written, the stopped estate's destination is emptied, and it stays empty.
const DRAINED_ROWS: &[Row] = &[
    Row {
        case: "an unfiltered stream over an uncompressed extended destination declaring the \
               shortest interval the hint admits, with no prefix",
        stack_name: "msbuf-shortest",
        bucket: "msbuf-shortest-metrics",
        firehose: "msbuf-shortest-firehose",
        stream: "msbuf-shortest-stream",
        interval: 0,
        destination_member: "ExtendedS3DestinationConfiguration",
        compression: "UNCOMPRESSED",
        prefix: None,
        filters: None,
    },
    Row {
        case: "an include half narrowed to one metric name over a compressed destination \
               buffering for a couple of seconds under a declared prefix",
        stack_name: "msbuf-seconds",
        bucket: "msbuf-seconds-metrics",
        firehose: "msbuf-seconds-firehose",
        stream: "msbuf-seconds-stream",
        interval: 2,
        destination_member: "S3DestinationConfiguration",
        compression: "GZIP",
        prefix: Some("turned/"),
        filters: Some(|| {
            (
                "IncludeFilters",
                json!([{"Namespace": STREAMED_NAMESPACE, "MetricNames": [STREAMED_METRIC]}]),
            )
        }),
    },
];

/// The estates whose destination's declared interval is still RUNNING while the row watches: the
/// records are held, counted as ingested by the delivery stream and written nowhere yet.
const HELD_ROWS: &[Row] = &[
    Row {
        case: "an exclude half over a compressed destination buffering for a minute under a \
               declared prefix — the estate a client writes",
        stack_name: "msbuf-minute",
        bucket: "msbuf-minute-metrics",
        firehose: "msbuf-minute-firehose",
        stream: "msbuf-minute-stream",
        interval: 60,
        destination_member: "S3DestinationConfiguration",
        compression: "GZIP",
        prefix: Some("metrics/"),
        filters: Some(|| ("ExcludeFilters", json!([{"Namespace": DROPPED_NAMESPACE}]))),
    },
    Row {
        case: "an include half over an uncompressed extended destination buffering for the \
               documented default, with no prefix",
        stack_name: "msbuf-default",
        bucket: "msbuf-default-metrics",
        firehose: "msbuf-default-firehose",
        stream: "msbuf-default-stream",
        // "The default value is 300." (`BufferingHints$IntervalInSeconds`).
        interval: 300,
        destination_member: "ExtendedS3DestinationConfiguration",
        compression: "UNCOMPRESSED",
        prefix: None,
        filters: Some(|| ("IncludeFilters", json!([{"Namespace": STREAMED_NAMESPACE}]))),
    },
];

/// The parameters every row's template takes its estate's names as, in the order the request
/// states them.
const PARAMETERS: [&str; 3] = ["BucketName", "DeliveryStreamName", "StreamName"];

/// The value a row passes for `parameter`.
fn parameter_value(row: &Row, parameter: &str) -> &'static str {
    match parameter {
        "BucketName" => row.bucket,
        "DeliveryStreamName" => row.firehose,
        "StreamName" => row.stream,
        other => panic!("case {:?}: no {other} parameter", row.case),
    }
}

/// One role the template declares without naming it, so the deployment is acknowledged with
/// `CAPABILITY_IAM`: `principal` is the service that may assume it and `actions` what it allows.
fn role(principal: &str, actions: Value) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": principal},
                    "Action": "sts:AssumeRole",
                }],
            },
            "Policies": [{
                "PolicyName": "estate",
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{"Effect": "Allow", "Action": actions, "Resource": "*"}],
                },
            }],
        },
    })
}

/// The template one row deploys: the destination bucket and the policy admitting the delivery,
/// the role the delivery is made under, the role the export is made under, the delivery stream
/// declaring the row's buffering, and the metric stream over it.
fn template(row: &Row) -> String {
    let mut parameters = serde_json::Map::new();
    for parameter in PARAMETERS {
        parameters.insert(parameter.to_string(), json!({"Type": "String"}));
    }
    let mut destination = json!({
        "BucketARN": {"Fn::GetAtt": ["MetricsBucket", "Arn"]},
        "RoleARN": {"Fn::GetAtt": ["DeliveryRole", "Arn"]},
        "CompressionFormat": row.compression,
        "BufferingHints": {"IntervalInSeconds": row.interval, "SizeInMBs": 1},
    });
    if let Some(prefix) = row.prefix {
        destination["Prefix"] = json!(prefix);
    }
    let mut stream_properties = json!({
        "Name": {"Ref": "StreamName"},
        "FirehoseArn": {"Fn::GetAtt": ["DeliveryStream", "Arn"]},
        "RoleArn": {"Fn::GetAtt": ["ExportRole", "Arn"]},
        "OutputFormat": "json",
    });
    if let Some(filters) = row.filters {
        let (member, declared) = filters();
        stream_properties[member] = declared;
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a metric-stream estate whose destination declares its buffering",
        "Parameters": Value::Object(parameters),
        "Resources": {
            "MetricsBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "BucketName"}},
            },
            "MetricsBucketPolicy": {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": {"Ref": "MetricsBucket"},
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "firehose.amazonaws.com"},
                            "Action": ["s3:AbortMultipartUpload", "s3:PutObject"],
                            "Resource": [
                                {"Fn::GetAtt": ["MetricsBucket", "Arn"]},
                                {"Fn::Join": [
                                    "",
                                    [{"Fn::GetAtt": ["MetricsBucket", "Arn"]}, "/*"],
                                ]},
                            ],
                        }],
                    },
                },
            },
            "DeliveryRole": role(
                "firehose.amazonaws.com",
                json!(["s3:AbortMultipartUpload", "s3:PutObject"]),
            ),
            "ExportRole": role(
                "streams.metrics.cloudwatch.amazonaws.com",
                json!(["firehose:PutRecord", "firehose:PutRecordBatch"]),
            ),
            "DeliveryStream": {
                "Type": "AWS::KinesisFirehose::DeliveryStream",
                "Properties": {
                    "DeliveryStreamName": {"Ref": "DeliveryStreamName"},
                    "DeliveryStreamType": "DirectPut",
                    row.destination_member: destination,
                },
            },
            "MetricStream": {
                "Type": "AWS::CloudWatch::MetricStream",
                "Properties": stream_properties,
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": "MetricsBucket"}},
            "DeliveryStreamArn": {"Value": {"Fn::GetAtt": ["DeliveryStream", "Arn"]}},
            "StreamName": {"Value": {"Ref": "MetricStream"}},
        },
    })
    .to_string()
}

/// Deploy the row's estate with ONE `CreateStack` call and answer the `DescribeStacks` body of its
/// first settled observation.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> String {
    let mut members: Vec<(String, String)> = vec![
        ("StackName".to_string(), row.stack_name.to_string()),
        ("TemplateBody".to_string(), template(row)),
        // The template declares IAM roles it does not NAME, which is what this capability
        // acknowledges.
        ("Capabilities.member.1".to_string(), "CAPABILITY_IAM".to_string()),
    ];
    for (index, parameter) in PARAMETERS.iter().enumerate() {
        let position = index + 1;
        members.push((
            format!("Parameters.member.{position}.ParameterKey"),
            (*parameter).to_string(),
        ));
        members.push((
            format!("Parameters.member.{position}.ParameterValue"),
            parameter_value(row, parameter).to_string(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let (status, body) = cloudformation(router, "CreateStack", &borrowed).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from CreateStack, got {status} with {body}",
        row.case
    );
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let described = describe_stack(router, row).await;
        let settled = element(&described, "StackStatus");
        if settled.ends_with("_COMPLETE") || settled.ends_with("_FAILED") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected the estate's stack to settle, last status {settled:?}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The row's stack as `DescribeStacks` reports it.
async fn describe_stack(router: &MultiServiceRouter, row: &Row) -> String {
    let (status, body) =
        cloudformation(router, "DescribeStacks", &[("StackName", row.stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}",
        row.case
    );
    body
}

/// One CloudWatch operation over its awsJson1_0 wire, as its status and its parsed body.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let (status, answered) = send(
        router,
        CLOUDWATCH_SIGNING_NAME,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            (
                "x-amz-target",
                &format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
            ),
        ],
        serde_json::to_vec(request).expect("the request serializes"),
    )
    .await;
    let parsed = serde_json::from_slice(&answered).unwrap_or(Value::Null);
    (status, parsed)
}

/// One CloudWatch operation that must answer 200, as its parsed body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, body) = cloudwatch(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {body}"
    );
    body
}

/// Publish [`PUBLISHED`] with every datum stamped inside the SAME one-minute period, so the
/// records they owe are all owed by the destination's next due buffer.
async fn publish(router: &MultiServiceRouter, case: &str) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    let period_start = (now / PERIOD_SECS).floor() * PERIOD_SECS;
    for (namespace, metric_name, values) in PUBLISHED {
        let data: Vec<Value> = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                json!({
                    "MetricName": metric_name,
                    "Value": value,
                    "Unit": "Count",
                    "Timestamp": period_start + index as f64,
                })
            })
            .collect();
        served(
            router,
            case,
            "PutMetricData",
            &json!({"Namespace": namespace, "MetricData": data}),
        )
        .await;
    }
}

/// Every key `bucket` holds, read through `ListObjectsV2` and following the listing's own
/// continuation, so a destination holding more than one page is read whole.
async fn keys(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let path = match &token {
            Some(after) => format!(
                "/{bucket}?list-type=2&continuation-token={}",
                form_encode(after)
            ),
            None => format!("/{bucket}?list-type=2"),
        };
        let (status, body) = send(router, "s3", "GET", &path, &[], Vec::new()).await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListObjectsV2 on {bucket}, got {status} with \
             {text}"
        );
        found.extend(elements(&text, "Key"));
        let truncated = elements(&text, "IsTruncated")
            .first()
            .is_some_and(|flag| flag == "true");
        let next = elements(&text, "NextContinuationToken").first().cloned();
        match (truncated, next) {
            (true, Some(next)) => token = Some(next),
            _ => break,
        }
    }
    found.sort();
    found
}

/// Delete `held` from `bucket` with ONE `DeleteObjects` call — the multi-object delete a client
/// empties a bucket with — and answer the keys it reported deleted.
async fn delete_objects(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    held: &[String],
) -> Vec<String> {
    let objects: String = held
        .iter()
        .map(|key| format!("<Object><Key>{key}</Key></Object>"))
        .collect();
    let body = format!("<Delete xmlns=\"{S3_XMLNS}\">{objects}</Delete>");
    let (status, answered) = send(
        router,
        "s3",
        "POST",
        &format!("/{bucket}?delete"),
        &[("content-type", "application/xml")],
        body.into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteObjects on {bucket}, got {status} with {text}"
    );
    elements(&text, "Key")
}

/// Wait until `bucket` holds at least one object, and answer what it then holds.
async fn delivered(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<String> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let held = keys(router, case, bucket).await;
        if !held.is_empty() {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the records the stream exported to be written to {bucket} \
             once its declared interval turned, which stayed empty"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Empty `bucket` the way the teardown of a deployed estate does — list, delete what was listed,
/// look again — until it has STAYED empty for `quiet`, and answer every key it ever listed.
///
/// The quiet window is what makes this the loop a client really runs: the records the delivery
/// stream accepted before the stop are written at the next turn of the interval the destination
/// declares, so a destination that reads empty once may still be owed a write. A destination
/// something goes on writing into can never be emptied, so the loop is bounded by a deadline and
/// fails the row rather than hanging it.
async fn drain_until_quiet(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    quiet: Duration,
) -> Vec<String> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    let mut emptied: Vec<String> = Vec::new();
    let mut quiet_since = Instant::now();
    loop {
        let held = keys(router, case, bucket).await;
        if held.is_empty() {
            if Instant::now().duration_since(quiet_since) >= quiet {
                emptied.sort();
                return emptied;
            }
        } else {
            let deleted = delete_objects(router, case, bucket, &held).await;
            assert_eq!(
                deleted.len(),
                held.len(),
                "case {case:?}: expected every listed key to be reported deleted, listed {held:?} \
                 and got {deleted:?}"
            );
            emptied.extend(held);
            quiet_since = Instant::now();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {bucket} never stayed empty — after emptying {} object(s) out of it, a \
             stopped estate is still delivering into it",
            emptied.len()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Re-read `bucket` throughout [`WATCH_WINDOW`], requiring it to be EMPTY on every pass.
///
/// `what` names what the emptiness means for the caller, so a failure says which half of the rule
/// broke: records still held, or a stopped estate still delivering.
async fn watch_empty(router: &MultiServiceRouter, case: &str, bucket: &str, what: &str) {
    let until = Instant::now() + WATCH_WINDOW;
    loop {
        let held = keys(router, case, bucket).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected {bucket} to hold no object while {what}, got {held:?}"
        );
        if Instant::now() >= until {
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `Sum` of every datapoint one `AWS/Firehose` series of `stream` holds around now, read
/// through `GetMetricStatistics` exactly as a client reads it.
async fn series_sum(
    router: &MultiServiceRouter,
    case: &str,
    metric_name: &str,
    stream: &str,
) -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    let period_start = (now / PERIOD_SECS).floor() * PERIOD_SECS;
    let answer = served(
        router,
        case,
        "GetMetricStatistics",
        &json!({
            "Namespace": FIREHOSE_NAMESPACE,
            "MetricName": metric_name,
            "Dimensions": [{"Name": DELIVERY_STREAM_DIMENSION, "Value": stream}],
            "StartTime": period_start - READ_PERIODS * PERIOD_SECS,
            "EndTime": period_start + READ_PERIODS * PERIOD_SECS,
            "Period": PERIOD_SECS as i64,
            "Statistics": ["Sum"],
        }),
    )
    .await;
    answer["Datapoints"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .filter_map(|point| point.get("Sum").and_then(Value::as_f64))
                .sum()
        })
        .unwrap_or_default()
}

/// Wait until one `AWS/Firehose` series of `stream` sums to at least `want`, and answer the sum it
/// reached.
async fn until_sum(
    router: &MultiServiceRouter,
    case: &str,
    metric_name: &str,
    stream: &str,
    want: f64,
) -> f64 {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let sum = series_sum(router, case, metric_name, stream).await;
        if sum >= want {
            return sum;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {metric_name} of {stream} to sum to at least {want}, got {sum}"
        );
        tokio::time::sleep(METRIC_POLL_INTERVAL).await;
    }
}

/// The `State` the stream `name` reads back with.
async fn stream_state(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let read = served(router, case, "GetMetricStream", &json!({"Name": name})).await;
    read["State"].as_str().unwrap_or_default().to_string()
}

/// Take the row's stream out of service and read the state back, as the teardown of a deployed
/// estate does: "The state of the metric stream. The possible values are `running` and `stopped`"
/// (`GetMetricStreamOutput$State`).
async fn stop(router: &MultiServiceRouter, row: &Row, name: &str) {
    served(
        router,
        row.case,
        "StopMetricStreams",
        &json!({"Names": [name]}),
    )
    .await;
    assert_eq!(
        stream_state(router, row.case, name).await,
        "stopped",
        "case {:?}: expected {name} to read back stopped after StopMetricStreams",
        row.case
    );
}

/// Deploy the row's estate, publish into it, and answer the stream name the stack reports — the
/// handle every CloudWatch call about the stream takes.
async fn deployed_and_published(router: &MultiServiceRouter, row: &Row) -> String {
    let described = deploy(router, row).await;
    assert_eq!(
        element(&described, "StackStatus"),
        "CREATE_COMPLETE",
        "case {:?}: expected the estate's stack to complete, got {described}",
        row.case
    );
    let outputs = outputs_of(&described);
    assert_eq!(
        (
            outputs.get("BucketName").map(String::as_str),
            outputs.get("StreamName").map(String::as_str),
        ),
        (Some(row.bucket), Some(row.stream)),
        "case {:?}: expected the stack to report its destination and its stream, got {described}",
        row.case
    );
    assert_eq!(
        stream_state(router, row.case, row.stream).await,
        "running",
        "case {:?}: a stream PutMetricStream created is created running",
        row.case
    );
    publish(router, row.case).await;
    row.stream.to_string()
}

/// RULE, first half: once the interval a destination declares turns, the records the running
/// stream exported are WRITTEN there; once the stream is stopped, the records the delivery stream
/// had already accepted are the last it writes, so a teardown emptying the destination reaches a
/// lasting empty state within that same interval.
#[tokio::test]
async fn a_destination_writes_its_records_when_its_declared_interval_turns_and_then_drains() {
    for row in DRAINED_ROWS {
        let router = emulator();
        let name = deployed_and_published(&router, row).await;
        let written = delivered(&router, row.case, row.bucket).await;
        assert!(
            !written.is_empty(),
            "case {:?}: expected the turned interval to write the exported records to {}",
            row.case,
            row.bucket
        );
        if let Some(prefix) = row.prefix {
            assert!(
                written.iter().all(|key| key.starts_with(prefix)),
                "case {:?}: expected every written object to carry the declared prefix \
                 {prefix:?}, got {written:?}",
                row.case
            );
        }
        // The write is the OWNING service's own: Firehose counts what it accepted and what it
        // wrote to its Amazon S3 destination, so the objects listed above are backed by the
        // delivery stream's own report of having written them.
        let ingested = until_sum(&router, row.case, INCOMING_RECORDS, row.firehose, 1.0).await;
        let delivered_records =
            until_sum(&router, row.case, DELIVERY_TO_S3_RECORDS, row.firehose, 1.0).await;
        assert!(
            delivered_records <= ingested,
            "case {:?}: expected the delivery stream to have written no more records than it \
             accepted, accepted {ingested} and wrote {delivered_records}",
            row.case
        );
        stop(&router, row, &name).await;
        // The span the teardown is bounded by is the destination's OWN declared interval, because
        // what the delivery stream accepted before the stop is written at its next turn.
        let quiet = WATCH_WINDOW.max(Duration::from_secs(u64::from(
            row.interval * QUIET_INTERVALS,
        )));
        let emptied = drain_until_quiet(&router, row.case, row.bucket, quiet).await;
        assert!(
            !emptied.is_empty(),
            "case {:?}: expected the teardown to have emptied objects out of {}, got none",
            row.case,
            row.bucket
        );
    }
}

/// RULE, second half: while the interval a destination declares is still running, the records the
/// stream exported are HELD — the delivery stream has accepted them, nothing is written to the
/// destination, and stopping the stream writes nothing either.
#[tokio::test]
async fn a_destination_holds_its_records_until_the_interval_it_declares_turns() {
    for row in HELD_ROWS {
        let router = emulator();
        let name = deployed_and_published(&router, row).await;
        // The records reached the delivery stream: its own ingestion counter accounts for them,
        // so what the destination does not hold below is held in the stream's buffer rather than
        // lost on the way to it.
        let ingested = until_sum(&router, row.case, INCOMING_RECORDS, row.firehose, 1.0).await;
        assert!(
            ingested >= 1.0,
            "case {:?}: expected the delivery stream to have accepted the exported records, got \
             {ingested}",
            row.case
        );
        watch_empty(
            &router,
            row.case,
            row.bucket,
            "the interval its destination declares has not turned",
        )
        .await;
        let written = series_sum(&router, row.case, DELIVERY_TO_S3_RECORDS, row.firehose).await;
        assert_eq!(
            written, 0.0,
            "case {:?}: expected the delivery stream to report no record written while its \
             declared interval is still running, got {written}",
            row.case
        );
        stop(&router, row, &name).await;
        watch_empty(
            &router,
            row.case,
            row.bucket,
            "its stream was stopped inside the interval its destination declares",
        )
        .await;
    }
}
