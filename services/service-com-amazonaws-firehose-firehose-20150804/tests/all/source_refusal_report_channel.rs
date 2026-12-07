// SPDX-License-Identifier: CC0-1.0

//! WHERE a retrieval from a stream's Kinesis source that its role may not make is reported, and
//! what that reporting decides about the retrieval itself.
//!
//! The rule under test: a Firehose stream fed by a Kinesis data stream retrieves its records
//! under the role its `KinesisStreamSourceConfiguration` names, and an attempt the permissions in
//! force withhold takes NOTHING out of the source. Since no client call is made for a source-fed
//! stream at all, the only report of such an attempt is one event under `errorCode`
//! `Kinesis.AccessDenied` in the `LogGroupName`/`LogStreamName` the destination's
//! `CloudWatchLoggingOptions` name — "describes the Amazon CloudWatch logging options for your
//! Firehose stream", whose `Enabled` is "enables or disables CloudWatch logging"
//! (`smithy_query(query="shape",shape="CloudWatchLoggingOptions")`) — so a destination that
//! enables no logging reports nothing and opens nothing, while retrieving exactly as little. What
//! the permissions allow is re-read at every attempt, so a grant stated IN PLACE (the same role,
//! the same stream, nothing recreated) delivers the records the refused attempts never took,
//! whatever the logging options say.
//!
//! What this suite adds to [`crate::kinesis_source_read_refusal`], which spans WHICH call the
//! role withholds and HOW: the CHANNEL the refusal is reported through. The rows differ only in
//! the destination member carrying the Amazon S3 location and the form its
//! `CloudWatchLoggingOptions` take — enabled, disabled while still naming a group and a stream,
//! and absent altogether — over one source, one role and one grant repair, so the reporting
//! channel is the only thing that varies and the retrieval's own verdict is read against each.
//! Three of those are pinned nowhere else: the Amazon S3 location declared under the plain
//! member, the options member left out altogether, and the log group read back for the streams it
//! actually holds, which is what shows that a channel nothing enables is never OPENED rather than
//! merely never read.
//!
//! The estate and the wire are that suite's: Firehose, Kinesis Data Streams, IAM, Amazon S3 and
//! CloudWatch Logs on ONE shared engine, as the router mounts them.
//!
//! Nothing here waits for a fixed time: every beat polls for the condition it needs until a
//! generous deadline passes.

use std::time::Instant;

use serde_json::{json, Value};

use crate::kinesis_source_read_refusal::{
    document, statement, wait_until, whole_read_set, Aws, BUCKET, DEADLINE, FIRST_RECORD,
    KINESIS_STREAM_AS_SOURCE, LOG_GROUP, POLL_INTERVAL, READ_ACTIONS, SOURCE,
    SOURCE_ACCESS_DENIED,
};

/// The one role every row's source and destination name: it allows the retrieval's discovery and
/// its shard position but not the records read, so every row is created, becomes usable, and has
/// its retrieval refused on the same call.
const ROLE: &str = "source-report-channel";

/// The call that role withholds, which a reported event must name.
const WITHHELD: &str = READ_ACTIONS[2];

/// One row: which destination member carries the Amazon S3 location, and what form its
/// `CloudWatchLoggingOptions` take.
struct Row {
    case: &'static str,
    /// The `CreateDeliveryStream` member the destination is declared under.
    member: &'static str,
    /// The stream the row creates.
    stream: &'static str,
    /// The `Prefix` the row's records would be delivered under, which isolates its listing.
    prefix: &'static str,
    /// `CloudWatchLoggingOptions` as `(Enabled, LogStreamName)` under [`LOG_GROUP`], or `None` to
    /// leave the member out entirely.
    logging: Option<(bool, &'static str)>,
}

impl Row {
    /// The log stream this row's refusal is reported in, or `None` where it reports nowhere.
    fn reports_in(&self) -> Option<&'static str> {
        self.logging
            .filter(|(enabled, _)| *enabled)
            .map(|(_, log_stream)| log_stream)
    }

    /// The log stream this row's options NAME without opening a channel, or `None` where the
    /// options name none.
    fn names_without_reporting(&self) -> Option<&'static str> {
        self.logging
            .filter(|(enabled, _)| !*enabled)
            .map(|(_, log_stream)| log_stream)
    }
}

