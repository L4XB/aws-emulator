// SPDX-License-Identifier: CC0-1.0

//! The storage class a transfer's destination objects are stored under, and what a source
//! object whose own class holds no readable copy does to the run.
//!
//! Two rules, each driven end to end against a router that mounts DataSync beside this
//! emulator's own Amazon S3 and IAM on ONE engine ([`super::s3_transfer_execution::Aws`]),
//! so every object asserted on here is a real object of the object store, staged and read
//! back through its own API:
//!
//! 1. A destination location's `S3StorageClass` is the class the objects a transfer writes
//!    there are stored under, except that an object below the per-object minimum the
//!    infrequent-access and archive classes charge (128 KB) stays in S3 Standard.
//! 2. A source object the object store will not serve because its own class holds no
//!    restored copy is one the transfer could not move: the `TRANSFERRING` phase reports
//!    `ERROR` for it while everything readable still moves, and the run ends in `ERROR`.

use serde_json::json;

use super::s3_transfer_execution::Aws;

/// The per-object minimum billable size the classes that charge one apply, in bytes.
const MINIMUM_CHARGED_OBJECT_SIZE: usize = 128 * 1024;

/// How the destination objects of one location's class must be stored.
struct ClassRow {
    /// The `S3StorageClass` the destination location is created with. The values are the
    /// model's own catalog (`smithy_query(query="shape",shape="S3StorageClass")` reports
    /// `STANDARD`, `STANDARD_IA`, `ONEZONE_IA`, `INTELLIGENT_TIERING`, `GLACIER`,
    /// `DEEP_ARCHIVE`, `OUTPOSTS`, `GLACIER_INSTANT_RETRIEVAL`) less `OUTPOSTS`, whose
    /// objects only an Outposts bucket hosts and which no general purpose bucket can be
    /// asked for.
    location_class: &'static str,
    /// The Amazon S3 `StorageClass` a read of an object AT OR ABOVE the minimum charged
    /// size reports, or `None` where a read reports none at all — which is how S3 reports
    /// S3 Standard ("Amazon S3 returns this header for all objects except for S3 Standard
    /// storage class objects", `HeadObjectOutput$StorageClass`).
    large: Option<&'static str>,
    /// The same for an object BELOW it.
    small: Option<&'static str>,
}

/// The table: S3 Standard, the class that charges no per-object minimum, and every
/// infrequent-access and archive class, which all do.
const CLASS_ROWS: &[ClassRow] = &[
    ClassRow {
        location_class: "STANDARD",
        large: None,
        small: None,
    },
    ClassRow {
        location_class: "INTELLIGENT_TIERING",
        large: Some("INTELLIGENT_TIERING"),
        small: Some("INTELLIGENT_TIERING"),
    },
    ClassRow {
        location_class: "STANDARD_IA",
        large: Some("STANDARD_IA"),
        small: None,
    },
    ClassRow {
        location_class: "ONEZONE_IA",
        large: Some("ONEZONE_IA"),
        small: None,
    },
    ClassRow {
        location_class: "GLACIER",
        large: Some("GLACIER"),
        small: None,
    },
    ClassRow {
        location_class: "DEEP_ARCHIVE",
        large: Some("DEEP_ARCHIVE"),
        small: None,
    },
    ClassRow {
        // Amazon S3 spells Glacier Instant Retrieval `GLACIER_IR`, so a location created
        // with the DataSync value is read back under the object store's own
        // (`smithy_query(query="shape",shape="StorageClass")` on the Amazon S3 model).
        location_class: "GLACIER_INSTANT_RETRIEVAL",
        large: Some("GLACIER_IR"),
        small: None,
    },
];

/// The source objects every class row transfers: one well under the minimum charged size,
/// one exactly at it, and one above it — so the boundary itself is a case and no row can
/// pass by treating every object the same.
fn source_objects() -> Vec<(String, Vec<u8>)> {
    vec![
        ("small/under.txt".to_string(), vec![b'u'; 1_024]),
        (
            "at/the-minimum.dat".to_string(),
            vec![b'm'; MINIMUM_CHARGED_OBJECT_SIZE],
        ),
        (
            "archive/nested/large.dat".to_string(),
            vec![b'l'; MINIMUM_CHARGED_OBJECT_SIZE + 32_768],
        ),
    ]
}

