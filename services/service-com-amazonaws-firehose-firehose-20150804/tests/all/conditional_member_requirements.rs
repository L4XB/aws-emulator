// SPDX-License-Identifier: CC0-1.0

//! The members a destination configuration cannot leave out once it turns a feature ON, over
//! the real `awsJson1_1` wire.
//!
//! The rule under test: where the model states a member's requiredness in PROSE — because it
//! holds only when another member of the same block turns the feature on — Firehose judges it
//! while the configuration is being submitted and refuses `InvalidArgumentException` (HTTP
//! 400) a configuration that broke it, so the create that carried one registers no stream and
//! the update that carried one leaves the destination and the version it had. The two
//! requirements of that class this service writes:
//!
//! * "This value is required if CloudWatch logging is enabled"
//!   (`smithy_query(query="shape",shape="CloudWatchLoggingOptions")`, stated for both
//!   `LogGroupName` and `LogStreamName`);
//! * "This parameter is required if `Enabled` is set to true"
//!   (`smithy_query(query="shape",shape="DataFormatConversionConfiguration")`, stated for
//!   `SchemaConfiguration`, `InputFormatConfiguration` and `OutputFormatConfiguration`).
//!
//! Each table row is one input the rule generalises over — which member is left out, which
//! destination kind carries the block, whether the block is the destination's own or the one
//! on a nested Amazon S3 location, whether the feature is on, off or left to its documented
//! default, and whether the member is absent or carries a value that names nothing — and the
//! recorded cases are rows of them. The harness is the lifecycle suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// What Firehose states over an enabled CloudWatch logging block naming no log group, and the
/// same sentence for the log stream. Fixed text: nothing of the request is interpolated.
const LOG_GROUP_REQUIRED: &str =
    "CloudWatch Log Group Name is required if CloudWatch Logging is enabled";
const LOG_STREAM_REQUIRED: &str =
    "CloudWatch Log Stream Name is required if CloudWatch Logging is enabled";

/// What it states over an in-force conversion missing one of the three members it is performed
/// with: the sentence names the absent member and nothing else.
fn must_not_be_null(member: &str) -> String {
    format!("{member} must not be null")
}

/// The log group and log stream a well-formed block names.
const LOG_GROUP: &str = "/aws/kinesisfirehose/demo";
const LOG_STREAM: &str = "S3Delivery";

/// A `SchemaConfiguration` binding a conversion to a Glue table.
fn schema_configuration() -> Value {
    json!({
        "RoleARN": ROLE_ARN,
        "DatabaseName": "analytics",
        "TableName": "events",
        "Region": crate::delivery_stream_lifecycle::REGION,
    })
}

/// The deserializer half of a conversion.
fn input_format() -> Value {
    json!({ "Deserializer": { "OpenXJsonSerDe": {} } })
}

/// The serializer half of it.
fn output_format() -> Value {
    json!({ "Serializer": { "ParquetSerDe": {} } })
}

/// One create the rule judges: the destination it carries, and the refusal it earns (`None`
/// for a configuration Firehose holds).
struct Case {
    case: &'static str,
    /// The `CreateDeliveryStream` member the destination is declared under.
    member: &'static str,
    config: Value,
    refusal: Option<String>,
}

