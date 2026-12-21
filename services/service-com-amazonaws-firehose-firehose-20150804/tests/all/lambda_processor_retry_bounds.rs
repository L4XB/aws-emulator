// SPDX-License-Identifier: CC0-1.0

//! The range Firehose bounds a `Lambda` processor's retry count by, over the real
//! `awsJson1_1` wire.
//!
//! The rule under test: `Parameters` is one generic list of STRING values for every processor
//! type (`smithy_query(query="shape",shape="ProcessorParameter")` — `ParameterValue` is a
//! string with a non-blank pattern and no range), so what a given parameter's value may be is a
//! rule of the service: the retry count of the invocation Firehose makes for a `Lambda`
//! processor lies between 0 and 300, and a configuration asking for anything else is refused
//! `InvalidArgumentException` (HTTP 400) by both paths that WRITE a destination configuration
//! — so the create that carried one registers no stream and the update that carried one leaves
//! the count, and the version, it had.
//!
//! Each table row is one input the rule generalises over — each published bound, one past each
//! of them, a value that is no count at all, and the destination kind the processing
//! configuration sits on — and the recorded case is a row of them. The harness is the lifecycle
//! suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// The bounds themselves, which are the rule: the fewest and the most retries Firehose makes
/// of the invocation. Read from the sentence its refusal states, not from any one request.
const RETRY_FLOOR: i64 = 0;
const RETRY_CEILING: i64 = 300;

/// What Firehose states over a retry count outside that range: fixed text over the two bounds,
/// never the value the request named.
fn out_of_range() -> String {
    format!("Number of retries for lambda must be between {RETRY_FLOOR} and {RETRY_CEILING}.")
}

/// The Lambda function a processor transforms records with.
const FUNCTION_ARN: &str = "arn:aws:lambda:us-west-2:000000000000:function:transform";

/// A `ProcessingConfiguration` whose single `Lambda` processor asks for `retries`.
fn lambda_retrying(retries: &str) -> Value {
    json!({
        "Enabled": true,
        "Processors": [{
            "Type": "Lambda",
            "Parameters": [
                { "ParameterName": "LambdaArn", "ParameterValue": FUNCTION_ARN },
                { "ParameterName": "NumberOfRetries", "ParameterValue": retries },
            ],
        }],
    })
}

/// One create: the retry count it asks for, the destination member that carries the processing
/// configuration, and whether Firehose refuses it.
struct Case {
    case: &'static str,
    retries: &'static str,
    member: &'static str,
    config: Value,
    refused: bool,
}

/// The rows: each published bound, one past each of them, and a value that is no count at all —
/// the last two destinations showing the rule holds whichever destination kind holds the
/// processor.
fn cases() -> Vec<Case> {
    let extended = |retries: &str| {
        json!({
            "RoleARN": ROLE_ARN,
            "BucketARN": BUCKET_ARN,
            "Prefix": "raw/",
            "ProcessingConfiguration": lambda_retrying(retries),
        })
    };
    let http_endpoint = |retries: &str| {
        json!({
            "EndpointConfiguration": { "Url": "https://example.com/firehose" },
            "S3Configuration": s3_configuration(),
            "ProcessingConfiguration": lambda_retrying(retries),
        })
    };
    vec![
        Case {
            case: "the fewest retries the range admits",
            retries: "0",
            member: "ExtendedS3DestinationConfiguration",
            config: extended("0"),
            refused: false,
        },
        Case {
            case: "the most retries it admits",
            retries: "300",
            member: "ExtendedS3DestinationConfiguration",
            config: extended("300"),
            refused: false,
        },
        Case {
            case: "one past the most it admits",
            retries: "301",
            member: "ExtendedS3DestinationConfiguration",
            config: extended("301"),
            refused: true,
        },
        Case {
            case: "one below the fewest it admits",
            retries: "-1",
            member: "ExtendedS3DestinationConfiguration",
            config: extended("-1"),
            refused: true,
        },
        Case {
            case: "a retry count that names no number at all",
            retries: "many",
            member: "ExtendedS3DestinationConfiguration",
            config: extended("many"),
            refused: true,
        },
        Case {
            case: "an HTTP endpoint destination's processor, one past the ceiling",
            retries: "301",
            member: "HttpEndpointDestinationConfiguration",
            config: http_endpoint("301"),
            refused: true,
        },
        Case {
            case: "an HTTP endpoint destination's processor, at the ceiling",
            retries: "300",
            member: "HttpEndpointDestinationConfiguration",
            config: http_endpoint("300"),
            refused: false,
        },
    ]
}

