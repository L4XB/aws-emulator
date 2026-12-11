// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata the OTHER writes carry, as a read of the object states it.
//!
//! "When uploading an object, you can also assign metadata to the object. You provide this
//! optional information as a name-value pair when you send a PUT or POST Object request"
//! (`PutObjectRequest$Metadata`), and a copy (`CopyObjectRequest$Metadata`) and a multipart
//! initiation (`CreateMultipartUploadRequest$Metadata`) carry the very same pairs, each bound
//! `httpPrefixHeaders "x-amz-meta-"`.
//!
//! RULE: a user-metadata value is OPAQUE to Amazon S3 — the model declares no encoding, charset
//! or canonical form on `Metadata`, on `MetadataValue` or on any member that carries it — so
//! whichever write stored the pairs, a read reports the value THAT write sent, byte for byte.
//! An RFC 2047 encoded word (`=?UTF-8?B?…?=` / `=?UTF-8?Q?…?=`) is the caller's own text for
//! stating text a header field value cannot carry as itself: the service does not choose
//! between the two encodings, does not read either and never re-spells one as the other.
//!
//! The same rule through the plain write and its readers is pinned beside this suite
//! ([`super::object_user_metadata_opaque_values`]), whose table this one leaves the value forms
//! to: what the rows here differ along is the WRITE.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the exact bytes of the header each reader carries.

use super::bucket_lifecycle::{router, send_bytes};
use super::multipart_upload_completion::{complete, completion_payload, upload_part};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_user_metadata_opaque_values::{
    b_word, carried, head_object, NOTE_HEADER, TEXT,
};

/// RULE: whichever write stored the metadata — the write itself, a copy that replaces the
/// source's pairs, a copy that keeps them, or the completion of a multipart upload whose
/// initiation carried them — the value a read reports is the value that write sent.
///
/// The spellings are chosen so a re-encoding cannot hide: the source is written as a `B` word
/// and the replacing copy sends a `Q` word, so each object's value is the other's re-spelling
/// if anything on the path reads one.
#[tokio::test]
async fn every_write_that_carries_metadata_stores_the_value_it_sent() {
    let router = router();
    let bucket_name = "metadata-opaque-write-paths";
    bucket(&router, bucket_name).await;
    let sent = b_word(TEXT);
    let replacement = "=?UTF-8?Q?caf=C3=A9?=";

    let source = put_object(
        &router,
        bucket_name,
        "source.txt",
        b"payload",
        &[(NOTE_HEADER, sent.as_str())],
    )
    .await;
    assert_eq!(
        source.status, 200,
        "the source must be written first, got {} with body {:?}",
        source.status,
        text(&source)
    );

    // A copy that REPLACES the metadata takes the REQUEST's pairs, in the request's spelling.
    let copy_source = format!("/{bucket_name}/source.txt");
    let replaced = send_bytes(
        &router,
        "PUT",
        &format!("/{bucket_name}/replaced.txt"),
        &[
            ("x-amz-copy-source", copy_source.as_str()),
            ("x-amz-metadata-directive", "REPLACE"),
            (NOTE_HEADER, replacement),
        ],
        b"",
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case \"a copy replacing the metadata\": expected the copy to be served, got {} with \
         body {:?}",
        replaced.status,
        text(&replaced)
    );

    // A copy that KEEPS it carries the source's stored value, which is the source's spelling.
    let kept = send_bytes(
        &router,
        "PUT",
        &format!("/{bucket_name}/kept.txt"),
        &[
            ("x-amz-copy-source", copy_source.as_str()),
            ("x-amz-metadata-directive", "COPY"),
        ],
        b"",
    )
    .await;
    assert_eq!(
        kept.status, 200,
        "case \"a copy keeping the metadata\": expected the copy to be served, got {} with body \
         {:?}",
        kept.status,
        text(&kept)
    );

    // And a multipart upload, whose metadata the INITIATION carried.
    let assembled = "assembled.txt";
    let initiated = send_bytes(
        &router,
        "POST",
        &format!("/{bucket_name}/{assembled}?uploads"),
        &[(NOTE_HEADER, sent.as_str())],
        b"",
    )
    .await;
    assert_eq!(
        initiated.status, 200,
        "case \"a completed multipart upload\": the initiation must be served, got {} with body \
         {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let etag = upload_part(
        &router,
        bucket_name,
        assembled,
        &upload_id,
        1,
        b"the part's bytes",
    )
    .await;
    let completed = complete(
        &router,
        bucket_name,
        assembled,
        &upload_id,
        &completion_payload(&[(1, etag)]),
        &[],
    )
    .await;
    assert_eq!(
        completed.status, 200,
        "case \"a completed multipart upload\": the completion must be served, got {} with body \
         {:?}",
        completed.status,
        text(&completed)
    );

    for (case, key, expected) in [
        ("the write itself", "source.txt", sent.as_str()),
        ("a copy replacing the metadata", "replaced.txt", replacement),
        ("a copy keeping the metadata", "kept.txt", sent.as_str()),
        ("a completed multipart upload", assembled, sent.as_str()),
    ] {
        for (reader, read) in [
            (
                "GetObject",
                get_object(&router, bucket_name, key, "", &[]).await,
            ),
            ("HeadObject", head_object(&router, bucket_name, key).await),
        ] {
            assert_eq!(
                read.status, 200,
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            let got = carried(&read, NOTE_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(expected.as_bytes()),
                "case {case:?}: {reader} must carry {expected:?} byte for byte, got {:?}",
                got.as_deref().map(String::from_utf8_lossy)
            );
        }
    }
}
