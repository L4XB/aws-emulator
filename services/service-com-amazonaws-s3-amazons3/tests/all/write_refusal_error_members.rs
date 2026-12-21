// SPDX-License-Identifier: CC0-1.0

//! The CONTEXTUAL members S3's `<Error>` document carries beside `<Code>` and `<Message>`
//! when a write is refused.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object, annotation and multipart suites in this crate already own), so
//! what is pinned is the wire document a client parses rather than any handler's internals.
//!
//! The rule under test, asserted over a SET of inputs rather than over the one request each
//! recorded case made: a refusal whose fixed sentence states the RULE and none of the values
//! it was judged against carries those values as members of the same `<Error>` document,
//! taken from the request and from this emulator's own computation. Applied to the families
//! this suite covers:
//!
//! * a declared `Content-MD5` that is not the digest of the payload received is `BadDigest`
//!   (400) with `<ExpectedDigest>` — the digest the request declared — and
//!   `<CalculatedDigest>` — the one computed over the bytes received; the sentence states
//!   that the two differ and reports neither, so the pair is what a digest-repair retry loop
//!   compares;
//! * a `Content-MD5` that is no digest at all is `InvalidDigest` (400) with `<Content-MD5>`
//!   echoing the value that header carried, the sentence naming the header alone;
//! * a payload refused against a published SIZE bound reports `<ProposedSize>` and the bound
//!   it broke (`<MinSizeAllowed>` / `<MaxSizeAllowed>`), neither of which its sentence names;
//! * a logging status refused for the bucket it names as its delivery TARGET reports that
//!   name in `<TargetBucket>`, a second bucket beside the one the request addressed;
//! * a value refused in a request field reports the `<ArgumentName>` / `<ArgumentValue>`
//!   pair — for a part copy, the `x-amz-copy-source-range` header and the range it carried.
//!
//! Both channels this service refuses a write on are covered, because the rule is about the
//! document and not about which code path writes it: the operations whose model binds the
//! declared digest as an input member and compare it in their own handlers (`PutObject`,
//! `UploadPart`, `PutObjectAnnotation`) and the ones whose value is compared by the seam in
//! front of them (`PutObjectTagging`, `PutBucketTagging`).
//!
//! Every expected digest is DERIVED here from the bytes, through the MD5 crate, rather than
//! read back out of the code under test.

use md5::{Digest as _, Md5};
use service_com_amazonaws_s3_amazons3::state::{
    content_md5, copy_source_range_out_of_bounds_message, ANNOTATION_PAYLOAD_TOO_LARGE_MESSAGE,
    ANNOTATION_PAYLOAD_TOO_SMALL_MESSAGE, CONTENT_MD5_MISMATCH_MESSAGE,
    COPY_SOURCE_RANGE_ARGUMENT, COPY_SOURCE_RANGE_FORM_MESSAGE, ENTITY_TOO_LARGE_CODE,
    ENTITY_TOO_SMALL_CODE, INVALID_ARGUMENT_CODE, INVALID_DIGEST_MESSAGE,
    INVALID_TARGET_BUCKET_FOR_LOGGING_CODE, INVALID_TARGET_BUCKET_FOR_LOGGING_MESSAGE,
    MAX_ANNOTATION_PAYLOAD_BYTES, MIN_ANNOTATION_PAYLOAD_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::bucket_tagging::tagging_payload;
use super::multipart_part_copy::upload_part_copy;
use super::multipart_upload_completion::initiate;
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_annotations::put_annotation;

/// The wire code a declared digest that is not the digest of the payload earns, as Amazon
/// S3's *Error responses* list publishes it for a digest that does not describe the bytes.
const BAD_DIGEST: &str = "BadDigest";

/// The wire code a `Content-MD5` that is not a Base64 128-bit digest at all earns, from that
/// same list — the code it publishes for that header specifically.
const INVALID_DIGEST: &str = "InvalidDigest";

/// Which write the case drives. Every one of them declares the digest of its own request
/// payload in `Content-MD5`, so the same rule is asked of each; what differs is WHICH
/// channel compares the value — the handler, for the three operations whose model binds it
/// as an input member, and the seam in front of the handler for the other two.
#[derive(Clone, Copy, Debug)]
enum Write {
    /// `PutObject`, whose model binds the digest as an input member.
    Object,
    /// `UploadPart`, the same.
    Part,
    /// `PutObjectAnnotation`, the same.
    Annotation,
    /// `PutObjectTagging`, whose digest the seam in front of the handler compares.
    ObjectTagging,
    /// `PutBucketTagging`, the same.
    BucketTagging,
}

/// Every write the tables below are asked of.
const WRITES: [Write; 5] = [
    Write::Object,
    Write::Part,
    Write::Annotation,
    Write::ObjectTagging,
    Write::BucketTagging,
];

impl Write {
    /// The operation this write drives, for the case name an assertion reports.
    fn operation(self) -> &'static str {
        match self {
            Self::Object => "PutObject",
            Self::Part => "UploadPart",
            Self::Annotation => "PutObjectAnnotation",
            Self::ObjectTagging => "PutObjectTagging",
            Self::BucketTagging => "PutBucketTagging",
        }
    }

    /// How this operation's error document spells the digest the request DECLARED: the hex of
    /// the digest for the one-shot object write — the notation that same write reports the
    /// object's digest in, its `ETag` being this very digest for a one-part write — and the
    /// Base64 its header carried for every other write
    /// (`crate::scaffolded::DECLARED_DIGEST_IN_HEX_OPERATIONS` catalogues which, as recorded
    /// behaviour).
    fn declared_digest(self, bytes: &[u8]) -> String {
        match self {
            Self::Object => hex::encode(Md5::digest(bytes)),
            _ => content_md5(bytes),
        }
    }
}