#[tokio::test]
async fn a_create_whose_lambda_processor_retries_outside_the_range_is_refused() {
    let emulator = Emulator::new();
    let expected = out_of_range();

    for (ordinal, case) in cases().into_iter().enumerate() {
        let stream = format!("lambda-retries-{ordinal}");
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[case.member] = case.config;
        let (status, answered) = emulator.call("CreateDeliveryStream", request).await;
        if case.refused {
            assert_eq!(
                status, 400,
                "case {:?} ({}): the create must be refused, got {answered:?}",
                case.case, case.retries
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
            let (status, described) = emulator
                .call(
                    "DescribeDeliveryStream",
                    json!({ "DeliveryStreamName": &stream }),
                )
                .await;
            assert_eq!(
                (status, error_code(&described).as_str()),
                (400, "ResourceNotFoundException"),
                "case {:?}: a refused create registers nothing, got {described:?}",
                case.case
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?} ({}): the create must be served, got {answered:?}",
                case.case, case.retries
            );
        }
    }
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

/// Ask the stream's sole destination to retry its invocation `retries` times, at the version it
/// currently reports.
async fn update_retries(emulator: &Emulator, stream: &str, retries: &str) -> (u16, Value) {
    let description = describe(emulator, stream).await;
    emulator
        .call(
            "UpdateDestination",
            json!({
                "DeliveryStreamName": stream,
                "CurrentDeliveryStreamVersionId":
                    description["VersionId"].as_str().unwrap_or_default(),
                "DestinationId":
                    description["Destinations"][0]["DestinationId"].as_str().unwrap_or_default(),
                "ExtendedS3DestinationUpdate": {
                    "ProcessingConfiguration": lambda_retrying(retries),
                },
            }),
        )
        .await
}

/// The retry count the stream's sole destination reports.
async fn stored_retries(emulator: &Emulator, stream: &str) -> Value {
    let described = describe(emulator, stream).await;
    let processors = described["Destinations"][0]["ExtendedS3DestinationDescription"]
        ["ProcessingConfiguration"]["Processors"]
        .clone();
    processors[0]["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|parameter| parameter["ParameterName"] == json!("NumberOfRetries"))
        .map(|parameter| parameter["ParameterValue"].clone())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn an_update_whose_lambda_processor_retries_outside_the_range_changes_nothing() {
    let emulator = Emulator::new();
    let stream = "lambda-retries-update";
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
                    "ProcessingConfiguration": lambda_retrying(&RETRY_CEILING.to_string()),
                },
            }),
        )
        .await;
    assert_eq!(status, 200, "the create got {created:?}");
    emulator.await_active(stream).await;

    let before = describe(&emulator, stream).await;
    assert_eq!(
        stored_retries(&emulator, stream).await,
        json!(RETRY_CEILING.to_string()),
        "the created retry count is what a read sees"
    );

    // One past the ceiling: refused, and it consumes neither the version the caller holds nor
    // the count in force.
    let expected = out_of_range();
    let (status, refused) =
        update_retries(&emulator, stream, &(RETRY_CEILING + 1).to_string()).await;
    assert_eq!(status, 400, "the out-of-range update got {refused:?}");
    assert_eq!(
        error_code(&refused),
        "InvalidArgumentException",
        "the out-of-range update got {refused:?}"
    );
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
    assert_eq!(
        stored_retries(&emulator, stream).await,
        json!(RETRY_CEILING.to_string()),
        "the last accepted retry count is still in force, got {after:?}"
    );

    // So an update inside the range, conditional on the SAME version, applies — and what it
    // wrote is what every later read reports.
    let (status, applied) = update_retries(&emulator, stream, &RETRY_FLOOR.to_string()).await;
    assert_eq!(status, 200, "the in-range update got {applied:?}");
    assert_eq!(
        stored_retries(&emulator, stream).await,
        json!(RETRY_FLOOR.to_string()),
        "the applied retry count is what a read sees"
    );
}