/// The CloudWatch logging rows.
///
/// They differ along what the rule generalises over: which of the two names is left out, which
/// destination kind carries the block, whether it is the destination's own block or the one on
/// the nested Amazon S3 location that kind delivers or backs up through, whether the block is
/// enabled, disabled or silent about it, and whether a name is absent or carries the empty
/// value both members' own patterns admit.
fn logging_cases() -> Vec<Case> {
    vec![
        Case {
            case: "logging enabled on an extended Amazon S3 destination naming no log group",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": { "Enabled": true, "LogStreamName": LOG_STREAM },
            }),
            refusal: Some(LOG_GROUP_REQUIRED.to_string()),
        },
        Case {
            case: "logging enabled on a plain Amazon S3 destination naming no log stream",
            member: "S3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": { "Enabled": true, "LogGroupName": LOG_GROUP },
            }),
            refusal: Some(LOG_STREAM_REQUIRED.to_string()),
        },
        Case {
            case: "logging enabled naming neither: the group is the first name required",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": { "Enabled": true },
            }),
            refusal: Some(LOG_GROUP_REQUIRED.to_string()),
        },
        Case {
            case: "logging enabled with an empty log group, which names no group",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": {
                    "Enabled": true,
                    "LogGroupName": "",
                    "LogStreamName": LOG_STREAM,
                },
            }),
            refusal: Some(LOG_GROUP_REQUIRED.to_string()),
        },
        Case {
            case: "logging enabled with an empty log stream, which names no stream",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": {
                    "Enabled": true,
                    "LogGroupName": LOG_GROUP,
                    "LogStreamName": "",
                },
            }),
            refusal: Some(LOG_STREAM_REQUIRED.to_string()),
        },
        Case {
            case: "a Redshift destination's own block, enabled and naming no log group",
            member: "RedshiftDestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "ClusterJDBCURL":
                    "jdbc:redshift://example.abc123.us-west-2.redshift.amazonaws.com:5439/dev",
                "CopyCommand": { "DataTableName": "events" },
                "Username": "analytics",
                "Password": "sup3r-secret-pw",
                "S3Configuration": s3_configuration(),
                "CloudWatchLoggingOptions": { "Enabled": true, "LogStreamName": LOG_STREAM },
            }),
            refusal: Some(LOG_GROUP_REQUIRED.to_string()),
        },
        Case {
            case: "the NESTED Amazon S3 location of a Splunk destination, naming no log stream",
            member: "SplunkDestinationConfiguration",
            config: json!({
                "HECEndpoint": "https://splunk.example.com:8088",
                "HECEndpointType": "Event",
                "HECToken": "hec-token",
                "S3Configuration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "CloudWatchLoggingOptions": { "Enabled": true, "LogGroupName": LOG_GROUP },
                },
            }),
            refusal: Some(LOG_STREAM_REQUIRED.to_string()),
        },
        Case {
            case: "the S3 BACKUP location of an extended Amazon S3 destination, naming no group",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "S3BackupMode": "Enabled",
                "S3BackupConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                    "CloudWatchLoggingOptions": { "Enabled": true, "LogStreamName": LOG_STREAM },
                },
            }),
            refusal: Some(LOG_GROUP_REQUIRED.to_string()),
        },
        // --- what the rule admits: logging that is not enabled gates neither name, and an
        // enabled block that names both is the configuration the requirement asks for.
        Case {
            case: "logging explicitly disabled, naming neither",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": { "Enabled": false },
            }),
            refusal: None,
        },
        Case {
            case: "a block that names a group but not whether logging is on",
            member: "ExtendedS3DestinationConfiguration",
            config: json!({
                "RoleARN": ROLE_ARN,
                "BucketARN": BUCKET_ARN,
                "CloudWatchLoggingOptions": { "LogGroupName": LOG_GROUP },
            }),
            refusal: None,
        },
        Case {
            case: "no logging block at all",
            member: "S3DestinationConfiguration",
            config: s3_configuration(),
            refusal: None,
        },
        Case {
            case: "an HTTP endpoint destination logging into a group and a stream it names",
            member: "HttpEndpointDestinationConfiguration",
            config: json!({
                "EndpointConfiguration": { "Url": "https://example.com/firehose" },
                "S3Configuration": s3_configuration(),
                "CloudWatchLoggingOptions": {
                    "Enabled": true,
                    "LogGroupName": LOG_GROUP,
                    "LogStreamName": LOG_STREAM,
                },
            }),
            refusal: None,
        },
    ]
}

/// The format-conversion rows: one per member the requirement is stated for, the member left
/// out while the other two are supplied, plus the forms of `Enabled` the requirement turns on
/// and off.
fn conversion_cases() -> Vec<Case> {
    /// An extended Amazon S3 destination carrying `conversion`.
    fn converting(conversion: Value) -> Value {
        json!({
            "RoleARN": ROLE_ARN,
            "BucketARN": BUCKET_ARN,
            "DataFormatConversionConfiguration": conversion,
        })
    }
    let member = "ExtendedS3DestinationConfiguration";
    vec![
        Case {
            case: "conversion enabled with no InputFormatConfiguration",
            member,
            config: converting(json!({
                "Enabled": true,
                "SchemaConfiguration": schema_configuration(),
                "OutputFormatConfiguration": output_format(),
            })),
            refusal: Some(must_not_be_null("InputFormatConfiguration")),
        },
        Case {
            case: "conversion enabled with no OutputFormatConfiguration",
            member,
            config: converting(json!({
                "Enabled": true,
                "SchemaConfiguration": schema_configuration(),
                "InputFormatConfiguration": input_format(),
            })),
            refusal: Some(must_not_be_null("OutputFormatConfiguration")),
        },
        Case {
            case: "conversion enabled with no SchemaConfiguration",
            member,
            config: converting(json!({
                "Enabled": true,
                "InputFormatConfiguration": input_format(),
                "OutputFormatConfiguration": output_format(),
            })),
            refusal: Some(must_not_be_null("SchemaConfiguration")),
        },
        Case {
            // "Defaults to true", so a block that says nothing about `Enabled` converts.
            case: "a conversion silent about Enabled, with no InputFormatConfiguration",
            member,
            config: converting(json!({
                "SchemaConfiguration": schema_configuration(),
                "OutputFormatConfiguration": output_format(),
            })),
            refusal: Some(must_not_be_null("InputFormatConfiguration")),
        },
        Case {
            case: "a conversion carried but disabled, naming none of the three",
            member,
            config: converting(json!({ "Enabled": false })),
            refusal: None,
        },
        Case {
            case: "a conversion enabled with all three members",
            member,
            config: converting(json!({
                "Enabled": true,
                "SchemaConfiguration": schema_configuration(),
                "InputFormatConfiguration": input_format(),
                "OutputFormatConfiguration": output_format(),
            })),
            refusal: None,
        },
    ]
}

