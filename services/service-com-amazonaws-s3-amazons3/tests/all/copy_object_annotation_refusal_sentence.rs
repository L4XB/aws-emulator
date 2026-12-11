// SPDX-License-Identifier: CC0-1.0

//! What a `CopyObject` into a DIRECTORY bucket that would carry the source object's annotations
//! SAYS — the sentence a client branches on, a tool asserts against and an operator reads out
//! of a CLI error — and that it stays distinct from the sentence the four object-annotation
//! operations earn against the same kind of bucket.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object-round-trip and annotation suites in this crate own), so what is
//! pinned is the wire behaviour — status, error code and `<Message>` — plus what the
//! destination key and the source's annotations read back as afterwards.
//!
//! The rule under test: "for directory buckets, annotations are not supported. Use `EXCLUDE` to
//! copy objects to directory buckets without errors. If you specify `COPY` for a directory
//! bucket, the request returns HTTP 501 (Not Implemented)"
//! (`CopyObjectRequest$AnnotationDirective`, whose default is `COPY`: "if this header isn't
//! specified, `COPY` is the default behavior") — so such a copy is refused HTTP 501
//! `NotImplemented` under the fixed sentence that states the copy and its remedy, writes
//! nothing, takes nothing away from the source, and the identical copy stating `EXCLUDE` lands
//! the source bytes.
//!
//! That sentence is the COPY's, not the annotation API's: the four annotation operations
//! addressed at a directory bucket state the capability of the bucket instead, and the two
//! classes are told apart by nothing else, so a row checks they differ.
//!
//! The rows differ along what the rule generalises over: whether the request STATES the
//! directive (an explicit `COPY`) or leaves it to the modelled default, how many annotations
//! the source carries, the zone and the FORM and SIZE of the destination bucket's name (a short
//! stem, a hyphenated stem carrying digits, a name at the published 63-character ceiling), the
//! form of the destination key (flat, and spelled over path segments), and whether the
//! destination key already holds an object of its own.

use service_com_amazonaws_s3_amazons3::state::MAX_DIRECTORY_BUCKET_NAME_CHARS;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::kms_key_references::copy_object;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_annotation_removal::delete_annotation;
use super::object_annotations::{get_annotation, put_annotation};

/// The code every refusal below carries.
const NOT_IMPLEMENTED_CODE: &str = "NotImplemented";
/// See [`NOT_IMPLEMENTED_CODE`] — the status the rule publishes: "the request returns HTTP 501
/// (Not Implemented)" (`CopyObjectRequest$AnnotationDirective`).
const NOT_IMPLEMENTED_STATUS: u16 = 501;
/// See [`NOT_IMPLEMENTED_CODE`] — the sentence the COPY's refusal carries, spelled out here
/// rather than read from the service's own constants, so this suite pins the wire contract a
/// client branches on and not the implementation's spelling of it: fixed text about the copy
/// and the kind of destination bucket, with nothing of the request in it.
const COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE: &str =
    "Annotations are not supported for S3 directory buckets.";
/// See [`NOT_IMPLEMENTED_CODE`] — the sentence the four OBJECT-ANNOTATION operations earn
/// against such a bucket, which the copy's must not be.
const ANNOTATIONS_UNSUPPORTED_MESSAGE: &str = "This bucket does not support Object Annotation.";

/// The header the model binds `CopyObjectRequest$AnnotationDirective` to.
const ANNOTATION_DIRECTIVE_HEADER: &str = "x-amz-object-annotation-directive";

/// `HEAD /<bucket>/<key>` — what the destination key reads back as.
async fn head_object(router: &MultiServiceRouter, bucket_name: &str, key: &str) -> Answer {
    send_bytes(router, "HEAD", &format!("/{bucket_name}/{key}"), &[], b"").await
}

/// An object, failing the test when the service did not store it.
async fn object(router: &MultiServiceRouter, bucket_name: &str, key: &str, body: &[u8]) {
    let written = put_object(router, bucket_name, key, body, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object {key:?} in {bucket_name:?} must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
}

/// One row of the refusal table.
struct Row {
    case: &'static str,
    /// The directive the refused copy states, or `None` to leave it to the modelled default.
    directive: Option<&'static str>,
    /// The annotations the source object carries.
    annotations: &'static [&'static str],
    /// The destination directory bucket and the zone it is placed in.
    destination_bucket: String,
    zone_id: &'static str,
    /// The source key, which is also the destination key's shape driver below.
    source_key: &'static str,
    destination_key: &'static str,
    /// Whether the destination key already holds an object of its own, so the refusal is driven
    /// both at an empty key and over a live object the copy must leave alone.
    destination_occupied: bool,
}