/// Where the writes are driven: a bucket this emulator holds, a key it holds an object at,
/// and a multipart upload in progress, so every row drives a request whose address resolves.
struct Target {
    bucket: String,
    key: String,
    upload_id: String,
}

/// Stand up that address: the bucket, the object and the upload.
async fn target(router: &MultiServiceRouter, bucket_name: &str) -> Target {
    bucket(router, bucket_name).await;
    let key = "digest/subject.bin";
    let written = put_object(router, bucket_name, key, b"stored", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the subject object must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let upload_id = initiate(router, bucket_name, "digest/part.bin").await;
    Target {
        bucket: bucket_name.to_string(),
        key: key.to_string(),
        upload_id,
    }
}

/// Drive `write` with `payload` as its request body and `declared` in its `Content-MD5`.
async fn declaring(
    router: &MultiServiceRouter,
    write: Write,
    target: &Target,
    payload: &[u8],
    declared: &str,
) -> Answer {
    let headers = [("content-md5", declared)];
    match write {
        Write::Object => put_object(router, &target.bucket, &target.key, payload, &headers).await,
        Write::Part => {
            send_bytes(
                router,
                "PUT",
                &format!(
                    "/{}/digest/part.bin?partNumber=1&uploadId={}&x-id=UploadPart",
                    target.bucket, target.upload_id
                ),
                &headers,
                payload,
            )
            .await
        }
        Write::Annotation => {
            put_annotation(
                router,
                &target.bucket,
                &target.key,
                "sim2real",
                payload,
                &headers,
            )
            .await
        }
        Write::ObjectTagging => {
            send_bytes(
                router,
                "PUT",
                &format!("/{}/{}?tagging", target.bucket, target.key),
                &[("content-type", "application/xml"), ("content-md5", declared)],
                payload,
            )
            .await
        }
        Write::BucketTagging => {
            send_bytes(
                router,
                "PUT",
                &format!("/{}?tagging", target.bucket),
                &[("content-type", "application/xml"), ("content-md5", declared)],
                payload,
            )
            .await
        }
    }
}

/// The payloads every digest rule is exercised over: the rows differ along the SIZE and the
/// byte range of the body whose digest is declared — an empty body, one byte, a short text,
/// and a kilobyte spanning the whole byte range.
fn payloads() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("the empty payload", Vec::new()),
        ("a single byte", vec![0x00]),
        ("a short text", b"the quick brown fox".to_vec()),
        (
            "a kilobyte spanning every byte value",
            (0..1024u32).map(|index| (index % 256) as u8).collect(),
        ),
    ]
}

