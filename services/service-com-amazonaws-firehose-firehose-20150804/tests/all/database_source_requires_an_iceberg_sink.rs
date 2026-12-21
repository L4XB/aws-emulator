// SPDX-License-Identifier: CC0-1.0

//! The destination a stream fed by a DATABASE delivers to, over the real `awsJson1_1` wire.
//!
//! The rule under test: a Firehose stream whose records come from a database endpoint
//! (`DeliveryStreamType` `DatabaseAsSource`, configured by the `DatabaseSourceConfiguration`
//! whose `Type` is one of `MySQL` and `PostgreSQL` —
//! `smithy_query(query="shape",shape="DatabaseType")`) delivers to Apache Iceberg Tables and to
//! nothing else, so a create that configures that source while naming no
//! `IcebergDestinationConfiguration` is refused `InvalidArgumentException` (HTTP 400) for the
//! SINK it lacks — before, and instead of, the arity rule over how many destination
//! configurations it supplied. The sentence names the destination configuration such a stream
//! requires and nothing the request carried, so both documented engines reach the same refusal
//! and an engine outside the enum is told apart from them by the boundary that owns the enum.
//!
//! Each table row is one input the rule generalises over — the engine the source names, which
//! destination the create supplied instead (another kind, none, or more than one), the stream
//! type that is NOT a database source, and the create that carries the Iceberg sink and is
//! served. The harness is the lifecycle suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    at, error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, REGION, ROLE_ARN,
};

/// What Firehose states over a database-sourced create naming no Apache Iceberg destination:
/// wholly fixed text.
const ICEBERG_SINK_REQUIRED: &str =
    "IcebergDestinationConfiguration must be specified for Database as Source.";

/// The `DeliveryStreamType` whose records come from a database endpoint.
const DATABASE_AS_SOURCE: &str = "DatabaseAsSource";

/// A `DatabaseSourceConfiguration` reading `engine`, with every `@required` member of it
/// (`smithy_query(query="shape",shape="DatabaseSourceConfiguration")`).
fn database_source(engine: &str) -> Value {
    json!({
        "Type": engine,
        "Endpoint": "db.example.internal",
        "Port": 3306,
        "SSLMode": "Enabled",
        "Databases": { "Include": ["sales"] },
        "Tables": { "Include": ["orders"] },
        "SnapshotWatermarkTable": "sales.firehose_watermark",
        "DatabaseSourceAuthenticationConfiguration": {
            "SecretsManagerConfiguration": {
                "SecretARN":
                    format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:db-credentials"),
                "RoleARN": ROLE_ARN,
                "Enabled": true,
            },
        },
        "DatabaseSourceVPCConfiguration": {
            "VpcEndpointServiceName": "com.amazonaws.vpce.us-west-2.vpce-svc-01234567890abcdef",
        },
    })
}

/// An `IcebergDestinationConfiguration` with every `@required` member of it
/// (`smithy_query(query="shape",shape="IcebergDestinationConfiguration")`) and the single
/// default destination table a destination that routes no record per processor needs.
///
/// It creates its destination tables ITSELF ("the configuration to enable automatic table
/// creation", for which `CatalogConfiguration$WarehouseLocation` is configured), so the create
/// needs no table to be in the Data Catalog yet — what these cases are about is the SINK the
/// source requires, not the catalog read beside it.
fn iceberg_destination() -> Value {
    json!({
        "RoleARN": ROLE_ARN,
        "CatalogConfiguration": {
            "CatalogARN": format!("arn:aws:glue:{REGION}:000000000000:catalog"),
            "WarehouseLocation": "s3://demo-bucket/warehouse/",
        },
        "TableCreationConfiguration": { "Enabled": true },
        "S3Configuration": s3_configuration(),
        "DestinationTableConfigurationList": [{
            "DestinationDatabaseName": "sales",
            "DestinationTableName": "orders",
        }],
    })
}

/// One create: the whole request beside the stream's name, and what Firehose must answer it.
struct Case {
    case: &'static str,
    request: Value,
    /// The refusal the create earns, or `None` for a create Firehose serves.
    refusal: Option<String>,
}

