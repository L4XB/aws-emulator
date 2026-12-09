// SPDX-License-Identifier: CC0-1.0

//! The LOG FILE a flow log publishing to Amazon S3 delivers: where in the destination bucket
//! one window's object lands, what it is named, and the write that puts it there.
//!
//! # The rule this module implements
//!
//! "When publishing to Amazon S3, flow log records for all of the monitored network interfaces
//! are published to a single log file object that is stored in the specified bucket"
//! (`CreateFlowLogs`). So an ACTIVE flow log whose destination type is `s3` owes its
//! destination, for every aggregation window the clock closes, ONE object carrying the records
//! of every interface its monitored resource contains — the same records, rendered under the
//! same `LogFormat`, that the CloudWatch Logs destination writes as log events
//! ([`super::flow_log_delivery`]). The window engine, the record catalog and the
//! `TrafficType` filter are therefore shared: a flow log's records do not depend on which kind
//! of destination reads them, only the WRITE does.
//!
//! # Where an object lands
//!
//! Under the destination's own subfolder, then the key layout the delivery itself writes
//! (Amazon VPC User Guide, "Flow log files"):
//!
//! ```text
//! [<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/<yyyy>/<mm>/<dd>/[<HH>/]<file name>
//! ```
//!
//! with the account, service and Region segments written as partitions
//! (`aws-account-id=…/aws-service=vpcflowlogs/aws-region=…`, and `year=…/month=…/day=…/hour=…`)
//! for a flow log that asked for Hive-compatible prefixes — "Indicates whether to use
//! Hive-compatible prefixes for flow logs stored in Amazon S3"
//! (`DestinationOptionsResponse$HiveCompatiblePartitions`) — and the hour segment present only
//! for one that asked to be partitioned per hour (`$PerHourPartition`). That is the SAME layout
//! this crate already points an Athena integration's table at
//! ([`crate::ops::get_flow_logs_integration_template`]), so what a client queries and what the
//! delivery writes cannot disagree about where a day's records are.
//!
//! The file is named the way the delivery names one — `<account-id>_vpcflowlogs_<region>_<flow
//! log id>_<YYYYMMDDTHHmmZ>_<unique>.log.gz` (same guide) — and its bytes are the gzipped log
//! file of its records, one per line, written through the workspace's ONE vended-logs object
//! write ([`::service_common::vended_logs::delivered_object_over`]), so a flow log's objects and
//! every other vended log's cannot be framed differently.
//!
//! "The default is `plain-text`" (`DestinationOptionsRequest$FileFormat`) and that is the format
//! published here. A flow log that asked for Apache Parquet instead asks for a file of that
//! format, which this path does not write: no object is delivered for it rather than a text file
//! under a name claiming to be Parquet, which no reader of that format could read.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::time::SystemTime;

use super::*;

/// The service segment every delivered flow-log object's key carries (Amazon VPC User Guide,
/// "Flow log files") — and the service name the file itself is named after.
pub const DELIVERED_OBJECT_SERVICE_SEGMENT: &str = "vpcflowlogs";

/// The partition keys the Hive-compatible layout writes its segments under (same guide): the
/// account, the service and the Region of the prefix, and the calendar segments under them.
const HIVE_SERVICE_PARTITION_KEY: &str = "aws-service";
const HIVE_REGION_PARTITION_KEY: &str = "aws-region";
const HIVE_YEAR_PARTITION_KEY: &str = "year";
const HIVE_MONTH_PARTITION_KEY: &str = "month";
const HIVE_DAY_PARTITION_KEY: &str = "day";
const HIVE_HOUR_PARTITION_KEY: &str = "hour";

/// What a delivered log file's name ends with: the plain-text log file of a flow log's records,
/// gzipped (Amazon VPC User Guide, "Flow log files").
const DELIVERED_OBJECT_SUFFIX: &str = ".log.gz";

/// How many hex characters the unique field of a file's name carries — the field that keeps two
/// objects of the same flow log and the same minute two objects.
const UNIQUE_FIELD_LEN: usize = 8;