/// RULE: the objects a task execution writes into an Amazon S3 destination location are
/// stored under that location's `S3StorageClass` — the class "you want your objects to use
/// when Amazon S3 is a transfer destination" (`CreateLocationS3$S3StorageClass`) — except
/// that an object smaller than the 128 KB per-object minimum the infrequent-access and
/// archive classes charge is kept in S3 Standard, which charges none.
#[tokio::test]
async fn a_transfer_stores_its_destination_objects_in_the_locations_storage_class() {
    let aws = Aws::new();
    let staged = source_objects();
    let source_bucket = "storage-class-source";
    aws.seed_bucket(source_bucket, &[], "the source bucket")
        .await;
    for (key, body) in &staged {
        put(&aws, source_bucket, key, body.clone(), None, "the source").await;
    }

    let destination_buckets: Vec<String> = CLASS_ROWS
        .iter()
        .map(|row| {
            format!(
                "storage-class-{}",
                row.location_class.to_ascii_lowercase().replace('_', "-")
            )
        })
        .collect();
    for bucket in &destination_buckets {
        aws.seed_bucket(bucket, &[], "a destination bucket").await;
    }
    let mut buckets: Vec<&str> = vec![source_bucket];
    buckets.extend(destination_buckets.iter().map(String::as_str));
    let role_arn = aws.create_role(&buckets).await;

    let source = aws
        .create_location(source_bucket, None, &role_arn, "the source location")
        .await;

    for (row, bucket) in CLASS_ROWS.iter().zip(&destination_buckets) {
        let case = row.location_class;
        let destination = create_location_in_class(&aws, bucket, &role_arn, case, case).await;

        // The class the location reports is the one it was created with, so each row's
        // input is shown to have taken effect before the transfer is judged.
        let described = aws
            .ok(
                "DescribeLocationS3",
                json!({ "LocationArn": &destination }),
                case,
            )
            .await;
        assert_eq!(
            described["S3StorageClass"].as_str(),
            Some(row.location_class),
            "case {case:?}: the location must report the class it was created with, got \
             {described}"
        );

        let created = aws
            .ok(
                "CreateTask",
                json!({
                    "SourceLocationArn": &source,
                    "DestinationLocationArn": &destination,
                    "Name": format!("storage-class-{case}"),
                    "Options": { "TransferMode": "ALL", "VerifyMode": "ONLY_FILES_TRANSFERRED" },
                }),
                case,
            )
            .await;
        let task_arn = created["TaskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a TaskArn, got {created}"))
            .to_string();
        let execution_arn = aws.start_execution(&task_arn, case).await;
        let finished = aws.await_terminal(&execution_arn, case).await;
        assert_eq!(
            finished["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: expected the execution to end SUCCESS, got {finished}"
        );

        for (key, body) in &staged {
            let expected = if body.len() >= MINIMUM_CHARGED_OBJECT_SIZE {
                row.large
            } else {
                row.small
            };
            let destination_head = head(&aws, bucket, key, case).await;
            let actual = destination_head
                .storage_class()
                .map(|class| class.as_str().to_string());
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: the copy of {key:?} of {size} bytes must be in storage class \
                 {expected:?}, got {actual:?}",
                size = body.len()
            );
            assert_eq!(
                destination_head.content_length(),
                Some(body.len() as i64),
                "case {case:?}: the copy of {key:?} must hold every byte, got \
                 {destination_head:?}"
            );
            // The SOURCE copy is never re-classed by a transfer out of it.
            let source_head = head(&aws, source_bucket, key, case).await;
            assert_eq!(
                source_head.storage_class(),
                None,
                "case {case:?}: the source copy of {key:?} must stay in S3 Standard, got \
                 {source_head:?}"
            );
        }
    }
}

