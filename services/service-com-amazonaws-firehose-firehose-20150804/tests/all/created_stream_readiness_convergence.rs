// SPDX-License-Identifier: CC0-1.0

//! What a client that does nothing but POLL `DescribeDeliveryStream` observes of a stream
//! `CreateDeliveryStream` has just accepted, read over the `awsJson1_1` wire.
//!
//! The rule under test: **creating a Firehose stream is asynchronous — the stream is
//! answered `CREATING` (and the server-side encryption a create asks for `ENABLING`) — and
//! the settled state is owed by the CLOCK alone: repeated `DescribeDeliveryStream` reads,
//! with no other call of the client's, are enough to observe `ACTIVE` (and `ENABLED`), and
//! the same description then carries the `VersionId` and `Destinations[].DestinationId` a
//! client reads next.** The rule is about the stream, not about any one destination, so the
//! rows below differ along the destination kind and the configuration shape (a plain and an
//! extended Amazon S3 destination, a prefix with and without an error output prefix, an
//! uncompressed and a compressed one, a Redshift destination) and along the encryption a
//! create asks for (none, a service-owned CMK, a customer managed one).
//!
//! What this pins that the span suite beside it does not: that the convergence needs NO
//! call other than the read itself — the settled state is not owed to a write, a put or a
//! second control-plane call — and that the members a readiness wait reads off the settled
//! description (the version counter and the destination id) are there once it converges.
//! Nothing here is asserted about how fast the host ran: each wait polls for the CONDITION
//! under a generous deadline ([`SETTLE_DEADLINE`]), which bounds nothing a case measures.
//!
//! The harness (`Emulator`, `at`, `s3_configuration`) is the lifecycle suite's and the CMK
//! fixture the encryption suite's: one copy of each.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
// The modelled status catalogs, generated from the service's own Smithy model, so a status
// this suite reads is checked against the model rather than against a hand-copied list.
use service_com_amazonaws_firehose_firehose_20150804::ops::types::shared_types::{
    DELIVERY_STREAM_ENCRYPTION_STATUS_VALUES, DELIVERY_STREAM_STATUS_VALUES,
};

use crate::delivery_stream_encryption::key_arn;
use crate::delivery_stream_lifecycle::{at, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN};

/// How long a row's stream is polled for the state the clock owes it before the case fails.
///
/// Generous on purpose: it bounds nothing a case measures — it only stops a wait that would
/// never end — so a loaded machine stays well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before LOOKING AGAIN. The wait is on the condition and not on a
/// duration: this only keeps the loop from spinning.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Where the stream's own status sits in a `DescribeDeliveryStream` body.
const STATUS_PATH: &str = "DeliveryStreamDescription/DeliveryStreamStatus";

/// Where the stream's SSE status sits in the same body.
const ENCRYPTION_STATUS_PATH: &str =
    "DeliveryStreamDescription/DeliveryStreamEncryptionConfiguration/Status";

/// One just-created stream: how it was created, and what its description has to report
/// once the clock has settled it.
struct ReadinessCase {
    case: &'static str,
    stream: &'static str,
    /// The request members beside `DeliveryStreamName`.
    create: Value,
    /// The `DeliveryStreamEncryptionConfiguration$Status` reported while the create is in
    /// flight and the one reported once it has settled.
    encryption: (&'static str, &'static str),
    /// Members of `Destinations[0]` the settled description has to carry, each as a path
    /// under that destination — the configuration the create named, read back.
    destination: Vec<(&'static str, Value)>,
}

/// Every row, differing along what the rule generalises over: the destination kind, the
/// shape of its configuration, and the encryption the create asked for.
fn readiness_cases() -> Vec<ReadinessCase> {
    vec![
        ReadinessCase {
            case: "a plain Amazon S3 destination",
            stream: "readiness-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
            }),
            encryption: ("DISABLED", "DISABLED"),
            destination: vec![
                ("S3DestinationDescription/BucketARN", json!(BUCKET_ARN)),
                ("S3DestinationDescription/Prefix", json!("raw/")),
            ],
        },
        ReadinessCase {
            case: "an extended Amazon S3 destination with a prefix and NO error output prefix",
            stream: "readiness-extended-s3-flat",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "flat/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
            destination: vec![
                ("ExtendedS3DestinationDescription/Prefix", json!("flat/")),
                (
                    "ExtendedS3DestinationDescription/BufferingHints/SizeInMBs",
                    json!(1),
                ),
            ],
        },
        ReadinessCase {
            case: "an uncompressed extended destination carrying both prefixes",
            stream: "readiness-extended-s3-landed",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "landed/",
                    "ErrorOutputPrefix": "failed/",
                    "CompressionFormat": "UNCOMPRESSED",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
            destination: vec![
                ("ExtendedS3DestinationDescription/Prefix", json!("landed/")),
                (
                    "ExtendedS3DestinationDescription/ErrorOutputPrefix",
                    json!("failed/"),
                ),
                (
                    "ExtendedS3DestinationDescription/CompressionFormat",
                    json!("UNCOMPRESSED"),
                ),
            ],
        },
        ReadinessCase {
            case: "a compressed extended destination",
            stream: "readiness-extended-s3-gzip",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "CompressionFormat": "GZIP",
                    "BufferingHints": { "SizeInMBs": 64, "IntervalInSeconds": 60 },
                    "FileExtension": ".json",
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
            destination: vec![
                (
                    "ExtendedS3DestinationDescription/CompressionFormat",
                    json!("GZIP"),
                ),
                (
                    "ExtendedS3DestinationDescription/FileExtension",
                    json!(".json"),
                ),
            ],
        },
        ReadinessCase {
            case: "a destination of another kind entirely",
            stream: "readiness-redshift",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "RedshiftDestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "ClusterJDBCURL":
                        "jdbc:redshift://example-cluster.abc123.us-west-2.redshift.amazonaws.com:5439/dev",
                    "CopyCommand": { "DataTableName": "events" },
                    "Username": "analytics",
                    "Password": "sup3r-secret-pw",
                    "S3Configuration": s3_configuration(),
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
            destination: vec![(
                "RedshiftDestinationDescription/Username",
                json!("analytics"),
            )],
        },
        ReadinessCase {
            case: "server-side encryption under a service-owned CMK asked for at create",
            stream: "readiness-sse-owned",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "sse/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            encryption: ("ENABLING", "ENABLED"),
            destination: vec![("ExtendedS3DestinationDescription/Prefix", json!("sse/"))],
        },
        ReadinessCase {
            case: "server-side encryption under a customer managed CMK asked for at create",
            stream: "readiness-sse-customer",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": {
                    "KeyType": "CUSTOMER_MANAGED_CMK",
                    "KeyARN": key_arn("readiness-key"),
                },
            }),
            encryption: ("ENABLING", "ENABLED"),
            destination: vec![("S3DestinationDescription/Prefix", json!("raw/"))],
        },
    ]
}