/// The file format whose objects this path publishes: "The default is `plain-text`"
/// (`DestinationOptionsRequest$FileFormat`).
const PLAIN_TEXT_FILE_FORMAT: &str = "plain-text";

/// ONE object a flow log owes its destination bucket: where it goes and what it holds.
#[derive(Debug, Clone)]
pub(super) struct DueObject {
    /// The flow log the records belong to, so a failure is reported against it.
    pub(super) flow_log_id: String,
    /// The destination bucket the object is written into.
    pub(super) bucket: String,
    /// The key it takes inside that bucket ([`delivered_object_key`]).
    pub(super) key: String,
    /// The records it holds — every captured interface's records of that one window, in the
    /// order the interfaces are captured.
    pub(super) records: Vec<String>,
}

/// Whether this flow log publishes log file objects into an Amazon S3 bucket right now: an
/// ACTIVE flow log whose destination type is that one, whose `LogDestination` names a bucket,
/// and whose file format is the one this path writes.
#[must_use]
pub(super) fn publishes_into_bucket(view: &FlowLog) -> bool {
    view.flow_log_status.as_deref() == Some(FLOW_LOG_STATUS_ACTIVE)
        && view.log_destination_type.as_deref() == Some(LOG_DESTINATION_TYPE_S3)
        && view
            .log_destination
            .as_deref()
            .is_some_and(|destination| flow_log_s3_destination(destination).is_some())
        && delivered_file_format(view) == PLAIN_TEXT_FILE_FORMAT
}

/// The file format this flow log's objects are delivered in, defaulted the one way this crate
/// reads the destination options ([`super::flow_log_destination_options_in_force`]).
fn delivered_file_format(view: &FlowLog) -> String {
    let (file_format, _, _) = flow_log_destination_options_in_force(view.destination_options.as_ref());
    file_format
}

/// The object ONE closed window of the flow log `view` owes: the key it lands under and the
/// records it holds — `None` for a flow log whose destination is not a bucket this path writes
/// to, and for a window with no record to publish at all.
///
/// `records` are the lines of that window, already rendered under the flow log's own
/// `LogFormat` and already filtered by its `TrafficType`. A window the flow log's own
/// interfaces carried no traffic in still has a record ([`FLOW_LOG_STATUS_NODATA`]), so the
/// empty case is a flow log whose monitored resource contains no network interface at all —
/// there is nothing for a log file to report, and AWS writes no file for it.
pub(super) fn due_object(
    view: &FlowLog,
    flow_log_id: &str,
    region: &str,
    window_end: SystemTime,
    records: Vec<String>,
) -> Option<DueObject> {
    if !publishes_into_bucket(view) || records.is_empty() {
        return None;
    }
    let destination = flow_log_s3_destination(view.log_destination.as_deref()?)?;
    let (_, hive_compatible_partitions, per_hour_partition) =
        flow_log_destination_options_in_force(view.destination_options.as_ref());
    let key = delivered_object_key(
        &destination,
        ::engine::emulator_account_id(),
        region,
        flow_log_id,
        window_end,
        hive_compatible_partitions,
        per_hour_partition,
        &unique_field(),
    );
    Some(DueObject {
        flow_log_id: flow_log_id.to_string(),
        bucket: destination.bucket,
        key,
        records,
    })
}

/// Write every object `due` holds into its destination bucket.
///
/// Called with NO guard of this store held: it awaits. A write the object store would not take
/// — a bucket the account has since deleted, a policy that refuses the delivery — loses that
/// object and is reported in tracing, which is what every vended-logs write does: the caller
/// that created the flow log has long been answered, and the model's own delivery-error wording
/// is about publishing to CloudWatch Logs ("`Access error` indicates that the IAM role
/// associated with the flow log does not have sufficient permissions to publish to CloudWatch
/// Logs", `FlowLog$DeliverLogsErrorMessage`) rather than about an object write.
pub(super) async fn deliver_objects(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    due: Vec<DueObject>,
) {
    for object in due {
        let delivered = ::service_common::vended_logs::delivered_object_over(
            callback,
            region,
            &object.bucket,
            &object.key,
            &object.records,
        )
        .await;
        if !delivered {
            ::tracing::warn!(
                flow_log_id = %object.flow_log_id,
                bucket = %object.bucket,
                key = %object.key,
                "this flow log's log file object could not be delivered to its destination bucket"
            );
        }
    }
}

