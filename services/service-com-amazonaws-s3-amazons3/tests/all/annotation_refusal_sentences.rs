// SPDX-License-Identifier: CC0-1.0

//! What the two refusals of the ANNOTATION surface SAY: the sentence a client branches on, an
//! operator reads out of a CLI error, and a tool asserts against.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object-round-trip and metadata-configuration suites in this crate own), so
//! what is pinned is the wire behaviour — status, error code and `<Message>` — and what the
//! addressed resource reads back as afterwards.
//!
//! The two rules under test:
//!
//! * A call that asks a DIRECTORY bucket for an object's annotations is refused HTTP 501
//!   `NotImplemented` under the fixed sentence its own error class publishes, naming neither
//!   the bucket, the key nor the annotation: the four annotation operations state the
//!   capability of the bucket they addressed ("annotations are not supported by the following
//!   features: … and S3 Express One Zone (directory buckets)", `PutObjectAnnotation`'s own
//!   documentation), and a copy whose directive would carry a source object's annotations into
//!   such a bucket states the copy and its remedy ("use `EXCLUDE` to copy objects to directory
//!   buckets without errors", `CopyObjectRequest$AnnotationDirective`). Nothing is recorded,
//!   the addressed object is left as it was, and the same annotation lands normally on a
//!   general purpose bucket.
//! * An update that DISABLES one of an S3 Metadata configuration's tables cannot change that
//!   table's encryption in the same request: S3 answers HTTP 400 `InvalidRequest` under the
//!   sentence that states the combination it refuses and the member to drop, about the table
//!   of the configuration the request was about, writes nothing, and serves the identical
//!   disable once the encryption configuration is left out.
//!
//! The rows differ along what each rule generalises over: the directory bucket's zone and the
//! FORM and SIZE of its name (a short stem, a hyphenated stem carrying digits, a name at the
//! published 63-character ceiling), the key the call addresses (a flat key and one spelled over
//! path segments) and the annotation's name; and, for the update, which table of the
//! configuration it is about, the algorithm its encryption names (S3 managed and a KMS key),
//! whether it re-points the role, and whether the table it takes away is still in service or
//! already disabled.
//!
//! Nothing here waits for a span to pass: the journal table's due instant is seeded through the
//! store, so no row's outcome depends on how fast the host runs.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_s3_amazons3::state::{
    INVALID_REQUEST_CODE, INVALID_REQUEST_STATUS, MAX_DIRECTORY_BUCKET_NAME_CHARS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, router_with_engine, send, send_bytes, Answer};
use super::bucket_metadata_configuration::{
    create_metadata_configuration, get_metadata_configuration, inside, text as element_text,
    ANNOTATION_ROLE, KMS_KEY_ARN, XMLNS,
};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::kms_key_references::copy_object;
use super::metadata_annotation_table_update_refusals::given_the_journal_table_falls_due_at;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_annotation_removal::delete_annotation;
use super::object_annotations::{get_annotation, put_annotation};

/// The refusal every call asking a DIRECTORY bucket for annotations earns.
const NOT_IMPLEMENTED_CODE: &str = "NotImplemented";
/// See [`NOT_IMPLEMENTED_CODE`] — the status the rule publishes for it: "the request returns
/// HTTP 501 (Not Implemented)" (`CopyObjectRequest$AnnotationDirective`).
const NOT_IMPLEMENTED_STATUS: u16 = 501;
/// See [`NOT_IMPLEMENTED_CODE`] — the sentence that refusal carries. Spelled out here rather
/// than read from the service's own constants, so this suite pins the wire contract a client
/// branches on and not the implementation's spelling of it: fixed text about the CAPABILITY of
/// the bucket the call addressed, with nothing of the request in it.
const ANNOTATIONS_UNSUPPORTED_MESSAGE: &str = "This bucket does not support Object Annotation.";
/// See [`NOT_IMPLEMENTED_CODE`] — the sentence a COPY that would carry a source object's
/// annotations into such a bucket carries instead, which is about the copy and the remedy the
/// model states for it ("use `EXCLUDE` to copy objects to directory buckets without errors",
/// `CopyObjectRequest$AnnotationDirective`) rather than about the addressed bucket's
/// capability. Spelled out here for the reason [`ANNOTATIONS_UNSUPPORTED_MESSAGE`] is.
const COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE: &str =
    "Annotations are not supported for S3 directory buckets.";