/// RULE: a `Content-MD5` that IS a digest but not this payload's is refused `BadDigest`, and
/// the document names both digests — the one the request declared and the one computed over
/// the bytes received.
#[tokio::test]
async fn a_mismatched_content_md5_names_the_declared_and_the_computed_digest() {
    let router = router();
    let target = target(&router, "refusal-members-digest-bucket").await;

    // The bytes whose digest is declared in place of the payload's: a body the row does not
    // send, so the declared value is a well-formed digest of OTHER bytes.
    let other: &[u8] = b"bytes this request did not carry";

    for write in WRITES {
        for (payload_case, payload) in payloads() {
            let case = format!("{}: {payload_case}", write.operation());
            let refused = declaring(&router, write, &target, &payload, &content_md5(other)).await;
            assert_eq!(
                refused.status,
                400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                BAD_DIGEST,
                "case {case:?}: expected the {BAD_DIGEST} code, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                CONTENT_MD5_MISMATCH_MESSAGE,
                "case {case:?}: expected the published sentence, got {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("ExpectedDigest"),
                Some(write.declared_digest(other)),
                "case {case:?}: expected the declared digest in <ExpectedDigest>, got {:?}",
                refused.element("ExpectedDigest")
            );
            // The computed digest is the Base64 the `Content-MD5` header itself carries, on
            // every one of these operations, so a client compares it against the value it
            // sent in the notation it sent it.
            assert_eq!(
                refused.element("CalculatedDigest"),
                Some(content_md5(&payload)),
                "case {case:?}: expected the computed digest in <CalculatedDigest>, got {:?}",
                refused.element("CalculatedDigest")
            );
            // The two members are the whole point of the pair: a retry loop compares them,
            // so they must differ for a payload that is not the declared bytes.
            assert_ne!(
                refused.element("ExpectedDigest"),
                refused.element("CalculatedDigest"),
                "case {case:?}: the declared and the computed digest must differ, both were {:?}",
                refused.element("CalculatedDigest")
            );
        }
    }
}

/// The values a `Content-MD5` carries that cannot be a 128-bit digest at all — each one a
/// shape a client really sends: text outside the Base64 alphabet, Base64 of too few and too
/// many bytes, and the digest spelled in HEX rather than Base64 (32 characters of the Base64
/// alphabet, so it decodes, to 24 bytes).
fn unreadable_digests() -> Vec<(&'static str, String)> {
    let digest = Md5::digest(b"the quick brown fox");
    vec![
        ("text outside the Base64 alphabet", "not a digest!".to_string()),
        // The value is CALLER text written into an XML document, so a value carrying the
        // metacharacters of that document must come back out of a client's reader as the
        // bytes the header carried rather than breaking the envelope it travels in.
        (
            "text carrying XML metacharacters",
            "<not&a\"digest\">".to_string(),
        ),
        (
            "Base64 of one byte too few",
            ::aws_smithy_types::base64::encode(&digest[..digest.len() - 1]),
        ),
        (
            "Base64 of one byte too many",
            ::aws_smithy_types::base64::encode([digest.as_slice(), b"x"].concat()),
        ),
        ("the digest spelled in hex", hex::encode(digest)),
    ]
}

/// RULE: a `Content-MD5` that is no digest at all is refused `InvalidDigest`, and the
/// document echoes the value that header carried.
#[tokio::test]
async fn an_unreadable_content_md5_echoes_the_value_the_header_carried() {
    let router = router();
    let target = target(&router, "refusal-members-unreadable-bucket").await;
    let payload = b"a payload whose digest was never readable";

    for write in WRITES {
        for (value_case, declared) in unreadable_digests() {
            let case = format!("{}: {value_case}", write.operation());
            let refused = declaring(&router, write, &target, payload, &declared).await;
            assert_eq!(
                refused.status,
                400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                INVALID_DIGEST,
                "case {case:?}: expected the {INVALID_DIGEST} code, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                INVALID_DIGEST_MESSAGE,
                "case {case:?}: expected the published sentence, got {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("Content-MD5"),
                Some(declared.clone()),
                "case {case:?}: expected <Content-MD5> to carry the value the header sent, got {:?}",
                refused.element("Content-MD5")
            );
            // The digests of a value that could not be READ are not reported: there is
            // nothing to compare, so neither member would be a true statement.
            assert_eq!(
                (
                    refused.element("ExpectedDigest"),
                    refused.element("CalculatedDigest")
                ),
                (None, None),
                "case {case:?}: an unreadable digest names no digest pair, got {:?}",
                (
                    refused.element("ExpectedDigest"),
                    refused.element("CalculatedDigest")
                )
            );
        }
    }
}