/// The rows.
///
/// They differ along what the rule generalises over: the destination member the Amazon S3
/// location is declared under (the extended member and the plain one), and the form the
/// destination's `CloudWatchLoggingOptions` take — enabled, disabled while still naming a group
/// and a stream, and the member left out altogether.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the extended member, logging enabled",
            member: "ExtendedS3DestinationConfiguration",
            stream: "source-report-extended",
            prefix: "report-extended/",
            logging: Some((true, "ReportedExtended")),
        },
        Row {
            case: "the plain Amazon S3 member, logging enabled",
            member: "S3DestinationConfiguration",
            stream: "source-report-plain",
            prefix: "report-plain/",
            logging: Some((true, "ReportedPlain")),
        },
        Row {
            case: "logging disabled though it names a group and a stream",
            member: "ExtendedS3DestinationConfiguration",
            stream: "source-report-disabled",
            prefix: "report-disabled/",
            logging: Some((false, "DisabledStream")),
        },
        Row {
            case: "no logging member at all",
            member: "ExtendedS3DestinationConfiguration",
            stream: "source-report-unlogged",
            prefix: "report-unlogged/",
            logging: None,
        },
    ]
}

/// The destination one row declares: its Amazon S3 location, its own `Prefix`, the shortest
/// buffering the member admits so that what is asked about is the retrieval and not the wait, and
/// the row's own logging form.
fn destination(row: &Row, role_arn: &str) -> Value {
    let mut destination = json!({
        "RoleARN": role_arn,
        "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
        "Prefix": row.prefix,
        "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
    });
    if let Some((enabled, log_stream)) = row.logging {
        destination["CloudWatchLoggingOptions"] = json!({
            "Enabled": enabled,
            "LogGroupName": LOG_GROUP,
            "LogStreamName": log_stream,
        });
    }
    destination
}

/// Create the `KinesisStreamAsSource` stream one row declares.
async fn create_stream(aws: &Aws, row: &Row, source_arn: &str, role_arn: &str) {
    let mut request = json!({
        "DeliveryStreamName": row.stream,
        "DeliveryStreamType": KINESIS_STREAM_AS_SOURCE,
        "KinesisStreamSourceConfiguration": {
            "KinesisStreamARN": source_arn,
            "RoleARN": role_arn,
        },
    });
    request[row.member] = destination(row, role_arn);
    let (status, answered) = aws.firehose("CreateDeliveryStream", request).await;
    assert_eq!(
        status, 200,
        "case {:?}: the create must be accepted, got {status} with {answered}",
        row.case
    );
}