fn rows() -> Vec<Row> {
    // "Directory bucket names must be between 3 (min) and 63 (max) characters long" (Amazon S3
    // User Guide, *Directory bucket naming rules*), the WHOLE name included, so the longest
    // row's name is of exactly that many characters.
    let zone = "use1-az6";
    let suffix = format!("--{zone}--x-s3");
    let stem = "c".repeat(MAX_DIRECTORY_BUCKET_NAME_CHARS - suffix.len());
    vec![
        Row {
            case: "no directive, which is the default COPY, over one annotation",
            directive: None,
            annotations: &["review"],
            destination_bucket: "copy-ann--use1-az4--x-s3".to_string(),
            zone_id: "use1-az4",
            source_key: "with-annotations.csv",
            destination_key: "landed.csv",
            destination_occupied: false,
        },
        Row {
            case: "an explicit COPY over several annotations, a key over path segments",
            directive: Some("COPY"),
            annotations: &["owner", "stage", "team.review"],
            destination_bucket: "copy-ann-plane-2--use1-az5--x-s3".to_string(),
            zone_id: "use1-az5",
            source_key: "reports/2026/q1/summary.txt",
            destination_key: "reports/2026/q1/copied.txt",
            destination_occupied: false,
        },
        Row {
            case: "an explicit COPY at a destination key already holding an object",
            directive: Some("COPY"),
            annotations: &["owner-1"],
            destination_bucket: "copy-ann-occupied--use1-az4--x-s3".to_string(),
            zone_id: "use1-az4",
            source_key: "payload.bin",
            destination_key: "already-there.bin",
            destination_occupied: true,
        },
        Row {
            case: "no directive over one annotation, a name at the 63-character ceiling",
            directive: None,
            annotations: &["review"],
            destination_bucket: format!("{stem}{suffix}"),
            zone_id: zone,
            source_key: "ceiling/object.json",
            destination_key: "ceiling/copied.json",
            destination_occupied: false,
        },
    ]
}

/// RULE: a `CopyObject` into a directory bucket whose annotation directive would carry the
/// source object's annotations — stated as `COPY` or left to the modelled default — is refused
/// HTTP 501 `NotImplemented` under the fixed sentence that states the copy and its remedy,
/// writes nothing at the destination key, leaves the source's annotations intact, and the
/// identical copy stating `EXCLUDE` lands the source bytes.
#[tokio::test]
async fn a_copy_carrying_annotations_into_a_directory_bucket_states_the_copys_remedy() {
    let router = router();
    let general = "copy-annotation-sentence-source";
    bucket(&router, general).await;

    for row in rows() {
        let Row {
            case,
            directive,
            annotations,
            destination_bucket,
            zone_id,
            source_key,
            destination_key,
            destination_occupied,
        } = &row;
        directory_bucket(&router, destination_bucket, zone_id).await;

        let bytes = format!("bytes of {case}").into_bytes();
        object(&router, general, source_key, &bytes).await;
        for annotation in *annotations {
            let written =
                put_annotation(&router, general, source_key, annotation, b"payload", &[]).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: the source's annotation {annotation:?} must be written first, \
                 got {} with body {:?}",
                written.status,
                text(&written)
            );
        }
        let occupying = b"bytes already at the destination key".as_slice();
        if *destination_occupied {
            object(&router, destination_bucket, destination_key, occupying).await;
        }

        let headers: Vec<(&str, &str)> = directive
            .map(|value| vec![(ANNOTATION_DIRECTIVE_HEADER, value)])
            .unwrap_or_default();
        let refused = copy_object(
            &router,
            destination_bucket,
            destination_key,
            &format!("/{general}/{source_key}"),
            &headers,
        )
        .await;
        assert_eq!(
            refused.status, NOT_IMPLEMENTED_STATUS,
            "case {case:?}: expected HTTP {NOT_IMPLEMENTED_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            NOT_IMPLEMENTED_CODE,
            "case {case:?}: expected the error code {NOT_IMPLEMENTED_CODE:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE,
            "case {case:?}: expected the published sentence \
             {COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE:?}, got {:?}",
            refused.error_message()
        );

        // The refused copy wrote nothing: an empty destination key is still empty, and one
        // already holding an object still answers that object's bytes.
        let destination = head_object(&router, destination_bucket, destination_key).await;
        match destination_occupied {
            false => assert_eq!(
                destination.status, 404,
                "case {case:?}: a refused copy must write nothing at the destination key, got {}",
                destination.status
            ),
            true => {
                let held = get_object(&router, destination_bucket, destination_key, "", &[]).await;
                assert_eq!(
                    held.body.as_ref(),
                    occupying,
                    "case {case:?}: a refused copy must leave the destination object as it was, \
                     got {:?}",
                    text(&held)
                );
            }
        }

        // And it took nothing away from the source: every annotation it would have carried
        // still reads back.
        for annotation in *annotations {
            let intact = get_annotation(&router, general, source_key, annotation).await;
            assert_eq!(
                intact.status, 200,
                "case {case:?}: the source's annotation {annotation:?} must survive, got {} with \
                 body {:?}",
                intact.status,
                text(&intact)
            );
            assert_eq!(
                intact.body.as_ref(),
                b"payload",
                "case {case:?}: the source's annotation {annotation:?} must read back its \
                 payload, got {:?}",
                text(&intact)
            );
        }

        // The remedy the sentence names: the identical copy stating EXCLUDE lands the source
        // bytes at that same key.
        let served = copy_object(
            &router,
            destination_bucket,
            destination_key,
            &format!("/{general}/{source_key}"),
            &[(ANNOTATION_DIRECTIVE_HEADER, "EXCLUDE")],
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the same copy excluding annotations must be served, got {} with body \
             {:?}",
            served.status,
            text(&served)
        );
        let landed = get_object(&router, destination_bucket, destination_key, "", &[]).await;
        assert_eq!(
            landed.body.as_ref(),
            bytes.as_slice(),
            "case {case:?}: the served copy must have landed the source bytes, got {:?}",
            text(&landed)
        );
    }
}

