// SPDX-License-Identifier: CC0-1.0

//! What a SERVER-SIDE COPY carries across: the digests the copied bytes already have.
//!
//! `CopyObject` "creates a copy of an object that is already stored in Amazon S3" and
//! `UploadPartCopy` "uploads a part by copying data from an existing object as data source":
//! neither moves a byte through the client, which is what makes assembling, moving or re-keying
//! a multi-gibibyte object out of repeated server-side copies complete in server time rather
//! than at the speed bytes can be walked.
//!
//! The rule these two tests pin: the destination of a copy holds the source's bytes unchanged,
//! so it carries the entity tag and the checksum those bytes already carry, and the copy walks
//! none of them.
//!
//! * The entity tag identifies the object's CONTENTS — "the ETag reflects only changes to the
//!   contents of an object, not its metadata" (`CopyObjectResult$ETag`) — so a copy reports the
//!   tag the source recorded for those same bytes, in whichever form that tag has: the MD5
//!   digest of an object one write stored, or the dashed composition over the parts of one a
//!   multipart upload assembled, which "may or may not be an MD5 digest of the object data"
//!   (`CompleteMultipartUploadOutput$ETag`).
//! * A checksum under one algorithm is a function of the bytes alone, so the destination
//!   reports the value the source's own write arrived at — the digest held with those bytes
//!   rather than a second pass over them.
//!
//! The tables' rows differ along what the rule generalises over:
//!
//! 1. HOW the source came to be stored and how large it is — one whole-object write, an empty
//!    object, a multipart upload of uploaded parts, and a multipart upload assembled out of
//!    server-side part copies — asserting the tag, the checksum, the size and the bytes the
//!    destination reports;
//! 2. the published 5 GiB ceiling on ONE copy, end to end over the wire: a source of exactly
//!    `MAX_COPY_SOURCE_BYTES` bytes, assembled the documented way (`CreateMultipartUpload` +
//!    server-side `UploadPartCopy` + `CompleteMultipartUpload`), is copied in a single request
//!    and reads back at the head, the midpoint and the tail, while a source one byte larger is
//!    refused `InvalidRequest` and leaves nothing at the destination key.

use service_com_amazonaws_s3_amazons3::state::{INVALID_REQUEST_CODE, MAX_COPY_SOURCE_BYTES};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, expected_etag, put_object, text};

/// The sentence S3 refuses a copy past the ceiling with, whole — fixed text with the published
/// limit in it. Written out here rather than read off the service's own constant, so what is
/// pinned is what a client reads.
const TOO_LARGE_MESSAGE: &str =
    "The specified copy source is larger than the maximum allowable size for a copy source: \
     5368709120";

/// The bytes one server-side copy reads at most, as that sentence states them.
const LIMIT: usize = 5_368_709_120;

/// The bytes of the one object that really ARRIVES in the ceiling test: 20 MiB, a whole number
/// of which make up the ceiling, and each of them a size a part of a completed upload may carry
/// ("Part size: 5 MiB to 5 GiB", Amazon S3 User Guide, *Amazon S3 multipart upload limits*).
const SEED_BYTES: usize = 20 * 1024 * 1024;

/// How many of those the source at the ceiling is assembled from.
const PARTS_AT_THE_LIMIT: i32 = (LIMIT / SEED_BYTES) as i32;

/// `length` bytes spanning the whole 0..=255 range from a fixed seed — a 32-bit LCG (the
/// "ANSI C" multiplier and increment), taking the high byte of each step — so the payload is
/// byte-varied without anything random, and a span of it is recognisable.
fn seeded(seed: u32, length: usize) -> Vec<u8> {
    let mut state = seed;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 24) as u8
        })
        .collect()
}

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload`, answering the upload id.
async fn initiate(router: &MultiServiceRouter, name: &str, key: &str) -> String {
    let initiated = send(router, "POST", &format!("/{name}/{key}?uploads"), &[], "").await;
    assert_eq!(
        initiated.status,
        200,
        "an initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId")
}

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>&x-id=UploadPartCopy` carrying
/// `x-amz-copy-source` and `x-amz-copy-source-range` — `UploadPartCopy`, the server-side copy
/// into a part.
async fn part_copy(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    source: &str,
    range: &str,
) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!(
            "/{name}/{key}?partNumber={part_number}&uploadId={upload_id}&x-id=UploadPartCopy"
        ),
        &[
            ("x-amz-copy-source", source),
            ("x-amz-copy-source-range", range),
        ],
        b"",
    )
    .await
}

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` — `UploadPart`, the part a client sends
/// the bytes of.
async fn upload_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    body: &[u8],
) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber={part_number}&uploadId={upload_id}"),
        &[],
        body,
    )
    .await
}

/// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload`, with the parts list as the
/// payload.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    parts: &[(i32, String)],
) -> Answer {
    let elements: String = parts
        .iter()
        .map(|(number, etag)| {
            format!("<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag></Part>")
        })
        .collect();
    send(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[],
        &format!("<CompleteMultipartUpload>{elements}</CompleteMultipartUpload>"),
    )
    .await
}