/// The sentence an update that disables the ANNOTATION table while carrying an encryption
/// configuration for it is refused with — spelled out here for the reason
/// [`ANNOTATIONS_UNSUPPORTED_MESSAGE`] is.
const ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE: &str =
    "When you're disabling an annotation table, you can't change its encryption configuration. \
     To disable the annotation table, remove the encryption configuration from the request, and \
     then try again.";

/// See [`ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE`] — the same sentence about the INVENTORY
/// table, the other table of a metadata configuration whose update carries that container.
const INVENTORY_DISABLE_WITH_ENCRYPTION_MESSAGE: &str =
    "When you're disabling an inventory table, you can't change its encryption configuration. \
     To disable the inventory table, remove the encryption configuration from the request, and \
     then try again.";

/// A second IAM role ARN of the same shape as [`ANNOTATION_ROLE`], so a row can ask the update
/// to re-point the annotation table at another role in the same request.
const ANOTHER_ANNOTATION_ROLE: &str = "arn:aws:iam::000000000000:role/s3-metadata-annotations-2";

/// `GET /<bucket>/<key>?annotation&x-id=ListObjectAnnotations` — `ListObjectAnnotations`, whose
/// `x-id` literal is what the model binds to separate it from `GetObjectAnnotation` on the same
/// method, path and `?annotation`.
async fn list_annotations(router: &MultiServiceRouter, bucket_name: &str, key: &str) -> Answer {
    let uri = format!("/{bucket_name}/{key}?annotation&x-id=ListObjectAnnotations");
    send_bytes(router, "GET", &uri, &[], b"").await
}