/// That the name `stream` is registered nowhere: the describe of it resolves no stream and no
/// listing carries it.
async fn registers_nothing(emulator: &Emulator, stream: &str, case: &str) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        (status, error_code(&described).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: a refused create must register nothing, got {described:?}"
    );
    let (status, listed) = emulator.call("ListDeliveryStreams", json!({})).await;
    assert_eq!(status, 200, "case {case:?}: the listing got {listed:?}");
    let names = listed["DeliveryStreamNames"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !names.contains(&json!(stream)),
        "case {case:?}: {stream:?} must be in no listing, got {names:?}"
    );
}

/// Run one table: create the row's destination and assert what it answered.
async fn assert_cases(cases: Vec<Case>, prefix: &str) {
    let emulator = Emulator::new();
    for (ordinal, case) in cases.into_iter().enumerate() {
        let stream = format!("{prefix}-{ordinal}");
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[case.member] = case.config;
        let (status, answered) = emulator.call("CreateDeliveryStream", request).await;
        match case.refusal.as_deref() {
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: the create must be refused, got {answered:?}",
                    case.case
                );
                assert_eq!(
                    error_code(&answered),
                    "InvalidArgumentException",
                    "case {:?}: expected InvalidArgumentException, got {answered:?}",
                    case.case
                );
                let message = error_message(&answered);
                assert_eq!(
                    message, expected,
                    "case {:?}: expected {expected:?}, got {message:?}",
                    case.case
                );
                registers_nothing(&emulator, &stream, case.case).await;
            }
            None => assert_eq!(
                status, 200,
                "case {:?}: the create must be served, got {answered:?}",
                case.case
            ),
        }
    }
}

#[tokio::test]
async fn a_create_whose_cloudwatch_logging_is_enabled_names_the_group_and_the_stream() {
    assert_cases(logging_cases(), "logging-required").await;
}

#[tokio::test]
async fn a_create_whose_format_conversion_is_in_force_carries_the_members_it_runs_with() {
    assert_cases(conversion_cases(), "conversion-required").await;
}

/// The `DeliveryStreamDescription` of `stream`.
async fn describe(emulator: &Emulator, stream: &str) -> Value {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "describe {stream}: got {described:?}");
    described["DeliveryStreamDescription"].clone()
}

/// Apply `update` to the sole destination of `stream`, at the version it currently reports.
async fn update(emulator: &Emulator, stream: &str, update: Value) -> (u16, Value) {
    let description = describe(emulator, stream).await;
    let request = json!({
        "DeliveryStreamName": stream,
        "CurrentDeliveryStreamVersionId": description["VersionId"].as_str().unwrap_or_default(),
        "DestinationId":
            description["Destinations"][0]["DestinationId"].as_str().unwrap_or_default(),
        "ExtendedS3DestinationUpdate": update,
    });
    emulator.call("UpdateDestination", request).await
}