/// RULE, the other side: the sentence the COPY's refusal carries is not the one the four
/// OBJECT-ANNOTATION operations earn against the same directory bucket — the two refusal
/// classes stay distinct, the status and the code being identical.
#[tokio::test]
async fn the_copys_refusal_and_the_annotation_operations_refusal_say_different_things() {
    assert_ne!(
        COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE, ANNOTATIONS_UNSUPPORTED_MESSAGE,
        "the two refusal classes must not be told to a caller in the same sentence"
    );

    let router = router();
    let general = "copy-annotation-distinct-source";
    bucket(&router, general).await;
    let source_key = "annotated.csv";
    object(&router, general, source_key, b"source bytes").await;
    let written = put_annotation(&router, general, source_key, "review", b"payload", &[]).await;
    assert_eq!(
        written.status, 200,
        "the source's annotation must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    let zonal = "copy-annotation-distinct--use1-az4--x-s3";
    directory_bucket(&router, zonal, "use1-az4").await;
    let key = "data.json";
    object(&router, zonal, key, b"{}").await;

    let copied = copy_object(
        &router,
        zonal,
        "copied.csv",
        &format!("/{general}/{source_key}"),
        &[(ANNOTATION_DIRECTIVE_HEADER, "COPY")],
    )
    .await;
    let annotation_calls = [
        (
            "PutObjectAnnotation",
            put_annotation(&router, zonal, key, "review", b"payload", &[]).await,
        ),
        (
            "GetObjectAnnotation",
            get_annotation(&router, zonal, key, "review").await,
        ),
        (
            "ListObjectAnnotations",
            send_bytes(
                &router,
                "GET",
                &format!("/{zonal}/{key}?annotation&x-id=ListObjectAnnotations"),
                &[],
                b"",
            )
            .await,
        ),
        (
            "DeleteObjectAnnotation",
            delete_annotation(&router, zonal, key, "review", "", &[]).await,
        ),
    ];

    for (call, refused) in &annotation_calls {
        assert_eq!(
            refused.status, NOT_IMPLEMENTED_STATUS,
            "case {call}: expected HTTP {NOT_IMPLEMENTED_STATUS}, got {} with body {:?}",
            refused.status,
            text(refused)
        );
        assert_eq!(
            refused.error_code(),
            NOT_IMPLEMENTED_CODE,
            "case {call}: expected the error code {NOT_IMPLEMENTED_CODE:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            ANNOTATIONS_UNSUPPORTED_MESSAGE,
            "case {call}: expected the annotation operations' sentence \
             {ANNOTATIONS_UNSUPPORTED_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
    }

    assert_eq!(
        copied.error_message(),
        COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE,
        "the copy's refusal must carry its own sentence {COPY_ANNOTATIONS_UNSUPPORTED_MESSAGE:?}, \
         got {:?}",
        copied.error_message()
    );
    assert_eq!(
        copied.status, NOT_IMPLEMENTED_STATUS,
        "the copy's refusal must carry HTTP {NOT_IMPLEMENTED_STATUS}, got {} with body {:?}",
        copied.status,
        text(&copied)
    );
    assert_eq!(
        copied.error_code(),
        NOT_IMPLEMENTED_CODE,
        "the copy's refusal must carry the error code {NOT_IMPLEMENTED_CODE:?}, got {:?}",
        copied.error_code()
    );
}