/// One archived-source row: the class the unreadable object sits in.
struct ArchivedRow {
    case: &'static str,
    /// An Amazon S3 storage class whose objects hold no copy a read can serve until one is
    /// restored.
    storage_class: &'static str,
}

/// Both classes whose objects have to be restored before they can be read.
const ARCHIVED_ROWS: &[ArchivedRow] = &[
    ArchivedRow {
        case: "a source object in the flexible retrieval archive",
        storage_class: "GLACIER",
    },
    ArchivedRow {
        case: "a source object in the deep archive",
        storage_class: "DEEP_ARCHIVE",
    },
];

/// The `ErrorCode` a run reports when part of what it was asked to transfer failed and the
/// verification that followed found nothing else wrong.
const PARTIAL_TRANSFER_ERROR_CODE: &str = "CompleteWithErrorNoLogsWithNoVerificationError";

/// That error's `ErrorDetail`.
const PARTIAL_TRANSFER_ERROR_DETAIL: &str =
    "Transfer and verification completed. There were some errors in your task execution. To \
     see a list of affected files in CloudWatch logs, provide a log group when creating or \
     editing a task.";

/// The readable source object every archived-source row also holds.
const READABLE_KEY: &str = "readable.txt";

/// The one that cannot be read.
const ARCHIVED_KEY: &str = "archived.bin";

/// RULE: a source object the object store will not serve because of the storage class it is
/// in — archived bytes with no restored copy — is one the transfer could not move: the
/// `TRANSFERRING` phase reports `ERROR` with the partial-failure code and detail, only the
/// readable objects are written and counted, the phases after it still run over what moved,
/// and the run ends in `ERROR`. A run of the same task that excludes the unreadable object
/// ends in `SUCCESS` with no error reported.
#[tokio::test]
async fn an_unreadable_archived_source_object_fails_the_transfer_phase() {
    for row in ARCHIVED_ROWS {
        let case = row.case;
        let aws = Aws::new();
        let (source_bucket, destination_bucket) = ("archived-source", "archived-destination");
        aws.seed_bucket(source_bucket, &[], case).await;
        aws.seed_bucket(destination_bucket, &[], case).await;
        let readable = b"the object a transfer can read".to_vec();
        put(&aws, source_bucket, READABLE_KEY, readable.clone(), None, case).await;
        put(
            &aws,
            source_bucket,
            ARCHIVED_KEY,
            b"bytes no read can serve".to_vec(),
            Some(row.storage_class),
            case,
        )
        .await;

        let role_arn = aws.create_role(&[source_bucket, destination_bucket]).await;
        let source = aws
            .create_location(source_bucket, None, &role_arn, case)
            .await;
        let destination = aws
            .create_location(destination_bucket, None, &role_arn, case)
            .await;
        let created = aws
            .ok(
                "CreateTask",
                json!({
                    "SourceLocationArn": &source,
                    "DestinationLocationArn": &destination,
                    "Name": "archived-source-task",
                    "Options": { "VerifyMode": "ONLY_FILES_TRANSFERRED" },
                }),
                case,
            )
            .await;
        let task_arn = created["TaskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a TaskArn, got {created}"))
            .to_string();

        let execution_arn = aws.start_execution(&task_arn, case).await;
        let finished = aws.await_terminal(&execution_arn, case).await;
        assert_eq!(
            finished["Status"].as_str(),
            Some("ERROR"),
            "case {case:?}: expected the run over an archived object to end ERROR, got {finished}"
        );
        for (member, expected) in [
            ("PrepareStatus", "SUCCESS"),
            ("TransferStatus", "ERROR"),
            ("VerifyStatus", "SUCCESS"),
        ] {
            let actual = finished["Result"][member].as_str();
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected Result.{member} {expected:?}, got {actual:?} in \
                 {finished}"
            );
        }
        assert_eq!(
            finished["Result"]["ErrorCode"].as_str(),
            Some(PARTIAL_TRANSFER_ERROR_CODE),
            "case {case:?}: expected the partial-failure code, got {finished}"
        );
        assert_eq!(
            finished["Result"]["ErrorDetail"].as_str(),
            Some(PARTIAL_TRANSFER_ERROR_DETAIL),
            "case {case:?}: expected the partial-failure detail, got {finished}"
        );
        assert_eq!(
            finished["FilesTransferred"].as_i64(),
            Some(1),
            "case {case:?}: only the readable object moved, got {finished}"
        );
        assert_eq!(
            finished["BytesTransferred"].as_i64(),
            Some(readable.len() as i64),
            "case {case:?}: only the readable object's bytes moved, got {finished}"
        );
        assert_eq!(
            keys_in(&aws, destination_bucket).await,
            vec![READABLE_KEY.to_string()],
            "case {case:?}: the destination must hold only the object the transfer could read"
        );

        // The same task, run again with the unreadable key excluded, has nothing it cannot
        // move: it ends in success and reports no error at all.
        let excluded = aws
            .ok(
                "StartTaskExecution",
                json!({
                    "TaskArn": &task_arn,
                    "Excludes": [{ "FilterType": "SIMPLE_PATTERN", "Value": format!("/{ARCHIVED_KEY}") }],
                }),
                case,
            )
            .await;
        let excluded_arn = excluded["TaskExecutionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a TaskExecutionArn, got {excluded}"))
            .to_string();
        let second = aws.await_terminal(&excluded_arn, case).await;
        assert_eq!(
            second["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: the run excluding the archived object must end SUCCESS, got {second}"
        );
        assert_eq!(
            second["Result"]["ErrorCode"].as_str(),
            None,
            "case {case:?}: that run reports no error, got {second}"
        );
        assert_eq!(
            keys_in(&aws, destination_bucket).await,
            vec![READABLE_KEY.to_string()],
            "case {case:?}: the destination still holds only the readable object"
        );
    }
}