/// The same rule on the UPDATE path, where the block the destination ends up with is what is
/// judged: a supplied `CloudWatchLoggingOptions` stands for the whole channel, so an update
/// that turns logging on while naming only one of the two names is refused and the stream keeps
/// the destination — and the version — it had.
#[tokio::test]
async fn an_update_that_enables_cloudwatch_logging_names_the_group_and_the_stream() {
    let emulator = Emulator::new();
    let stream = "logging-update";
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "raw/",
                },
            }),
        )
        .await;
    assert_eq!(status, 200, "the create got {created:?}");
    emulator.await_active(stream).await;

    let logging = |description: &Value| {
        description["Destinations"][0]["ExtendedS3DestinationDescription"]
            ["CloudWatchLoggingOptions"]
            .clone()
    };
    let before = describe(&emulator, stream).await;

    // An update enabling logging without naming the stream to write to: refused, and it
    // consumes neither the version the caller holds nor the destination in force.
    for (case, supplied, expected) in [
        (
            "the group named and the stream left out",
            json!({ "Enabled": true, "LogGroupName": LOG_GROUP }),
            LOG_STREAM_REQUIRED,
        ),
        (
            "the stream named and the group left out",
            json!({ "Enabled": true, "LogStreamName": LOG_STREAM }),
            LOG_GROUP_REQUIRED,
        ),
    ] {
        let (status, refused) = update(
            &emulator,
            stream,
            json!({ "CloudWatchLoggingOptions": supplied }),
        )
        .await;
        assert_eq!(status, 400, "case {case:?}: got {refused:?}");
        assert_eq!(
            error_code(&refused),
            "InvalidArgumentException",
            "case {case:?}: got {refused:?}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let after = describe(&emulator, stream).await;
        assert_eq!(
            after["VersionId"], before["VersionId"],
            "case {case:?}: a refused update mints no version, got {after:?}"
        );
        assert_eq!(
            logging(&after),
            logging(&before),
            "case {case:?}: the destination in force is unchanged, got {after:?}"
        );
    }

    // An update naming both IS applied, and what it wrote is what every later read reports.
    let (status, applied) = update(
        &emulator,
        stream,
        json!({
            "CloudWatchLoggingOptions": {
                "Enabled": true,
                "LogGroupName": LOG_GROUP,
                "LogStreamName": LOG_STREAM,
            },
        }),
    )
    .await;
    assert_eq!(status, 200, "the complete update got {applied:?}");
    let settled = describe(&emulator, stream).await;
    assert_eq!(
        logging(&settled),
        json!({
            "Enabled": true,
            "LogGroupName": LOG_GROUP,
            "LogStreamName": LOG_STREAM,
        }),
        "the applied block is what a read sees, got {settled:?}"
    );
    assert_ne!(
        settled["VersionId"], before["VersionId"],
        "an applied update mints a version, got {settled:?}"
    );

    // And the block is replaced WHOLE rather than merged member by member: an update naming
    // only the group leaves the stored stream name out of the channel it asks for, so it is
    // refused even though a stream name is in force.
    let (status, refused) = update(
        &emulator,
        stream,
        json!({ "CloudWatchLoggingOptions": { "Enabled": true, "LogGroupName": LOG_GROUP } }),
    )
    .await;
    assert_eq!(status, 400, "the partial re-enable got {refused:?}");
    let message = error_message(&refused);
    assert_eq!(
        message, LOG_STREAM_REQUIRED,
        "expected {LOG_STREAM_REQUIRED:?}, got {message:?}"
    );
    let after = describe(&emulator, stream).await;
    assert_eq!(
        after["VersionId"], settled["VersionId"],
        "a refused update mints no version, got {after:?}"
    );
}

/// The same on the update path for format conversion: an update that turns conversion on over a
/// destination holding none of the three members it is performed with is refused, and the
/// version it was conditional on is still the one in force.
#[tokio::test]
async fn an_update_that_enables_format_conversion_carries_the_members_it_runs_with() {
    let emulator = Emulator::new();
    let stream = "conversion-update";
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "raw/",
                },
            }),
        )
        .await;
    assert_eq!(status, 200, "the create got {created:?}");
    emulator.await_active(stream).await;
    let before = describe(&emulator, stream).await;

    let (status, refused) = update(
        &emulator,
        stream,
        json!({ "DataFormatConversionConfiguration": { "Enabled": true } }),
    )
    .await;
    assert_eq!(status, 400, "the bare enable got {refused:?}");
    let expected = must_not_be_null("SchemaConfiguration");
    let message = error_message(&refused);
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in {refused:?}"
    );
    let after = describe(&emulator, stream).await;
    assert_eq!(
        after["VersionId"], before["VersionId"],
        "a refused update mints no version, got {after:?}"
    );

    // The update that carries all three is applied, and the conversion it wrote reads back.
    let (status, applied) = update(
        &emulator,
        stream,
        json!({
            "DataFormatConversionConfiguration": {
                "Enabled": true,
                "SchemaConfiguration": schema_configuration(),
                "InputFormatConfiguration": input_format(),
                "OutputFormatConfiguration": output_format(),
            },
        }),
    )
    .await;
    assert_eq!(status, 200, "the complete update got {applied:?}");
    let settled = describe(&emulator, stream).await;
    let conversion = &settled["Destinations"][0]["ExtendedS3DestinationDescription"]
        ["DataFormatConversionConfiguration"];
    assert_eq!(
        conversion["Enabled"],
        json!(true),
        "the applied conversion is in force, got {settled:?}"
    );
    assert_eq!(
        conversion["SchemaConfiguration"]["TableName"],
        json!("events"),
        "the applied schema binding is what a read sees, got {settled:?}"
    );
}