/// RULE: the members above belong to the REFUSAL — a write whose declared digest does
/// describe its payload is served, and its answer carries none of them.
#[tokio::test]
async fn a_matching_content_md5_is_served_and_names_no_digest_members() {
    let router = router();
    let bucket_name = "refusal-members-served-bucket";
    bucket(&router, bucket_name).await;

    let body = b"the bytes the client hashed".to_vec();
    let written = put_object(
        &router,
        bucket_name,
        "served/object.bin",
        &body,
        &[("content-md5", content_md5(&body).as_str())],
    )
    .await;
    let document = tagging_payload(&[("sim2real".to_string(), "served".to_string())]);
    let tagged = send(
        &router,
        "PUT",
        &format!("/{bucket_name}?tagging"),
        &[("content-md5", content_md5(document.as_bytes()).as_str())],
        &document,
    )
    .await;

    for (case, answer, served) in [
        ("PutObject", &written, 200u16),
        // `PutBucketTagging` answers its success with no content at all
        // (`smithy_query(query="operation",operation="PutBucketTagging")` reports an output
        // with no members, which this service renders as 204).
        ("PutBucketTagging", &tagged, 204),
    ] {
        assert_eq!(
            answer.status,
            served,
            "case {case:?}: a digest that describes the payload must be served, got {} with \
             body {:?}",
            answer.status,
            text(answer)
        );
        assert_eq!(
            (
                answer.element("ExpectedDigest"),
                answer.element("CalculatedDigest"),
                answer.element("Content-MD5")
            ),
            (None, None, None),
            "case {case:?}: a served write names no refusal member, got {:?}",
            (
                answer.element("ExpectedDigest"),
                answer.element("CalculatedDigest"),
                answer.element("Content-MD5")
            )
        );
    }
}

/// RULE: a payload refused against a published size bound reports the size it has and the
/// bound it broke, since the sentence of those two classes names neither number.
///
/// The bounds are the annotation payload's own, as its member publishes them ("Must be
/// between 1 byte and 1 MiB in size", `PutObjectAnnotationRequest$AnnotationPayload`), read
/// from the store's own constants so the case cannot drift from the rule; each is tested at
/// the bound exactly and one byte past it.
#[tokio::test]
async fn a_payload_outside_its_published_size_bounds_reports_the_size_and_the_bound() {
    let router = router();
    let bucket_name = "refusal-members-size-bucket";
    bucket(&router, bucket_name).await;
    let key = "sized/object.bin";
    let written = put_object(&router, bucket_name, key, b"stored", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the annotated object must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the payload's size, the code it earns, its sentence, the member naming the
    // bound, and the bound that member must carry) — the floor from under it and the
    // ceiling from over it, each a payload of the smallest size that breaks the bound.
    let rows: [(&str, usize, &str, &str, &str, usize); 2] = [
        (
            "one byte under the published floor",
            MIN_ANNOTATION_PAYLOAD_BYTES - 1,
            ENTITY_TOO_SMALL_CODE,
            ANNOTATION_PAYLOAD_TOO_SMALL_MESSAGE,
            "MinSizeAllowed",
            MIN_ANNOTATION_PAYLOAD_BYTES,
        ),
        (
            "one byte over the published ceiling",
            MAX_ANNOTATION_PAYLOAD_BYTES + 1,
            ENTITY_TOO_LARGE_CODE,
            ANNOTATION_PAYLOAD_TOO_LARGE_MESSAGE,
            "MaxSizeAllowed",
            MAX_ANNOTATION_PAYLOAD_BYTES,
        ),
    ];

    for (case, size, code, message, bound_member, bound) in rows {
        let payload = vec![b'a'; size];
        let refused = put_annotation(&router, bucket_name, key, "sim2real", &payload, &[]).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            code,
            "case {case:?}: expected the {code} code, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("ProposedSize"),
            Some(size.to_string()),
            "case {case:?}: expected <ProposedSize> to report the payload's size, got {:?}",
            refused.element("ProposedSize")
        );
        assert_eq!(
            refused.element(bound_member),
            Some(bound.to_string()),
            "case {case:?}: expected <{bound_member}> to report the published bound, got {:?}",
            refused.element(bound_member)
        );
    }

    // And a payload AT each bound is served, so the members above report a bound the write
    // was really judged against rather than one it is always refused by.
    for (case, size) in [
        ("exactly the published floor", MIN_ANNOTATION_PAYLOAD_BYTES),
        ("exactly the published ceiling", MAX_ANNOTATION_PAYLOAD_BYTES),
    ] {
        let payload = vec![b'a'; size];
        let served = put_annotation(&router, bucket_name, key, "sim2real", &payload, &[]).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: a payload at the bound must be served, got {} with body {:?}",
            served.status,
            text(&served)
        );
    }
}