/// An object to address the annotation calls at, failing the test when the service did not
/// store it.
async fn object(router: &MultiServiceRouter, bucket_name: &str, key: &str, body: &[u8]) {
    let written = put_object(router, bucket_name, key, body, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object {key:?} in {bucket_name:?} must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
}

/// One row of the directory-bucket table: a bucket of that kind, the key an annotation call
/// addresses in it, and the annotation's name.
struct ZonalRow {
    case: &'static str,
    bucket: String,
    zone_id: &'static str,
    key: &'static str,
    annotation: &'static str,
}

fn zonal_rows() -> Vec<ZonalRow> {
    // "Directory bucket names must be between 3 (min) and 63 (max) characters long" (Amazon S3
    // User Guide, *Directory bucket naming rules*), the WHOLE name included, so the longest
    // row's name is of exactly that many characters.
    let zone = "use1-az6";
    let suffix = format!("--{zone}--x-s3");
    let stem = "a".repeat(MAX_DIRECTORY_BUCKET_NAME_CHARS - suffix.len());
    vec![
        ZonalRow {
            case: "a short stem, a flat key",
            bucket: "zan--use1-az4--x-s3".to_string(),
            zone_id: "use1-az4",
            key: "data.json",
            annotation: "review",
        },
        ZonalRow {
            case: "a hyphenated stem carrying digits, a key over path segments",
            bucket: "annotation-plane-2--use1-az5--x-s3".to_string(),
            zone_id: "use1-az5",
            key: "reports/2026/q1/summary.txt",
            annotation: "owner-1",
        },
        ZonalRow {
            case: "a name at the published 63-character ceiling",
            bucket: format!("{stem}{suffix}"),
            zone_id: zone,
            key: "payload.bin",
            annotation: "team.review",
        },
    ]
}

/// RULE: every call that asks a directory bucket for an object's annotations — the four
/// annotation operations, and a copy whose directive would carry a source object's annotations
/// into one — is refused HTTP 501 `NotImplemented` under the fixed sentence its own error class
/// publishes, records nothing, and leaves the object it addressed exactly as it was, while the
/// same annotation lands and reads back on a general purpose bucket.
#[tokio::test]
async fn an_annotation_call_against_a_directory_bucket_states_the_buckets_capability() {
    let router = router();

    // The positive control, and the source every copy below is made from: a general purpose
    // bucket, where the same names and payloads are served.
    let general = "annotation-sentence-control";
    bucket(&router, general).await;

    for row in zonal_rows() {
        let ZonalRow {
            case,
            bucket: zonal,
            zone_id,
            key,
            annotation,
        } = &row;
        directory_bucket(&router, zonal, zone_id).await;
        let bytes = format!("bytes of {case}").into_bytes();
        object(&router, zonal, key, &bytes).await;
        object(&router, general, key, &bytes).await;

        // The same annotation on the general purpose bucket is served and reads back, so what
        // the refusals below are about is the KIND of bucket and not the name, the key or the
        // payload the row carries.
        let served = put_annotation(&router, general, key, annotation, b"payload", &[]).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the control write must be served, got {} with body {:?}",
            served.status,
            text(&served)
        );
        let read_back = get_annotation(&router, general, key, annotation).await;
        assert_eq!(
            read_back.body.as_ref(),
            b"payload",
            "case {case:?}: the control read must answer the payload, got {:?}",
            text(&read_back)
        );

        let copied = copy_object(
            &router,
            zonal,
            "copied.txt",
            &format!("/{general}/{key}"),
            &[("x-amz-object-annotation-directive", "COPY")],
        )
        .await;
        let refusals = [
            (
                "PutObjectAnnotation",
                put_annotation(&router, zonal, key, annotation, b"payload", &[]).await,
                ANNOTATIONS_UNSUPPORTED_MESSAGE,
            ),
            (
                "GetObjectAnnotation",
                get_annotation(&router, zonal, key, annotation).await,
                ANNOTATIONS_UNSUPPORTED_MESSAGE,
            ),
            (
                "ListObjectAnnotations",
                list_annotations(&router, zonal, key).await,
                ANNOTATIONS_UNSUPPORTED_MESSAGE,
            ),
            (
                "DeleteObjectAnnotation",
                delete_annotation(&router, zonal, key, annotation, "", &[]).await,
                ANNOTATIONS_UNSUPPORTED_MESSAGE,
            ),
            (
                "CopyObject asking for the source's annotations",
                copied,
                COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE,
            ),
        ];

        for (call, refused, sentence) in &refusals {
            assert_eq!(
                refused.status, NOT_IMPLEMENTED_STATUS,
                "case {case:?} / {call}: expected HTTP {NOT_IMPLEMENTED_STATUS}, got {} with \
                 body {:?}",
                refused.status,
                text(refused)
            );
            assert_eq!(
                refused.error_code(),
                NOT_IMPLEMENTED_CODE,
                "case {case:?} / {call}: expected the error code {NOT_IMPLEMENTED_CODE:?}, got \
                 {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                *sentence,
                "case {case:?} / {call}: expected the published sentence {sentence:?}, got {:?}",
                refused.error_message()
            );
        }

        // Nothing was recorded and nothing was taken away: the object the calls addressed still
        // answers its bytes.
        let intact = get_object(&router, zonal, key, "", &[]).await;
        assert_eq!(
            intact.status, 200,
            "case {case:?}: the addressed object must be left intact, got {} with body {:?}",
            intact.status,
            text(&intact)
        );
        assert_eq!(
            intact.body.as_ref(),
            bytes.as_slice(),
            "case {case:?}: the addressed object's bytes must be unchanged, got {:?}",
            text(&intact)
        );
    }
}

/// The `EncryptionConfiguration` container naming `algorithm`, with the KMS key ARN beside it
/// where the algorithm is the KMS one — "if server-side encryption with Key Management Service
/// (KMS) keys (SSE-KMS) is specified, you must also specify the KMS key Amazon Resource Name
/// (ARN)" (`MetadataTableEncryptionConfiguration$KmsKeyArn`), so a row carrying that algorithm
/// is not refused for the key instead of for the rule it is about.
fn encryption_of(algorithm: &str) -> String {
    let key = match algorithm {
        "aws:kms" => format!("<KmsKeyArn>{KMS_KEY_ARN}</KmsKeyArn>"),
        _ => String::new(),
    };
    format!(
        "<EncryptionConfiguration><SseAlgorithm>{algorithm}</SseAlgorithm>{key}\
         </EncryptionConfiguration>"
    )
}