/// `PUT /<bucket>/<key>?x-id=CopyObject` carrying `x-amz-copy-source` — `CopyObject`.
async fn copy_object(router: &MultiServiceRouter, name: &str, key: &str, source: &str) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?x-id=CopyObject"),
        &[("x-amz-copy-source", source)],
        b"",
    )
    .await
}

/// `HEAD /<bucket>/<key>` with the checksum mode enabled — "to retrieve the checksum, this mode
/// must be enabled" (`HeadObjectRequest$ChecksumMode`) — so one read reports the size, the tag
/// and the checksum of a stored object.
async fn head_object(router: &MultiServiceRouter, name: &str, key: &str) -> Answer {
    send(
        router,
        "HEAD",
        &format!("/{name}/{key}"),
        &[("x-amz-checksum-mode", "ENABLED")],
        "",
    )
    .await
}

/// `GET /<bucket>/<key>` over one byte range.
async fn ranged(router: &MultiServiceRouter, name: &str, key: &str, range: &str) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{key}"),
        &[("range", range)],
        b"",
    )
    .await
}

/// What a read reports about a stored object: its size, its entity tag, and the `CRC64NVME`
/// checksum every write that named no algorithm records
/// (`PutObjectOutput$ChecksumCRC64NVME`) beside the `ChecksumType` it carries.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    status: u16,
    content_length: Option<String>,
    etag: Option<String>,
    checksum: Option<String>,
    checksum_type: Option<String>,
}

impl Reported {
    fn of(answer: &Answer) -> Self {
        Self {
            status: answer.status,
            content_length: answer.header("content-length"),
            etag: answer.header("etag"),
            checksum: answer.header("x-amz-checksum-crc64nvme"),
            checksum_type: answer.header("x-amz-checksum-type"),
        }
    }
}

/// How a row's source object came to be stored.
enum Stored {
    /// One whole-object write of these bytes.
    OneWrite(Vec<u8>),
    /// A multipart upload the client sent each of these parts' bytes to.
    UploadedParts(Vec<Vec<u8>>),
    /// A multipart upload assembled out of SERVER-SIDE copies: `copies` parts, each the whole of
    /// an object of these bytes, named as a byte range of it, so nothing is copied through the
    /// client.
    CopiedParts { seed: Vec<u8>, copies: i32 },
}

impl Stored {
    /// How many bytes the assembled source holds.
    fn len(&self) -> usize {
        match self {
            Self::OneWrite(bytes) => bytes.len(),
            Self::UploadedParts(parts) => parts.iter().map(Vec::len).sum(),
            Self::CopiedParts { seed, copies } => seed.len() * *copies as usize,
        }
    }

    /// The `len` bytes of the assembled source starting at `first`: what a read of that span
    /// must answer, built from the bytes that went in rather than read back out of the store —
    /// and never more of them than the span asks for, a source at the ceiling being 5 GiB that
    /// nothing here holds as one buffer.
    fn span(&self, first: usize, len: usize) -> Vec<u8> {
        (first..first + len)
            .map(|offset| match self {
                Self::OneWrite(bytes) => bytes[offset],
                Self::UploadedParts(parts) => {
                    let mut skipped = 0usize;
                    for part in parts {
                        if offset < skipped + part.len() {
                            return part[offset - skipped];
                        }
                        skipped += part.len();
                    }
                    unreachable!("a span inside the source names a byte one of its parts holds")
                }
                Self::CopiedParts { seed, .. } => seed[offset % seed.len()],
            })
            .collect()
    }
}