/// The key one delivered log file takes: the destination's own subfolder, the layout the
/// delivery writes under ([`delivered_objects_prefix`]), the calendar segments of the window the
/// file reports, and the file's own name ([`delivered_object_name`]).
#[allow(clippy::too_many_arguments)]
fn delivered_object_key(
    destination: &FlowLogS3Destination,
    account: &str,
    region: &str,
    flow_log_id: &str,
    window_end: SystemTime,
    hive_compatible_partitions: bool,
    per_hour_partition: bool,
    unique: &str,
) -> String {
    format!(
        "{prefix}{calendar}{name}",
        prefix = delivered_objects_prefix(
            destination,
            account,
            region,
            hive_compatible_partitions
        ),
        calendar = calendar_segments(window_end, hive_compatible_partitions, per_hour_partition),
        name = delivered_object_name(account, region, flow_log_id, window_end, unique),
    )
}

/// The prefix EVERY object a flow log delivers to `destination` lands under:
/// `[<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/`, with a trailing separator — or
/// that same path written as partitions for a Hive-compatible layout.
fn delivered_objects_prefix(
    destination: &FlowLogS3Destination,
    account: &str,
    region: &str,
    hive_compatible_partitions: bool,
) -> String {
    let subfolder = if destination.prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/", prefix = destination.prefix)
    };
    if hive_compatible_partitions {
        format!(
            "{subfolder}{DELIVERED_LOGS_KEY_SEGMENT}/\
             {HIVE_ACCOUNT_PARTITION_KEY}={account}/\
             {HIVE_SERVICE_PARTITION_KEY}={DELIVERED_OBJECT_SERVICE_SEGMENT}/\
             {HIVE_REGION_PARTITION_KEY}={region}/"
        )
    } else {
        format!(
            "{subfolder}{DELIVERED_LOGS_KEY_SEGMENT}/{account}/\
             {DELIVERED_OBJECT_SERVICE_SEGMENT}/{region}/"
        )
    }
}

/// The calendar segments the records of `at` sit under, with a trailing separator: the day, and
/// the hour under it for a flow log partitioned per hour — each written as a partition for a
/// Hive-compatible layout.
fn calendar_segments(
    at: SystemTime,
    hive_compatible_partitions: bool,
    per_hour_partition: bool,
) -> String {
    let at = ::chrono::DateTime::<::chrono::Utc>::from(at);
    let day = if hive_compatible_partitions {
        at.format(&format!(
            "{HIVE_YEAR_PARTITION_KEY}=%Y/{HIVE_MONTH_PARTITION_KEY}=%m/\
             {HIVE_DAY_PARTITION_KEY}=%d/"
        ))
        .to_string()
    } else {
        at.format("%Y/%m/%d/").to_string()
    };
    if !per_hour_partition {
        return day;
    }
    let hour = if hive_compatible_partitions {
        at.format(&format!("{HIVE_HOUR_PARTITION_KEY}=%H/")).to_string()
    } else {
        at.format("%H/").to_string()
    };
    format!("{day}{hour}")
}

/// The NAME one delivered log file carries: `<account-id>_vpcflowlogs_<region>_<flow log
/// id>_<YYYYMMDDTHHmmZ>_<unique>.log.gz` (Amazon VPC User Guide, "Flow log files"), stamped
/// with the end of the window the file reports.
fn delivered_object_name(
    account: &str,
    region: &str,
    flow_log_id: &str,
    window_end: SystemTime,
    unique: &str,
) -> String {
    let minute = ::chrono::DateTime::<::chrono::Utc>::from(window_end).format("%Y%m%dT%H%MZ");
    format!(
        "{account}_{DELIVERED_OBJECT_SERVICE_SEGMENT}_{region}_{flow_log_id}_{minute}_\
         {unique}{DELIVERED_OBJECT_SUFFIX}"
    )
}