/// The `DeliveryStreamDescription` the wire reports for `stream`.
async fn described(emulator: &Emulator, stream: &str, case: &str) -> Value {
    let (status, body) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "case {case:?}: describe got {status} {body:?}");
    let reported = at(&body, STATUS_PATH).as_str().unwrap_or_default();
    assert!(
        DELIVERY_STREAM_STATUS_VALUES.contains(&reported),
        "case {case:?}: {STATUS_PATH} is one of {DELIVERY_STREAM_STATUS_VALUES:?}, got \
         {reported:?}"
    );
    let encryption = at(&body, ENCRYPTION_STATUS_PATH).as_str().unwrap_or_default();
    assert!(
        DELIVERY_STREAM_ENCRYPTION_STATUS_VALUES.contains(&encryption),
        "case {case:?}: {ENCRYPTION_STATUS_PATH} is one of \
         {DELIVERY_STREAM_ENCRYPTION_STATUS_VALUES:?}, got {encryption:?}"
    );
    body
}

/// Poll `stream`'s description — and NOTHING else — until it reports `ACTIVE` with
/// `encryption`, or fail naming `case` and the last values read once [`SETTLE_DEADLINE`]
/// has passed.
async fn awaited(emulator: &Emulator, stream: &str, case: &str, encryption: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = described(emulator, stream, case).await;
        let status = at(&body, STATUS_PATH).as_str().unwrap_or_default().to_string();
        let sse = at(&body, ENCRYPTION_STATUS_PATH)
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == "ACTIVE" && sse == encryption {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: reads alone must settle the stream to ACTIVE with encryption \
             {encryption:?}, last read status {status:?} and encryption {sse:?}"
        );
        // Look again rather than wait out a span: the read is what resolves the owed move.
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a created stream is answered in the transient state, and a client whose only
/// further call is `DescribeDeliveryStream` observes the settled state — `ACTIVE`, with the
/// SSE a create asked for `ENABLED` — on a later read of that same description, which then
/// carries the version counter and destination id a readiness wait reads next.
#[tokio::test(flavor = "multi_thread")]
async fn reads_alone_settle_a_just_created_stream() {
    let emulator = Emulator::new();
    let cases = readiness_cases();

    // Every row is created, and read back once, before any row is waited on: the creates
    // are one call each, so each row's first read lands inside the span its own create
    // opened, and the rows then share ONE clock-owed CREATING -> ACTIVE span instead of
    // spending one apiece.
    for case in &cases {
        let mut request = case.create.clone();
        request["DeliveryStreamName"] = json!(case.stream);
        let (status, created) = emulator.call("CreateDeliveryStream", request).await;
        assert_eq!(
            status, 200,
            "case {:?}: create got {status} {created:?}",
            case.case
        );

        // "This is an asynchronous operation that immediately returns. The initial status
        // of the Firehose stream is CREATING."
        let body = described(&emulator, case.stream, case.case).await;
        let reported = at(&body, STATUS_PATH);
        assert_eq!(
            reported,
            &json!("CREATING"),
            "case {:?}: the first read of a just-created stream reports it creating, got \
             {reported:?}",
            case.case
        );
        let sse = at(&body, ENCRYPTION_STATUS_PATH);
        assert_eq!(
            sse,
            &json!(case.encryption.0),
            "case {:?}: the first read reports the encryption the create asked for as \
             {:?}, got {sse:?}",
            case.case,
            case.encryption.0
        );
    }

    for case in &cases {
        let settled = awaited(&emulator, case.stream, case.case, case.encryption.1).await;
        let description = &settled["DeliveryStreamDescription"];

        // The members the client's own readiness wait reads off this same description.
        assert_eq!(
            description["VersionId"],
            json!("1"),
            "case {:?}: the settled description carries the stream's version, got \
             {description:?}",
            case.case
        );
        let destination = &description["Destinations"][0];
        assert_eq!(
            destination["DestinationId"],
            json!("destinationId-000000000001"),
            "case {:?}: the settled description carries the destination's id, got \
             {destination:?}",
            case.case
        );
        for (path, expected) in &case.destination {
            let actual = at(destination, path);
            assert_eq!(
                actual, expected,
                "case {:?}: the settled description reports {path} as {expected:?}, got \
                 {actual:?}",
                case.case
            );
        }

        // And reading it again changes nothing a later caller sees: the settle was owed to
        // the clock, not to the read that happened to observe it.
        let again = described(&emulator, case.stream, case.case).await;
        assert_eq!(
            again["DeliveryStreamDescription"], *description,
            "case {:?}: a further read reports the same settled description",
            case.case
        );
    }
}
