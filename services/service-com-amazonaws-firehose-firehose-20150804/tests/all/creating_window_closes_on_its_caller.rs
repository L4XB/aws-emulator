// SPDX-License-Identifier: CC0-1.0

//! What closes the window `CreateDeliveryStream` leaves open, read over the `awsJson1_1`
//! wire: the window closes ON its caller — while that caller is still polling — because the
//! span the create armed comes due, and not because the caller looked.
//!
//! The rule under test: **a just-created stream's transient state is owed to the clock
//! alone. Reading the stream back never advances it — every read taken while the creation is
//! still in flight reports the same description, `CREATING` with the server-side encryption
//! a create asked for `ENABLING`, however many reads are taken and whichever reporting
//! operation takes them — and once the creation has come due the caller's next read reports
//! `ACTIVE` with that encryption `ENABLED`, with no call of the caller's needed to bring it
//! about and no configuration change recorded for it: the version counter a client holds is
//! the one the create minted.**
//!
//! This is the invariant a readiness poll depends on in both directions. A status that
//! advanced because somebody looked would make `CREATING` — and every refusal keyed on it —
//! depend on how often a client polls, and the settled state arrive for the client that
//! polled rather than for the resource; a status that never advanced without a call of the
//! client's would strand a client that only reads. The sibling suite
//! `created_stream_readiness_convergence` pins the convergence itself; this one pins that the
//! reads taken on the way there change nothing.
//!
//! Every case runs with the creation HELD ([`Emulator::hold_creation`]), so what the reads
//! below are taken against is the state a create leaves rather than a race with the span, and
//! with the hold released the settle is waited for by polling for the CONDITION under a
//! generous deadline. No case sleeps for a span or asserts on the wall clock.
//!
//! The harness (`Emulator`, `at`, `s3_configuration`) is the lifecycle suite's, the statuses'
//! paths and the model-checked read the readiness suite's, and the CMK fixture the encryption
//! suite's: one copy of each.

use serde_json::{json, Value};

use crate::created_stream_readiness_convergence::{
    described, ENCRYPTION_STATUS_PATH, STATUS_PATH,
};
use crate::delivery_stream_encryption::key_arn;
use crate::delivery_stream_lifecycle::{at, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN};

/// How many reads each case takes while the creation is still in flight.
///
/// More than one, because what is under test is that the COUNT does not matter: one read
/// could not tell a status that advances on observation from one that does not.
const READS_WHILE_CREATING: usize = 5;

/// One just-created stream: how it was created, and the SSE status its description reports
/// while the creation is in flight and once it has settled.
struct CreatedCase {
    case: &'static str,
    stream: &'static str,
    /// The request members beside `DeliveryStreamName`.
    create: Value,
    encryption: (&'static str, &'static str),
}

/// Every row, differing along what the rule generalises over: the destination kind a stream
/// is created with, the shape of its configuration, and the encryption its create asked for.
fn created_cases() -> Vec<CreatedCase> {
    vec![
        CreatedCase {
            case: "a plain Amazon S3 destination",
            stream: "held-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
            }),
            encryption: ("DISABLED", "DISABLED"),
        },
        CreatedCase {
            case: "an extended Amazon S3 destination with a prefix and no error output prefix",
            stream: "held-extended-s3",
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
        },
        CreatedCase {
            case: "a destination of another kind entirely",
            stream: "held-splunk",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "SplunkDestinationConfiguration": {
                    "HECEndpoint": "https://splunk.example.com:8088",
                    "HECEndpointType": "Raw",
                    "HECToken": "hec-token",
                    "S3Configuration": s3_configuration(),
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
        },
        CreatedCase {
            case: "server-side encryption under a service-owned CMK asked for at create",
            stream: "held-sse-owned",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "sealed/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
                },
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            encryption: ("ENABLING", "ENABLED"),
        },
        CreatedCase {
            case: "server-side encryption under a customer managed CMK asked for at create",
            stream: "held-sse-customer",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": {
                    "KeyType": "CUSTOMER_MANAGED_CMK",
                    "KeyARN": key_arn("held-key"),
                },
            }),
            encryption: ("ENABLING", "ENABLED"),
        },
    ]
}

/// Create `case`'s stream and hold the creation it owes, so the reads that follow are taken
/// against the state the create left rather than against a race with its span.
async fn created_and_held(emulator: &Emulator, case: &CreatedCase) {
    let mut request = case.create.clone();
    request["DeliveryStreamName"] = json!(case.stream);
    let (status, created) = emulator.call("CreateDeliveryStream", request).await;
    assert_eq!(
        status, 200,
        "case {:?}: create got {status} {created:?}",
        case.case
    );
    emulator.hold_creation(case.stream);
}

/// The description `stream` reports, and the two statuses read off it.
async fn described_statuses(
    emulator: &Emulator,
    stream: &str,
    case: &str,
) -> (Value, String, String) {
    let body = described(emulator, stream, case).await;
    let status = at(&body, STATUS_PATH)
        .as_str()
        .unwrap_or_default()
        .to_string();
    let encryption = at(&body, ENCRYPTION_STATUS_PATH)
        .as_str()
        .unwrap_or_default()
        .to_string();
    (body, status, encryption)
}