/// The `MetadataConfiguration` every row below starts from: a journal table, and both of the
/// tables an update can take away in service, so each update has a table of the configuration
/// to be about.
fn starting_configuration() -> String {
    format!(
        "<MetadataConfiguration xmlns=\"{XMLNS}\">\
         <JournalTableConfiguration><RecordExpiration>\
         <Expiration>DISABLED</Expiration>\
         </RecordExpiration></JournalTableConfiguration>\
         <InventoryTableConfiguration>\
         <ConfigurationState>ENABLED</ConfigurationState>\
         </InventoryTableConfiguration>\
         <AnnotationTableConfiguration>\
         <ConfigurationState>ENABLED</ConfigurationState>\
         <Role>{ANNOTATION_ROLE}</Role>\
         </AnnotationTableConfiguration>\
         </MetadataConfiguration>"
    )
}

/// Which table an update is about, which is what decides the document it carries, the container
/// a read reports the table in and the table the refusal's sentence names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Annotation,
    Inventory,
}

impl Table {
    /// The subresource the model binds that table's update to.
    fn subresource(self) -> &'static str {
        match self {
            Table::Annotation => "metadataAnnotationTable",
            Table::Inventory => "metadataInventoryTable",
        }
    }

    /// The container `GetBucketMetadataConfiguration` reports that table in.
    fn container(self) -> &'static str {
        match self {
            Table::Annotation => "AnnotationTableConfigurationResult",
            Table::Inventory => "InventoryTableConfigurationResult",
        }
    }

    /// The sentence a disable of that table carrying an encryption configuration is refused
    /// with.
    fn sentence(self) -> &'static str {
        match self {
            Table::Annotation => ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE,
            Table::Inventory => INVENTORY_DISABLE_WITH_ENCRYPTION_MESSAGE,
        }
    }

    /// That table's update document, naming `state`, the `Role` the call re-points the table at
    /// when the row names one and the table takes one, and an `EncryptionConfiguration` when the
    /// row carries one.
    fn updates(self, state: &str, role: Option<&str>, encryption: Option<&str>) -> String {
        let encryption = encryption.map_or(String::new(), encryption_of);
        match self {
            Table::Annotation => {
                let role = role.map_or(String::new(), |role| format!("<Role>{role}</Role>"));
                format!(
                    "<AnnotationTableConfiguration xmlns=\"{XMLNS}\">\
                     <ConfigurationState>{state}</ConfigurationState>{encryption}{role}\
                     </AnnotationTableConfiguration>"
                )
            }
            // `InventoryTableConfigurationUpdates` carries no `Role` member
            // (`smithy_query(query="shape",shape="InventoryTableConfigurationUpdates")`).
            Table::Inventory => format!(
                "<InventoryTableConfiguration xmlns=\"{XMLNS}\">\
                 <ConfigurationState>{state}</ConfigurationState>{encryption}\
                 </InventoryTableConfiguration>"
            ),
        }
    }
}

/// One row of the disable-with-encryption table.
struct DisableRow {
    case: &'static str,
    table: Table,
    /// The algorithm the refused request's encryption configuration names.
    algorithm: &'static str,
    /// The role the refused request re-points the table at, where the table takes one.
    role: Option<&'static str>,
    /// Whether the table has already been taken away before the refused request is sent, so the
    /// rule is driven both against a table in service and against one already disabled.
    already_disabled: bool,
}

fn disable_rows() -> Vec<DisableRow> {
    vec![
        DisableRow {
            case: "the annotation table in service, S3 managed encryption",
            table: Table::Annotation,
            algorithm: "AES256",
            role: None,
            already_disabled: false,
        },
        DisableRow {
            case: "the annotation table in service, KMS encryption and another role",
            table: Table::Annotation,
            algorithm: "aws:kms",
            role: Some(ANOTHER_ANNOTATION_ROLE),
            already_disabled: false,
        },
        DisableRow {
            case: "the annotation table already disabled, S3 managed encryption",
            table: Table::Annotation,
            algorithm: "AES256",
            role: None,
            already_disabled: true,
        },
        DisableRow {
            case: "the inventory table in service, KMS encryption",
            table: Table::Inventory,
            algorithm: "aws:kms",
            role: None,
            already_disabled: false,
        },
        DisableRow {
            case: "the inventory table already disabled, S3 managed encryption",
            table: Table::Inventory,
            algorithm: "AES256",
            role: None,
            already_disabled: true,
        },
    ]
}