/// An Amazon S3 destination location in `storage_class`, created and returned by ARN.
async fn create_location_in_class(
    aws: &Aws,
    bucket: &str,
    role_arn: &str,
    storage_class: &str,
    case: &str,
) -> String {
    let created = aws
        .ok(
            "CreateLocationS3",
            json!({
                "S3BucketArn": format!("arn:aws:s3:::{bucket}"),
                "S3Config": { "BucketAccessRoleArn": role_arn },
                "S3StorageClass": storage_class,
            }),
            case,
        )
        .await;
    created["LocationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a LocationArn, got {created}"))
        .to_string()
}

/// Put one object, in `storage_class` where the row names one.
async fn put(
    aws: &Aws,
    bucket: &str,
    key: &str,
    body: Vec<u8>,
    storage_class: Option<&str>,
    case: &str,
) {
    let mut write = aws
        .s3()
        .put_object()
        .bucket(bucket)
        .key(key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(body));
    if let Some(class) = storage_class {
        write = write.storage_class(::aws_sdk_s3::types::StorageClass::from(class));
    }
    let stored = write.send().await;
    assert!(
        stored.is_ok(),
        "case {case:?}: Amazon S3 must store {key:?} in {bucket:?}, got {stored:?}"
    );
}

/// What a read of one object's METADATA reports — the call S3 serves whatever class the
/// object is in, so an archived copy is asked about rather than read.
async fn head(
    aws: &Aws,
    bucket: &str,
    key: &str,
    case: &str,
) -> ::aws_sdk_s3::operation::head_object::HeadObjectOutput {
    aws.s3()
        .head_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: Amazon S3 must report on {key:?} of {bucket:?}, got {error:?}")
        })
}

/// The keys `bucket` holds now, in key order.
async fn keys_in(aws: &Aws, bucket: &str) -> Vec<String> {
    let listed = aws
        .s3()
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .expect("Amazon S3 lists a bucket this suite created");
    let mut keys: Vec<String> = listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(ToString::to_string))
        .collect();
    keys.sort();
    keys
}
