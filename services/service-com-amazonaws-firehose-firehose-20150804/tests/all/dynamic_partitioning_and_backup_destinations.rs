// SPDX-License-Identifier: CC0-1.0

//! Two cross-member rules a destination configuration has to satisfy before Firehose holds
//! it, over the real `awsJson1_1` wire.
//!
//! The rules under test, each refused `InvalidArgumentException` (HTTP 400) so that nothing
//! is registered under the name the create asked for:
//!
//! * dynamic partitioning splits a buffer by a key derived per record and names each object
//!   it writes by that key, so a destination whose `DynamicPartitioningConfiguration` is
//!   enabled carries an object-key `Prefix` deriving at least one partition key of the record
//!   (`!{partitionKeyFromQuery:...}` / `!{partitionKeyFromLambda:...}`); a prefix carrying
//!   none — the prefix a request leaves out included — names one object key for every
//!   partition the records were split into;
//! * a destination whose Amazon S3 record backup is turned on configures the location that
//!   backup is written to: for the two kinds whose backup location is a member beside the
//!   destination's own target (`ExtendedS3DestinationConfiguration$S3BackupConfiguration`,
//!   `RedshiftDestinationConfiguration$S3BackupConfiguration`, both optional beside an
//!   `S3BackupMode` of `["Disabled", "Enabled"]` — `smithy_query(query="shape",
//!   shape="ExtendedS3DestinationConfiguration,RedshiftDestinationConfiguration,\
//!   S3BackupMode")`), a mode that asks for the backup needs that member.
//!
//! Each table row is one input the rule generalises over — the prefix rows differ along the
//! FORM of the prefix (absent, empty, static, each namespace of the expression language that
//! derives no partition, and each of the two that do), the backup rows along the mode and the
//! destination kind — and the recorded cases are rows of them. The harness is the lifecycle
//! suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    at, error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, REGION, ROLE_ARN,
};

/// What Firehose states over a destination that partitions dynamically out of a prefix that
/// derives no partition from the record. Fixed text: nothing of the request is interpolated.
const UNPARTITIONED_PREFIX: &str =
    "S3 Prefix should contain Dynamic Partitioning namespaces when Dynamic Partitioning is \
     enabled";

/// What it states over a destination that turns its Amazon S3 backup on while configuring no
/// location for it. Fixed text as well.
const BACKUP_WITHOUT_A_DESTINATION: &str =
    "S3 backup destination configuration is required when enabling S3 backup.";

/// The error output prefix a destination whose own prefix carries expressions needs: a record
/// whose expressions could not be resolved has somewhere else to go, and the prefix it goes
/// under reports why it is there.
const ERROR_OUTPUT_PREFIX: &str = "errors/!{firehose:error-output-type}/";

/// The buffer dynamic partitioning needs, at the floors it raises both hints to, so every row
/// of the prefix table is decided by its prefix alone.
fn partitioning_hints() -> Value {
    json!({ "SizeInMBs": 64, "IntervalInSeconds": 60 })
}

/// An `ExtendedS3DestinationConfiguration` carrying `prefix` as its object-key prefix (left
/// out altogether for `None`) and dynamic partitioning as `partitioning` says.
fn extended_s3(prefix: Option<&str>, partitioning: Option<bool>) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": BUCKET_ARN,
        "ErrorOutputPrefix": ERROR_OUTPUT_PREFIX,
        "BufferingHints": partitioning_hints(),
    });
    if let Some(prefix) = prefix {
        config["Prefix"] = json!(prefix);
    }
    if let Some(enabled) = partitioning {
        config["DynamicPartitioningConfiguration"] = json!({ "Enabled": enabled });
    }
    config
}

/// Create a stream whose sole destination is `config`, submitted at `member`.
async fn create(emulator: &Emulator, stream: &str, member: &str, config: Value) -> (u16, Value) {
    emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": "DirectPut",
                member: config,
            }),
        )
        .await
}

/// That the refusal `answer` is the argument fault `expected` words, and that the name
/// `stream` is registered nowhere: the describe of it resolves no stream.
///
/// `answer` is the `(status, body)` pair the create was answered with.
async fn refused(
    emulator: &Emulator,
    stream: &str,
    case: &str,
    answer: &(u16, Value),
    expected: &str,
) {
    let (status, answered) = answer;
    assert_eq!(
        *status, 400,
        "case {case:?}: the create must be refused, got {answered:?}"
    );
    assert_eq!(
        error_code(answered),
        "InvalidArgumentException",
        "case {case:?}: expected InvalidArgumentException, got {answered:?}"
    );
    assert_eq!(
        error_message(answered),
        expected,
        "case {case:?}: expected {expected:?}, got {answered:?}"
    );
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the describe of the refused name must be refused, got {described:?}"
    );
    assert_eq!(
        error_code(&described),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {described:?}"
    );
}