/// `PUT /<bucket>?<subresource>` — one of the metadata-table updates, with `payload` as its
/// container.
async fn update(
    router: &MultiServiceRouter,
    bucket: &str,
    subresource: &str,
    payload: &str,
) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?{subresource}"),
        &[],
        payload,
    )
    .await
}

/// The `ConfigurationState` the read `body` reports inside `container`.
fn reported_state(body: &str, container: &str) -> Option<String> {
    inside(body, container).and_then(|inner| element_text(inner, "ConfigurationState"))
}

/// RULE: an update that takes one of an S3 Metadata configuration's tables away cannot change
/// that table's encryption in the same request — S3 answers HTTP 400 `InvalidRequest` under the
/// sentence that states the combination refused and the member to drop, about the table the
/// request was about — writes nothing, and serves the identical disable with the encryption
/// configuration left out.
#[tokio::test]
async fn a_disable_carrying_an_encryption_configuration_states_the_table_and_the_remedy() {
    let (router, engine) = router_with_engine();

    for (index, row) in disable_rows().iter().enumerate() {
        let DisableRow {
            case,
            table,
            algorithm,
            role,
            already_disabled,
        } = row;
        let bucket_name = format!("disable-with-encryption-{index}");
        create_bucket(&router, &bucket_name, None, None).await;
        let created =
            create_metadata_configuration(&router, &bucket_name, &[], &starting_configuration())
                .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the configuration must be created first, got {} with body {:?}",
            created.status,
            text(&created)
        );
        // The journal table is in service, so nothing below is refused for ITS status. The
        // instant it falls due is seeded through the store rather than waited for.
        given_the_journal_table_falls_due_at(
            &engine,
            &bucket_name,
            SystemTime::now() - Duration::from_secs(1),
        );

        let state_before = match already_disabled {
            true => {
                let taken_away = update(
                    &router,
                    &bucket_name,
                    table.subresource(),
                    &table.updates("DISABLED", None, None),
                )
                .await;
                assert_eq!(
                    taken_away.status, 200,
                    "case {case:?}: the plain disable must be served, got {} with body {:?}",
                    taken_away.status,
                    text(&taken_away)
                );
                "DISABLED"
            }
            false => "ENABLED",
        };

        let refused = update(
            &router,
            &bucket_name,
            table.subresource(),
            &table.updates("DISABLED", *role, Some(algorithm)),
        )
        .await;
        assert_eq!(
            refused.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_CODE,
            "case {case:?}: expected the error code {INVALID_REQUEST_CODE:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            table.sentence(),
            "case {case:?}: expected the published sentence {:?}, got {:?}",
            table.sentence(),
            refused.error_message()
        );

        // Nothing was written: the table still reports the state it reported before the refused
        // request, so the refusal is not a silent half-update.
        let body = text(&get_metadata_configuration(&router, &bucket_name, &[]).await);
        assert_eq!(
            reported_state(&body, table.container()).as_deref(),
            Some(state_before),
            "case {case:?}: a refused update must change nothing, got {body:?}"
        );

        // The identical disable with the encryption configuration left out — the remedy the
        // sentence states — is served, and the read reports the table taken away.
        let served = update(
            &router,
            &bucket_name,
            table.subresource(),
            &table.updates("DISABLED", *role, None),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the same disable without the encryption must be served, got {} with \
             body {:?}",
            served.status,
            text(&served)
        );
        let after = text(&get_metadata_configuration(&router, &bucket_name, &[]).await);
        assert_eq!(
            reported_state(&after, table.container()).as_deref(),
            Some("DISABLED"),
            "case {case:?}: the served disable must be what the read reports, got {after:?}"
        );
    }
}