/// RULE: a logging status refused for the bucket it names as its delivery target reports
/// that name, which is a second bucket beside the one the request addressed.
#[tokio::test]
async fn a_logging_status_refused_for_its_target_names_that_target() {
    let router = router();
    let bucket_name = "refusal-members-logging-bucket";
    bucket(&router, bucket_name).await;

    // The rows differ along the SHAPE of the target name no bucket here holds: a plain name,
    // a dotted one, one with digits, and the longest a bucket name may be — the rule is
    // about the name the document carried, whatever it spells.
    let targets = [
        ("a plain name", "logs-nowhere".to_string()),
        ("a dotted name", "logs.nowhere.example".to_string()),
        ("a name with digits", "logs-2026-01".to_string()),
        ("the longest name a bucket may have", "l".repeat(63)),
    ];

    for (case, target_bucket) in targets {
        let document = format!(
            "<BucketLoggingStatus xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LoggingEnabled><TargetBucket>{target_bucket}</TargetBucket>\
             <TargetPrefix>logs/</TargetPrefix></LoggingEnabled></BucketLoggingStatus>"
        );
        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket_name}?logging"),
            &[],
            &document,
        )
        .await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_TARGET_BUCKET_FOR_LOGGING_CODE,
            "case {case:?}: expected the {INVALID_TARGET_BUCKET_FOR_LOGGING_CODE} code, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            INVALID_TARGET_BUCKET_FOR_LOGGING_MESSAGE,
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("TargetBucket"),
            Some(target_bucket.clone()),
            "case {case:?}: expected <TargetBucket> to name the delivery target, got {:?}",
            refused.element("TargetBucket")
        );
    }
}

/// RULE: a part copy refused for the range it asked of its source names the header that
/// carried the range and the value it carried, since the sentence states the rule and the
/// size judged against and names neither the field nor its value.
#[tokio::test]
async fn a_part_copy_refused_for_its_range_names_the_header_and_the_range() {
    let router = router();
    let bucket_name = "refusal-members-range-bucket";
    bucket(&router, bucket_name).await;
    let source_key = "copy/source.bin";
    let source = b"0123456789".to_vec();
    let written = put_object(&router, bucket_name, source_key, &source, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let upload_id = initiate(&router, bucket_name, "copy/destination.bin").await;

    // The rows differ along WHY the range names no bytes of the source: a form the header's
    // grammar does not admit, a first offset past the last (no span at all, whatever the
    // source holds), and offsets past the source's last byte — the first two refused for the
    // FORM and the last two against the source's own SIZE, which is the only variable part of
    // either sentence.
    let out_of_bounds = copy_source_range_out_of_bounds_message(source.len());
    let ranges = [
        (
            "a form the grammar does not admit",
            "0-3",
            COPY_SOURCE_RANGE_FORM_MESSAGE.to_string(),
        ),
        (
            "a first offset past the last",
            "bytes=5-1",
            COPY_SOURCE_RANGE_FORM_MESSAGE.to_string(),
        ),
        (
            "a last offset the source does not have",
            "bytes=0-99",
            out_of_bounds.clone(),
        ),
        (
            "a first offset at the source's size",
            "bytes=10-10",
            out_of_bounds.clone(),
        ),
    ];

    for (case, range, message) in ranges {
        let refused = upload_part_copy(
            &router,
            bucket_name,
            "copy/destination.bin",
            &upload_id,
            1,
            &format!("/{bucket_name}/{source_key}"),
            &[("x-amz-copy-source-range", range)],
        )
        .await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_ARGUMENT_CODE,
            "case {case:?}: expected the {INVALID_ARGUMENT_CODE} code, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: expected the sentence that class publishes, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("ArgumentName"),
            Some(COPY_SOURCE_RANGE_ARGUMENT.to_string()),
            "case {case:?}: expected <ArgumentName> to name the range header, got {:?}",
            refused.element("ArgumentName")
        );
        assert_eq!(
            refused.element("ArgumentValue"),
            Some(range.to_string()),
            "case {case:?}: expected <ArgumentValue> to carry the range the request sent, \
             got {:?}",
            refused.element("ArgumentValue")
        );
    }

    // And a range the source DOES hold is copied, so the members above report a value the
    // copy was really judged against.
    let copied = upload_part_copy(
        &router,
        bucket_name,
        "copy/destination.bin",
        &upload_id,
        1,
        &format!("/{bucket_name}/{source_key}"),
        &[("x-amz-copy-source-range", "bytes=0-3")],
    )
    .await;
    assert_eq!(
        copied.status,
        200,
        "case \"a range the source holds\": expected the copy to be served, got {} with body {:?}",
        copied.status,
        text(&copied)
    );
}