/// Store the row's source object under `key`, through the operations that really assemble one.
async fn store_source(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    stored: &Stored,
    case: &str,
) {
    match stored {
        Stored::OneWrite(bytes) => {
            let written = put_object(router, name, key, bytes, &[]).await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: the source must be written, got {} with body {:?}",
                written.status,
                text(&written)
            );
        }
        Stored::UploadedParts(parts) => {
            let upload = initiate(router, name, key).await;
            let mut listed: Vec<(i32, String)> = Vec::new();
            for (index, part) in parts.iter().enumerate() {
                let number = i32::try_from(index + 1).expect("a part number");
                let uploaded = upload_part(router, name, key, &upload, number, part).await;
                assert_eq!(
                    uploaded.status,
                    200,
                    "case {case:?}: part {number} must be uploaded, got {} with body {:?}",
                    uploaded.status,
                    text(&uploaded)
                );
                listed.push((
                    number,
                    uploaded.header("etag").unwrap_or_else(|| {
                        panic!("case {case:?}: part {number} must report an ETag")
                    }),
                ));
            }
            let completed = complete(router, name, key, &upload, &listed).await;
            assert_eq!(
                completed.status,
                200,
                "case {case:?}: the completion must answer HTTP 200, got {} with body {:?}",
                completed.status,
                text(&completed)
            );
        }
        Stored::CopiedParts { seed, copies } => {
            let seed_key = seed_key_of(key);
            let written = put_object(router, name, &seed_key, seed, &[]).await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: the one object that really arrives must be written, got {} with \
                 body {:?}",
                written.status,
                text(&written)
            );
            let upload = initiate(router, name, key).await;
            let source = format!("/{name}/{seed_key}");
            let range = format!("bytes=0-{}", seed.len() - 1);
            let mut listed: Vec<(i32, String)> = Vec::new();
            for number in 1..=*copies {
                let copied =
                    part_copy(router, name, key, &upload, number, &source, &range).await;
                assert_eq!(
                    copied.status,
                    200,
                    "case {case:?}: the server-side copy into part {number} must answer HTTP 200, \
                     got {} with body {:?}",
                    copied.status,
                    text(&copied)
                );
                listed.push((
                    number,
                    copied.element("ETag").unwrap_or_else(|| {
                        panic!("case {case:?}: part {number} must report an ETag")
                    }),
                ));
            }
            let completed = complete(router, name, key, &upload, &listed).await;
            assert_eq!(
                completed.status,
                200,
                "case {case:?}: the completion must answer HTTP 200, got {} with body {:?}",
                completed.status,
                text(&completed)
            );
        }
    }
}

/// The key the one arriving object of a server-side assembly is written under.
fn seed_key_of(key: &str) -> String {
    format!("{key}.seed")
}

#[tokio::test]
async fn a_copy_carries_the_entity_tag_and_the_checksum_of_the_bytes_it_copied() {
    let router = router();
    let name = "copy-carries-digests";
    bucket(&router, name).await;

    let rows: Vec<(&str, Stored)> = vec![
        (
            "a source one write stored",
            Stored::OneWrite(seeded(7, 4_096)),
        ),
        ("an empty source", Stored::OneWrite(Vec::new())),
        (
            "a source a multipart upload of two uploaded parts assembled",
            Stored::UploadedParts(vec![seeded(11, 5 * 1024 * 1024), seeded(13, 1_024)]),
        ),
        (
            "a source assembled out of four server-side part copies",
            Stored::CopiedParts {
                seed: seeded(17, 5 * 1024 * 1024),
                copies: 4,
            },
        ),
    ];

    for (index, (case, stored)) in rows.iter().enumerate() {
        let key = format!("sources/source-{index}.bin");
        store_source(&router, name, &key, stored, case).await;

        let source = Reported::of(&head_object(&router, name, &key).await);
        assert_eq!(
            (source.status, source.content_length.as_deref()),
            (200, Some(stored.len().to_string().as_str())),
            "case {case:?}: the source must read back at the {} bytes it holds, got {source:?}",
            stored.len()
        );

        let destination = format!("copies/copy-{index}.bin");
        let copied = copy_object(&router, name, &destination, &format!("/{name}/{key}")).await;
        assert_eq!(
            copied.status,
            200,
            "case {case:?}: a copy of a source inside the ceiling must answer HTTP 200, got {} \
             with body {:?}",
            copied.status,
            text(&copied)
        );

        // What the copy ANSWERS about the object it created, and what a read of that object
        // reports afterwards, are the tag and the checksum of the copied bytes. The
        // destination is ONE object however the source was assembled, so its entity tag is the
        // digest of the bytes it holds — equal to the source's tag for a source one write
        // stored, and the digest of the whole object (no `-<parts>` suffix) for a source a
        // multipart upload assembled, whose composite tag describes parts the destination does
        // not have.
        let copied_bytes = stored.span(0, stored.len());
        let expected_tag = expected_etag(&copied_bytes);
        assert_eq!(
            copied.element("ETag").as_deref(),
            Some(expected_tag.as_str()),
            "case {case:?}: the copy must report the digest of the bytes it copied, got {:?} \
             against the source's {:?}",
            copied.element("ETag"),
            source.etag
        );
        assert_eq!(
            (
                copied.element("ChecksumCRC64NVME").as_deref(),
                copied.element("ChecksumType").as_deref()
            ),
            (source.checksum.as_deref(), source.checksum_type.as_deref()),
            "case {case:?}: the copy must report the checksum the copied bytes carry, got {:?} / \
             {:?} against the source's {:?} / {:?}",
            copied.element("ChecksumCRC64NVME"),
            copied.element("ChecksumType"),
            source.checksum,
            source.checksum_type
        );

        let read_back = Reported::of(&head_object(&router, name, &destination).await);
        assert_eq!(
            read_back,
            Reported {
                status: 200,
                content_length: Some(stored.len().to_string()),
                etag: Some(expected_tag.clone()),
                checksum: source.checksum.clone(),
                checksum_type: source.checksum_type.clone(),
            },
            "case {case:?}: a read of the destination must report the size, the tag and the \
             checksum of the copied bytes, got {read_back:?}"
        );

        // And the destination holds those bytes.
        if stored.len() > 0 {
            let whole = ranged(
                &router,
                name,
                &destination,
                &format!("bytes=0-{}", stored.len() - 1),
            )
            .await;
            let expected = stored.span(0, stored.len());
            assert_eq!(
                (whole.status, whole.body.as_ref() == expected.as_slice()),
                (206, true),
                "case {case:?}: the destination must hold the source's bytes, got {} with {} \
                 bytes",
                whole.status,
                whole.body.len()
            );
        }
    }
}