/// A create of a sourced stream whose own source configuration is absent states which
/// configuration that type is fed by, which is the fault answered BEFORE the sink.
fn mandatory_source(configuration: &str, stream_type: &str) -> String {
    format!("{configuration} is mandatory for {stream_type} stream type.")
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a MySQL source delivering to an extended Amazon S3 destination",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("MySQL"),
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "raw/",
                },
            }),
            refusal: Some(ICEBERG_SINK_REQUIRED.to_string()),
        },
        Case {
            case: "a PostgreSQL source delivering to a plain Amazon S3 destination",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("PostgreSQL"),
                "S3DestinationConfiguration": s3_configuration(),
            }),
            refusal: Some(ICEBERG_SINK_REQUIRED.to_string()),
        },
        Case {
            // The sink rule is answered ahead of the arity rule, so the caller is told which
            // destination configuration the source needs rather than how many it supplied.
            case: "a MySQL source naming no destination configuration at all",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("MySQL"),
            }),
            refusal: Some(ICEBERG_SINK_REQUIRED.to_string()),
        },
        Case {
            case: "a PostgreSQL source naming two destination configurations, neither Iceberg",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("PostgreSQL"),
                "S3DestinationConfiguration": s3_configuration(),
                "SplunkDestinationConfiguration": {
                    "HECEndpoint": "https://splunk.example.com:8088",
                    "HECEndpointType": "Event",
                    "HECToken": "hec-token",
                    "S3Configuration": s3_configuration(),
                },
            }),
            refusal: Some(ICEBERG_SINK_REQUIRED.to_string()),
        },
        Case {
            // The SOURCE is still resolved first: a type whose own source configuration is
            // absent has nothing to be fed by, whatever it would have delivered to.
            case: "the database type declared with no DatabaseSourceConfiguration",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "S3DestinationConfiguration": s3_configuration(),
            }),
            refusal: Some(mandatory_source(
                "DatabaseSourceConfiguration",
                DATABASE_AS_SOURCE,
            )),
        },
        Case {
            // The rule is about the stream's DECLARED source: a configuration of a type this
            // stream is not configures nothing of it, so it requires nothing of the sink.
            case: "a DirectPut stream carrying a database source configuration beside it",
            request: json!({
                "DeliveryStreamType": "DirectPut",
                "DatabaseSourceConfiguration": database_source("MySQL"),
                "S3DestinationConfiguration": s3_configuration(),
            }),
            refusal: None,
        },
        Case {
            case: "a MySQL source delivering to Apache Iceberg Tables",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("MySQL"),
                "IcebergDestinationConfiguration": iceberg_destination(),
            }),
            refusal: None,
        },
        Case {
            case: "a PostgreSQL source delivering to Apache Iceberg Tables",
            request: json!({
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("PostgreSQL"),
                "IcebergDestinationConfiguration": iceberg_destination(),
            }),
            refusal: None,
        },
    ]
}

#[tokio::test]
async fn a_database_sourced_create_is_refused_for_the_iceberg_sink_it_lacks() {
    let emulator = Emulator::new();

    for (ordinal, case) in cases().into_iter().enumerate() {
        let stream = format!("database-sink-{ordinal}");
        let mut request = case.request;
        request["DeliveryStreamName"] = json!(&stream);
        let (status, answered) = emulator.call("CreateDeliveryStream", request).await;
        let (read, described) = emulator
            .call(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": &stream }),
            )
            .await;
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
                assert_eq!(
                    (read, error_code(&described).as_str()),
                    (400, "ResourceNotFoundException"),
                    "case {:?}: a refused create registers nothing, got {described:?}",
                    case.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the create must be served, got {answered:?}",
                    case.case
                );
                assert_eq!(
                    read, 200,
                    "case {:?}: the created stream must read back, got {described:?}",
                    case.case
                );
            }
        }
    }
}

/// The create the rule admits is one whose stream really holds both halves: the Apache Iceberg
/// destination it named, and the database source it is fed by.
#[tokio::test]
async fn a_database_sourced_stream_with_an_iceberg_sink_reads_back_with_both() {
    let emulator = Emulator::new();
    let stream = "database-sourced-iceberg";
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": DATABASE_AS_SOURCE,
                "DatabaseSourceConfiguration": database_source("PostgreSQL"),
                "IcebergDestinationConfiguration": iceberg_destination(),
            }),
        )
        .await;
    assert_eq!(status, 200, "the create got {created:?}");

    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "the describe got {described:?}");
    let description = &described["DeliveryStreamDescription"];
    assert_eq!(
        at(description, "DeliveryStreamType"),
        &json!(DATABASE_AS_SOURCE),
        "the stream reports the type it was created with, got {description:?}"
    );
    assert_eq!(
        at(description, "Source/DatabaseSourceDescription/Type"),
        &json!("PostgreSQL"),
        "the engine the source names is what a read sees, got {description:?}"
    );
    let destination = &description["Destinations"][0]["IcebergDestinationDescription"];
    assert_eq!(
        destination["DestinationTableConfigurationList"][0]["DestinationTableName"],
        json!("orders"),
        "the destination table the sink names is what a read sees, got {description:?}"
    );
}