#[tokio::test]
async fn dynamic_partitioning_needs_a_prefix_that_derives_a_partition() {
    let emulator = Emulator::new();

    // (case, the prefix the request supplied, whether partitioning is enabled, refused)
    let rows: &[(&str, Option<&str>, Option<bool>, bool)] = &[
        ("no prefix member at all", None, Some(true), true),
        ("the empty prefix", Some(""), Some(true), true),
        ("a static prefix", Some("raw/"), Some(true), true),
        (
            "a prefix partitioned by arrival time alone",
            Some("y=!{timestamp:yyyy}/"),
            Some(true),
            true,
        ),
        (
            "a prefix carrying the per-object value Firehose supplies",
            Some("raw/!{firehose:random-string}/"),
            Some(true),
            true,
        ),
        (
            "a key a metadata-extraction query derived",
            Some("dept=!{partitionKeyFromQuery:dept}/"),
            Some(true),
            false,
        ),
        (
            "a key a data transformation returned",
            Some("dept=!{partitionKeyFromLambda:dept}/"),
            Some(true),
            false,
        ),
        (
            "both kinds of key, beside a timestamp",
            Some("!{timestamp:yyyy}/!{partitionKeyFromQuery:d}/!{partitionKeyFromLambda:t}/"),
            Some(true),
            false,
        ),
        (
            "a static prefix with partitioning carried but disabled",
            Some("raw/"),
            Some(false),
            false,
        ),
        (
            "a static prefix with no partitioning member at all",
            Some("raw/"),
            None,
            false,
        ),
        ("no prefix and no partitioning member", None, None, false),
    ];

    for (ordinal, (case, prefix, partitioning, is_refused)) in rows.iter().enumerate() {
        let stream = format!("partition-prefix-{ordinal}");
        let (status, answered) = create(
            &emulator,
            &stream,
            "ExtendedS3DestinationConfiguration",
            extended_s3(*prefix, *partitioning),
        )
        .await;

        if *is_refused {
            refused(
                &emulator,
                &stream,
                case,
                &(status, answered),
                UNPARTITIONED_PREFIX,
            )
            .await;
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {answered:?}"
        );
        // And the admitted prefix is the one a later read sees.
        emulator.await_active(&stream).await;
        let (status, described) = emulator
            .call(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": &stream }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: the describe got {described:?}");
        let reported = at(&described, "DeliveryStreamDescription/Destinations")[0]
            ["ExtendedS3DestinationDescription"]["Prefix"]
            .clone();
        // A prefix the create left out is reported by no description member of its own.
        let expected = prefix.map_or(Value::Null, |prefix| json!(prefix));
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the admitted prefix {expected:?} to be read back, \
             got {reported:?}"
        );
    }
}

/// One backup case: the destination kind, the member it travels at, the member a describe
/// reports it at, and the configuration it carries under `mode` with or without a backup
/// location.
type BackupCase = (&'static str, &'static str, &'static str, Value);

fn backup_destinations(mode: Option<&str>, location: bool) -> Vec<BackupCase> {
    let mut extended = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": BUCKET_ARN,
        "Prefix": "raw/",
    });
    let cluster_url = format!(
        "jdbc:redshift://example-cluster.abc123.{REGION}.redshift.amazonaws.com:5439/dev"
    );
    let mut redshift = json!({
        "RoleARN": ROLE_ARN,
        "ClusterJDBCURL": cluster_url,
        "CopyCommand": { "DataTableName": "events" },
        "Username": "analytics",
        "Password": "sup3r-secret-pw",
        "S3Configuration": s3_configuration(),
    });
    if let Some(mode) = mode {
        extended["S3BackupMode"] = json!(mode);
        redshift["S3BackupMode"] = json!(mode);
    }
    if location {
        extended["S3BackupConfiguration"] = s3_configuration();
        redshift["S3BackupConfiguration"] = s3_configuration();
    }
    vec![
        (
            "an extended Amazon S3 destination",
            "ExtendedS3DestinationConfiguration",
            "ExtendedS3DestinationDescription",
            extended,
        ),
        (
            "an Amazon Redshift destination",
            "RedshiftDestinationConfiguration",
            "RedshiftDestinationDescription",
            redshift,
        ),
    ]
}

#[tokio::test]
async fn an_s3_backup_that_is_turned_on_needs_a_location_to_write_to() {
    let emulator = Emulator::new();

    // (case, the mode the request named, whether it configured a backup location, refused).
    // The modes are the values `S3BackupMode` / `RedshiftS3BackupMode` declare, plus the
    // member left out altogether.
    let rows: &[(&str, Option<&str>, bool, bool)] = &[
        (
            "the backup turned on with no location",
            Some("Enabled"),
            false,
            true,
        ),
        (
            "the backup turned on beside its location",
            Some("Enabled"),
            true,
            false,
        ),
        (
            "the backup disabled, with no location",
            Some("Disabled"),
            false,
            false,
        ),
        (
            "the backup disabled beside a location",
            Some("Disabled"),
            true,
            false,
        ),
        ("no backup mode at all", None, false, false),
        ("no backup mode beside a location", None, true, false),
    ];

    for (ordinal, (value_case, mode, location, is_refused)) in rows.iter().enumerate() {
        for (kind, member, described_at, config) in backup_destinations(*mode, *location) {
            let case = format!("{kind} with {value_case}");
            let stream = format!("backup-{ordinal}-{member}");
            let (status, answered) = create(&emulator, &stream, member, config).await;

            if *is_refused {
                refused(
                    &emulator,
                    &stream,
                    &case,
                    &(status, answered),
                    BACKUP_WITHOUT_A_DESTINATION,
                )
                .await;
                continue;
            }

            assert_eq!(
                status, 200,
                "case {case:?}: the create must be served, got {answered:?}"
            );
            // And a stream whose backup Firehose admitted reports the mode it was created
            // with, so the admitted pair is the one a later read sees.
            emulator.await_active(&stream).await;
            let (status, described) = emulator
                .call(
                    "DescribeDeliveryStream",
                    json!({ "DeliveryStreamName": &stream }),
                )
                .await;
            assert_eq!(status, 200, "case {case:?}: the describe got {described:?}");
            let description = at(&described, "DeliveryStreamDescription/Destinations")[0]
                [described_at]
                .clone();
            assert_eq!(
                description["S3BackupMode"],
                json!(mode.unwrap_or("Disabled")),
                "case {case:?}: expected the admitted backup mode to be read back, \
                 got {description:?}"
            );
        }
    }
}