/// RULE: however many times a client reads a stream whose creation is still in flight, it
/// reads the state the create left, unchanged; once that creation comes due the next read
/// reports the settled state, and the settle is not a configuration change.
#[tokio::test(flavor = "multi_thread")]
async fn reading_a_creating_stream_never_advances_it() {
    for case in created_cases() {
        let emulator = Emulator::new();
        created_and_held(&emulator, &case).await;

        // "The initial status of the Firehose stream is CREATING": the first read reports
        // the state the create left, and every read after it reports exactly that.
        let (first, status, encryption) =
            described_statuses(&emulator, case.stream, case.case).await;
        assert_eq!(
            (status.as_str(), encryption.as_str()),
            ("CREATING", case.encryption.0),
            "case {:?}: the first read reports the state the create left, got {status:?} \
             with encryption {encryption:?}",
            case.case
        );
        for read in 2..=READS_WHILE_CREATING {
            let (again, status, encryption) =
                described_statuses(&emulator, case.stream, case.case).await;
            assert_eq!(
                (status.as_str(), encryption.as_str()),
                ("CREATING", case.encryption.0),
                "case {:?}: read {read} of a stream still being created reports the same \
                 state, got {status:?} with encryption {encryption:?}",
                case.case
            );
            assert_eq!(
                again, first,
                "case {:?}: read {read} reports the description read {} reported",
                case.case,
                read - 1
            );
        }

        // Then the creation comes due — nothing the client did brought that about — and its
        // next reads report the settled state.
        emulator.release_creation(case.stream);
        emulator
            .await_reported(case.stream, ENCRYPTION_STATUS_PATH, case.encryption.1)
            .await;
        let (settled, status, encryption) =
            described_statuses(&emulator, case.stream, case.case).await;
        assert_eq!(
            (status.as_str(), encryption.as_str()),
            ("ACTIVE", case.encryption.1),
            "case {:?}: the settled stream reports ACTIVE with encryption {:?}, got \
             {status:?} with encryption {encryption:?}",
            case.case,
            case.encryption.1
        );

        // And the settle is the creation coming to rest, not a configuration change: the
        // version counter and the destination id a client read while it was in flight are
        // the ones the settled description carries, so a conditional update it builds from
        // either read states the same `CurrentDeliveryStreamVersionId`.
        let (before, after) = (
            &first["DeliveryStreamDescription"],
            &settled["DeliveryStreamDescription"],
        );
        assert_eq!(
            (&after["VersionId"], &after["Destinations"][0]["DestinationId"]),
            (
                &before["VersionId"],
                &before["Destinations"][0]["DestinationId"]
            ),
            "case {:?}: the settle moves neither the version nor the destination id, \
             {before:?} became {after:?}",
            case.case
        );
    }
}

/// One reporting operation, with the request it takes for a stream of that name.
struct Reporter {
    case: &'static str,
    operation: &'static str,
    request: fn(&str) -> Value,
}

/// RULE, across the read surface: no reporting operation of this service advances the
/// creation another operation owes — the stream is still being created after each of them.
#[tokio::test(flavor = "multi_thread")]
async fn no_reporting_operation_advances_a_creating_stream() {
    // Every operation of this service that only REPORTS, with the request it takes for the
    // stream below: the description, the register listing and the tag listing.
    let readers = vec![
        Reporter {
            case: "the description",
            operation: "DescribeDeliveryStream",
            request: |name| json!({ "DeliveryStreamName": name }),
        },
        Reporter {
            case: "the register listing",
            operation: "ListDeliveryStreams",
            request: |_| json!({}),
        },
        Reporter {
            case: "the tag listing",
            operation: "ListTagsForDeliveryStream",
            request: |name| json!({ "DeliveryStreamName": name }),
        },
    ];

    for Reporter {
        case,
        operation,
        request,
    } in readers
    {
        let emulator = Emulator::new();
        let created = CreatedCase {
            case,
            stream: "read-by-every-reporter",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            encryption: ("ENABLING", "ENABLED"),
        };
        created_and_held(&emulator, &created).await;

        for round in 1..=READS_WHILE_CREATING {
            let (status, answered) = emulator.call(operation, request(created.stream)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} round {round} got {status} {answered:?}"
            );
        }

        let (_, status, encryption) =
            described_statuses(&emulator, created.stream, case).await;
        assert_eq!(
            (status.as_str(), encryption.as_str()),
            ("CREATING", created.encryption.0),
            "case {case:?}: {READS_WHILE_CREATING} calls of {operation} leave the stream \
             being created, got {status:?} with encryption {encryption:?}"
        );

        // And the state those reads did not move is still the one the clock settles.
        emulator.release_creation(created.stream);
        emulator
            .await_reported(created.stream, STATUS_PATH, "ACTIVE")
            .await;
        let (_, status, encryption) =
            described_statuses(&emulator, created.stream, case).await;
        assert_eq!(
            (status.as_str(), encryption.as_str()),
            ("ACTIVE", created.encryption.1),
            "case {case:?}: the creation still settles to ACTIVE with encryption {:?}, got \
             {status:?} with encryption {encryption:?}",
            created.encryption.1
        );
    }
}