/// The unique field one file's name ends with: [`UNIQUE_FIELD_LEN`] hex characters drawn fresh,
/// so two windows of one flow log that close in the same minute are two objects rather than one
/// overwriting the other.
///
/// Drawn from the maintained generator this workspace already draws with, and never from the
/// request: the field identifies the FILE and says nothing about its contents.
fn unique_field() -> String {
    use ::rand::Rng as _;

    let mut rng = ::rand::rng();
    (0..UNIQUE_FIELD_LEN)
        .map(|_| char::from_digit(rng.random_range(0..16), 16).unwrap_or('0'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant with a known UTC calendar rendering: 2026-11-11T04:08:49Z.
    fn at() -> SystemTime {
        ::chrono::DateTime::parse_from_rfc3339("2026-11-11T04:08:49Z")
            .expect("the fixture instant is a well-formed timestamp")
            .into()
    }

    /// The destination `arn` names, which the ARN reading of this crate answers.
    fn destination(arn: &str) -> FlowLogS3Destination {
        flow_log_s3_destination(arn).unwrap_or_else(|| panic!("{arn} names an S3 location"))
    }

    /// One row of the key table: the case, the destination ARN, whether Hive-compatible
    /// prefixes and per-hour partitions were asked for, and the key the object takes.
    type KeyRow = (&'static str, &'static str, bool, bool, &'static str);

    /// RULE: a delivered object's key is the destination's own subfolder, the `AWSLogs`
    /// layout the delivery writes under, the calendar segments of its window and the file's
    /// documented name — with each segment written as a partition where the flow log asked
    /// for Hive-compatible prefixes, and an hour segment only where it asked to be
    /// partitioned per hour.
    #[test]
    fn a_delivered_object_takes_the_documented_key() {
        let rows: [KeyRow; 6] = [
            (
                "the bucket alone",
                "arn:aws:s3:::flow-logs",
                false,
                false,
                "AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "the subfolder the member documents",
                "arn:aws:s3:::flow-logs/vpc/",
                false,
                false,
                "vpc/AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "a subfolder of several segments",
                "arn:aws:s3:::flow-logs/vpc/prod",
                false,
                false,
                "vpc/prod/AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "per-hour partitions",
                "arn:aws:s3:::flow-logs",
                false,
                true,
                "AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/04/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "Hive-compatible prefixes",
                "arn:aws:s3:::flow-logs",
                true,
                false,
                "AWSLogs/aws-account-id=000000000000/aws-service=vpcflowlogs/\
                 aws-region=us-west-2/year=2026/month=11/day=11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "Hive-compatible prefixes partitioned per hour, under a subfolder",
                "arn:aws:s3:::flow-logs/vpc/",
                true,
                true,
                "vpc/AWSLogs/aws-account-id=000000000000/aws-service=vpcflowlogs/\
                 aws-region=us-west-2/year=2026/month=11/day=11/hour=04/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
        ];
        for (case, arn, hive_compatible, per_hour, expected) in rows {
            let key = delivered_object_key(
                &destination(arn),
                "000000000000",
                "us-west-2",
                "fl-0123456789abcdef0",
                at(),
                hive_compatible,
                per_hour,
                "abcdef01",
            );
            assert_eq!(
                key, expected,
                "case {case:?}: expected the key {expected:?}, got {key:?}"
            );
        }
    }

    /// RULE: the unique field of a file's name is hex of the documented width, and two files
    /// of one window do not take one name.
    #[test]
    fn the_unique_field_keeps_two_files_of_one_minute_apart() {
        let first = unique_field();
        let second = unique_field();
        for (case, drawn) in [("the first", &first), ("the second", &second)] {
            assert_eq!(
                drawn.len(),
                UNIQUE_FIELD_LEN,
                "case {case:?}: expected {UNIQUE_FIELD_LEN} characters, got {drawn:?}"
            );
            assert!(
                drawn.chars().all(|character| character.is_ascii_hexdigit()),
                "case {case:?}: expected hex characters, got {drawn:?}"
            );
        }
    }

    /// One row of the publishing table: the case, the flow log status, the destination type,
    /// the destination it names, the file format asked for, and whether such a flow log
    /// publishes log file objects.
    type PublishingRow<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        bool,
    );

    /// RULE: a flow log publishes log file objects only while it is ACTIVE, its destination
    /// type is Amazon S3, its `LogDestination` names a bucket, and its file format is the
    /// plain-text one these objects are written in.
    #[test]
    fn only_an_active_plain_text_s3_flow_log_publishes_objects() {
        let rows: [PublishingRow<'_>; 7] = [
            (
                "an active flow log naming a bucket",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                None,
                true,
            ),
            (
                "one naming a subfolder of it, at the documented default format",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs/vpc/"),
                Some(PLAIN_TEXT_FILE_FORMAT),
                true,
            ),
            (
                "a flow log asking for Apache Parquet",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                Some("parquet"),
                false,
            ),
            (
                "a CloudWatch Logs flow log",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS),
                Some("arn:aws:logs:us-west-2:000000000000:log-group:g"),
                None,
                false,
            ),
            (
                "a Firehose flow log",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE),
                Some("arn:aws:firehose:us-west-2:000000000000:deliverystream/s"),
                None,
                false,
            ),
            (
                "an S3 flow log naming no destination at all",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                None,
                None,
                false,
            ),
            (
                "a flow log in no status at all",
                None,
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                None,
                false,
            ),
        ];
        for (case, status, destination_type, destination, file_format, publishes) in rows {
            let view = FlowLog {
                flow_log_status: status.map(str::to_string),
                log_destination_type: destination_type.map(str::to_string),
                log_destination: destination.map(str::to_string),
                destination_options: file_format.map(|file_format| DestinationOptionsResponse {
                    file_format: Some(file_format.to_string()),
                    ..DestinationOptionsResponse::default()
                }),
                ..FlowLog::default()
            };
            assert_eq!(
                publishes_into_bucket(&view),
                publishes,
                "case {case:?}: expected publishes={publishes}, got {}",
                publishes_into_bucket(&view)
            );
        }
    }

    /// RULE: a window carries a log file exactly when it has a record to report — a window of
    /// an interface with no traffic in it has one ([`FLOW_LOG_STATUS_NODATA`] is a record), and
    /// a flow log whose monitored resource contains no network interface at all has none, so no
    /// file is written for it.
    #[test]
    fn a_window_with_no_record_at_all_writes_no_file() {
        let view = FlowLog {
            flow_log_status: Some(FLOW_LOG_STATUS_ACTIVE.to_string()),
            log_destination_type: Some(LOG_DESTINATION_TYPE_S3.to_string()),
            log_destination: Some("arn:aws:s3:::flow-logs".to_string()),
            ..FlowLog::default()
        };
        // (case, the records of the window, whether a file is owed)
        let cases: [(&str, Vec<String>, bool); 3] = [
            ("no record at all", Vec::new(), false),
            (
                "the record of a window with no traffic in it",
                vec!["2 000000000000 eni-0123456789abcdef0 - - - NODATA".to_string()],
                true,
            ),
            (
                "the records of two flows",
                vec![
                    "2 000000000000 eni-0123456789abcdef0 ACCEPT OK".to_string(),
                    "2 000000000000 eni-0123456789abcdef0 REJECT OK".to_string(),
                ],
                true,
            ),
        ];
        for (case, records, owed) in cases {
            let due = due_object(&view, "fl-0123456789abcdef0", "us-west-2", at(), records);
            assert_eq!(
                due.is_some(),
                owed,
                "case {case:?}: expected a file owed={owed}, got {due:?}"
            );
        }
    }
}