/// Every log stream [`LOG_GROUP`] holds, read back through CloudWatch Logs' own reader, sorted.
///
/// Only called once a row has reported, so the group is one the reporting opened and its reader
/// answers: a reader that does not is the failure it looks like, not an empty group.
async fn log_streams(aws: &Aws) -> Vec<String> {
    let (status, answered) = aws
        .logs("DescribeLogStreams", json!({ "logGroupName": LOG_GROUP }))
        .await;
    assert_eq!(
        status, 200,
        "the log group a report opened must be readable, got {status} with {answered}"
    );
    let mut names: Vec<String> = answered["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// RULE: a retrieval the source role may not make takes nothing out of the source whatever the
/// destination's `CloudWatchLoggingOptions` say, and is reported — as `Kinesis.AccessDenied`
/// naming the withheld call, the source stream and the role — only where those options enable a
/// channel for it; a grant stated in place then delivers the records no attempt could take, in
/// every one of those forms.
#[tokio::test]
async fn a_refused_source_read_reports_only_where_the_destination_enables_logging() {
    let aws = Aws::new();
    aws.create_bucket(BUCKET).await;
    let source_arn = aws.create_source(SOURCE).await;

    // ONE role for every row, allowing the retrieval's discovery and its shard position but not
    // the records read, so the only thing that differs between the rows is where the refusal of
    // that same call is reported.
    let withholding = document(vec![statement("Allow", &READ_ACTIONS[..2], &source_arn)]);
    let role_arn = aws.create_role(ROLE, &withholding).await;

    let rows = rows();
    for row in &rows {
        create_stream(&aws, row, &source_arn, &role_arn).await;
    }
    // Every stream is serving before anything is published, so the record is inside each stream's
    // own retrieval window rather than before it.
    for row in &rows {
        aws.await_active(row.stream).await;
    }
    aws.put_to_source(FIRST_RECORD).await;

    // The rows that enable logging report the refusal, each in its own log stream.
    for row in &rows {
        let Some(log_stream) = row.reports_in() else {
            continue;
        };
        wait_until(row.case, "the refused retrieval must be reported", || async {
            !aws.reported_events(log_stream).await.is_empty()
        })
        .await;
        for event in aws.reported_events(log_stream).await {
            let code = event["errorCode"].as_str().unwrap_or_default();
            assert_eq!(
                code, SOURCE_ACCESS_DENIED,
                "case {:?}: expected the reported errorCode {SOURCE_ACCESS_DENIED:?}, got \
                 {code:?} in {event}",
                row.case
            );
            let message = event["message"].as_str().unwrap_or_default();
            for named in [WITHHELD, source_arn.as_str(), role_arn.as_str()] {
                assert!(
                    message.contains(named),
                    "case {:?}: expected the message to name {named:?}, got {message:?}",
                    row.case
                );
            }
        }
    }

    // What closes the window on the rows that report NOWHERE: an enabled row reporting a SECOND
    // time means its refusal was re-decided and re-reported after the record was published, which
    // takes an authorization span and several source polls — so every stream's retrieval, the
    // unlogged ones included, has been attempted in that window. Nothing is waited out: what must
    // stay empty is re-read at every one of those readings.
    let reporting: Vec<&'static str> = rows.iter().filter_map(Row::reports_in).collect();
    let deadline = Instant::now() + DEADLINE;
    loop {
        for row in &rows {
            let keys = aws.keys_under(row.prefix).await;
            assert!(
                keys.is_empty(),
                "case {:?}: a record no attempt may read reaches no object under {:?}, got the \
                 keys {keys:?}",
                row.case,
                row.prefix
            );
        }
        let mut re_reported = true;
        for log_stream in &reporting {
            re_reported &= aws.reported_events(log_stream).await.len() > 1;
        }
        if re_reported {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a refusal that stands must go on being reported within {DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // Over that same window the rows that enable no channel reported nowhere.
    for row in &rows {
        if let Some(log_stream) = row.names_without_reporting() {
            let events = aws.reported_events(log_stream).await;
            assert!(
                events.is_empty(),
                "case {:?}: a destination whose logging is disabled reports nothing in \
                 {log_stream:?}, got {events:?}",
                row.case
            );
        }
    }
    let mut opened: Vec<String> = rows
        .iter()
        .filter_map(|row| row.reports_in().map(str::to_string))
        .collect();
    opened.sort();
    let held = log_streams(&aws).await;
    assert_eq!(
        held, opened,
        "expected only the log streams the enabled rows name to be opened, got {held:?}"
    );

    // The withheld call is granted IN PLACE: the same role under the same name, the same streams,
    // and no Firehose call at all. Each row then delivers the record its refused attempts never
    // took, which is what makes a refusal cost a delay and not the data.
    aws.put_role_policy(ROLE, &whole_read_set(&source_arn)).await;
    for row in &rows {
        wait_until(
            row.case,
            "the record no attempt could take must be delivered once the call is granted",
            || async { aws.delivered_under(row.prefix, FIRST_RECORD).await },
        )
        .await;
    }

    // Delivering changed nothing about the channel: the rows that enable no logging still report
    // nowhere, and no log stream was opened for them.
    for row in &rows {
        if let Some(log_stream) = row.names_without_reporting() {
            let events = aws.reported_events(log_stream).await;
            assert!(
                events.is_empty(),
                "case {:?}: a destination whose logging is disabled reports nothing once it \
                 delivers either, got {events:?}",
                row.case
            );
        }
    }
    let held = log_streams(&aws).await;
    assert_eq!(
        held, opened,
        "expected the opened log streams to be unchanged by the deliveries, got {held:?}"
    );
}