#[tokio::test]
async fn a_source_at_the_copy_ceiling_is_copied_in_one_request_and_one_byte_more_is_refused() {
    let router = router();
    let name = "copy-ceiling-end-to-end";
    bucket(&router, name).await;

    // The ceiling the service measures against and the sentence that states it are the same
    // 5 GiB.
    assert_eq!(
        MAX_COPY_SOURCE_BYTES,
        LIMIT as u64,
        "the ceiling the service measures against must be the published {LIMIT} bytes, got {}",
        MAX_COPY_SOURCE_BYTES
    );

    // The source of exactly the ceiling, assembled out of server-side copies of the one object
    // that really arrives: 20 MiB in, 5 GiB assembled.
    let at_limit = Stored::CopiedParts {
        seed: seeded(23, SEED_BYTES),
        copies: PARTS_AT_THE_LIMIT,
    };
    assert_eq!(
        at_limit.len(),
        LIMIT,
        "the assembled source must come to exactly {LIMIT} bytes, got {}",
        at_limit.len()
    );
    let at_limit_key = "sources/at-limit.bin";
    let over_limit_key = "sources/over-limit.bin";
    store_source(
        &router,
        name,
        at_limit_key,
        &at_limit,
        "exactly the ceiling",
    )
    .await;

    // And the source ONE BYTE past it: the same server-side copies, plus a single byte the
    // client does send.
    {
        let upload = initiate(&router, name, over_limit_key).await;
        let source = format!("/{name}/{}", seed_key_of(at_limit_key));
        let range = format!("bytes=0-{}", SEED_BYTES - 1);
        let mut listed: Vec<(i32, String)> = Vec::new();
        for number in 1..=PARTS_AT_THE_LIMIT {
            let copied = part_copy(
                &router,
                name,
                over_limit_key,
                &upload,
                number,
                &source,
                &range,
            )
            .await;
            assert_eq!(
                copied.status,
                200,
                "the server-side copy into part {number} must answer HTTP 200, got {} with body \
                 {:?}",
                copied.status,
                text(&copied)
            );
            listed.push((
                number,
                copied
                    .element("ETag")
                    .unwrap_or_else(|| panic!("part {number} must report an ETag")),
            ));
        }
        let last = PARTS_AT_THE_LIMIT + 1;
        let uploaded = upload_part(&router, name, over_limit_key, &upload, last, b"!").await;
        assert_eq!(
            uploaded.status,
            200,
            "the one-byte last part must be uploaded, got {} with body {:?}",
            uploaded.status,
            text(&uploaded)
        );
        listed.push((
            last,
            uploaded
                .header("etag")
                .expect("the last part must report an ETag"),
        ));
        let completed = complete(&router, name, over_limit_key, &upload, &listed).await;
        assert_eq!(
            completed.status,
            200,
            "the completion must answer HTTP 200, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
    }

    // Both sources read back at the sizes they were assembled to: the ceiling bounds a COPY,
    // not what this store holds.
    for (case, key, bytes) in [
        ("exactly the ceiling", at_limit_key, LIMIT),
        ("one byte past the ceiling", over_limit_key, LIMIT + 1),
    ] {
        let head = head_object(&router, name, key).await;
        assert_eq!(
            (head.status, head.header("content-length")),
            (200, Some(bytes.to_string())),
            "case {case:?}: the assembled source must report {bytes} bytes, got {} / {:?}",
            head.status,
            head.header("content-length")
        );
    }

    // A source of exactly the ceiling is copied in ONE request, and the destination is those
    // bytes: their size, their tag, their checksum.
    let source = Reported::of(&head_object(&router, name, at_limit_key).await);
    let destination = "copies/copy-of-at-limit.bin";
    let copied = copy_object(
        &router,
        name,
        destination,
        &format!("/{name}/{at_limit_key}"),
    )
    .await;
    assert_eq!(
        copied.status,
        200,
        "a copy of a source of exactly the ceiling must answer HTTP 200, got {} with body {:?}",
        copied.status,
        text(&copied)
    );
    let read_back = Reported::of(&head_object(&router, name, destination).await);
    assert_eq!(
        (
            read_back.status,
            read_back.content_length.as_deref(),
            read_back.checksum.as_deref(),
            read_back.checksum_type.as_deref()
        ),
        (
            200,
            Some(LIMIT.to_string()).as_deref(),
            source.checksum.as_deref(),
            source.checksum_type.as_deref()
        ),
        "the destination must report the size and the checksum of the copied bytes, got \
         {read_back:?} against the source's {source:?}"
    );
    // The destination is ONE object however the source was assembled, so its entity tag is a
    // digest of its bytes and carries no `-<parts>` suffix — the source here was assembled from
    // parts, and that composite tag describes parts the destination does not have.
    let copied_tag = read_back
        .etag
        .clone()
        .expect("the destination must report an entity tag");
    assert!(
        copied_tag.trim_matches('"').len() == 32
            && copied_tag.trim_matches('"').chars().all(|c| c.is_ascii_hexdigit())
            && !copied_tag.contains('-'),
        "the destination of a copy carries the digest of its own bytes, got {copied_tag:?} \
         against the source's {:?}",
        source.etag
    );

    // And it reads back byte for byte at the head, at the midpoint and at the tail. The midpoint
    // is deliberately not on a part boundary, so the span is taken out of the middle of one of
    // the windows the copy shares rather than at its edge.
    let midpoint = LIMIT / 2 + 12_345;
    for (case, range, first) in [
        ("the head", "bytes=0-63".to_string(), 0),
        (
            "the midpoint",
            format!("bytes={midpoint}-{}", midpoint + 63),
            midpoint,
        ),
        ("the tail", "bytes=-64".to_string(), LIMIT - 64),
    ] {
        let expected = at_limit.span(first, 64);
        let span = ranged(&router, name, destination, &range).await;
        assert_eq!(
            (span.status, span.body.as_ref() == expected.as_slice()),
            (206, true),
            "case {case:?} ({range}): the destination must answer the source's bytes, got {} with \
             {} bytes",
            span.status,
            span.body.len()
        );
    }

    // A source ONE BYTE larger is refused: S3 cannot carry out that copy in a single request,
    // which is what `InvalidRequest` reports, and the refusal states the limit so the caller
    // knows what to split the copy into.
    let refused_destination = "copies/copy-of-over-limit.bin";
    let refused = copy_object(
        &router,
        name,
        refused_destination,
        &format!("/{name}/{over_limit_key}"),
    )
    .await;
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refused.error_message()
        ),
        (
            400,
            INVALID_REQUEST_CODE.to_string(),
            TOO_LARGE_MESSAGE.to_string()
        ),
        "a copy of a source one byte past the ceiling must be refused with that code and \
         sentence, got {} / {:?} / {:?}",
        refused.status,
        refused.error_code(),
        refused.error_message()
    );

    // The refused copy wrote nothing, and left its source exactly as it was.
    let absent = head_object(&router, name, refused_destination).await;
    assert_eq!(
        absent.status, 404,
        "the refused copy must leave nothing at its destination key, got {}",
        absent.status
    );
    let unchanged = head_object(&router, name, over_limit_key).await;
    assert_eq!(
        (unchanged.status, unchanged.header("content-length")),
        (200, Some((LIMIT + 1).to_string())),
        "the refused source must still hold its {} bytes, got {} / {:?}",
        LIMIT + 1,
        unchanged.status,
        unchanged.header("content-length")
    );
}
