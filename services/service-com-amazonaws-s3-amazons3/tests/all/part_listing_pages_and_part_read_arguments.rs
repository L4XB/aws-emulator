// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what a PART LISTING says about its page, and what a PART READ answers
//! for an argument it cannot use.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. `ListParts` reports the position a next page resumes after as the LAST PART THE PAGE
//!    CARRIED: "this element specifies the last part in the list, as well as the value to use
//!    for the `part-number-marker` request parameter in a subsequent request"
//!    (`ListPartsOutput$NextPartNumberMarker`) — and `0`, the position a listing of an upload's
//!    parts begins at, for a page that carried no part, which has none to resume after.
//!    `IsTruncated` is what says whether parts were left over, and a page bounded to no part at
//!    all asked for none and so left nothing behind to resume.
//! 2. A part listing asked for an encoding method reports it back in its result's
//!    `EncodingType`, as the request spelled it, and one asked for none reports no such
//!    element.
//! 3. `GetPart` judges every ENUMERATED header of its request against that member's own value
//!    set: a value naming none of the published ones is refused 400 `InvalidArgument` with the
//!    sentence S3 publishes for such a header and the `<ArgumentName>` / `<ArgumentValue>` pair
//!    naming the header and the value as sent, while a published value is served.
//! 4. A `Range` that states no ONE span of the part — several ranges at once, or a specifier
//!    that is no range at all — is refused the same way, naming the header it arrived on.
//! 5. A part read reports the digest of the ONE algorithm the part is stored under: the digest
//!    the part write recorded under the algorithm the upload was initiated with, to a read that
//!    enabled the checksum mode, or — for an upload that named NO algorithm — the full-object
//!    `CRC64NVME` digest S3 protects such a part by, reported to every read of a whole part
//!    (`Part$ChecksumCRC64NVME`: "the object was uploaded without a checksum and Amazon S3 added
//!    the default checksum, CRC64NVME, to the uploaded object", and "the CRC64NVME checksum is
//!    always a full object checksum",
//!    `CompleteMultipartUploadRequest$ChecksumCRC64NVME`). A part the upload named another
//!    algorithm for advertises that algorithm's digest and no CRC64NVME beside it.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour rather than any handler's internals.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, send_bytes, Answer};
use super::multipart_part_checksums::digest;

/// The bytes a part carries, derived from `seed` so each part has its own digest.
fn filler(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|index| (index as u8).wrapping_mul(17).wrapping_add(seed))
        .collect()
}

/// The document an answer carried, for an assertion message.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).into_owned()
}

/// `PUT /<bucket>` through the shared harness, which a suite must do before anything else.
async fn bucket(router: &MultiServiceRouter, name: &str) {
    let created = create_bucket(router, name, None, None).await;
    assert_eq!(
        created.status,
        200,
        "the bucket {name:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload`, carrying `headers`.
async fn initiate(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> String {
    let initiated = send(router, "POST", &format!("/{name}/{key}?uploads"), headers, "").await;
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

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` — `UploadPart`.
async fn upload_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    body: &[u8],
) {
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber={part_number}&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        body,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "part {part_number} must be recorded first, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
}

/// `GET /<bucket>/<key>?uploadId=<id>&x-id=ListParts` — `ListParts`, with whatever page
/// parameters `query` adds.
async fn list_parts(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    query: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts{query}"),
        &[],
        "",
    )
    .await
}

/// `GET /<bucket>/<key>?part&partNumber=<n>&uploadId=<id>` — `GetPart`. The `part` literal is
/// the one the model binds this operation under.
async fn get_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    headers: &[(&str, &str)],
) -> Answer {
    send(
        router,
        "GET",
        &format!("/{name}/{key}?part&partNumber={part_number}&uploadId={upload_id}"),
        headers,
        "",
    )
    .await
}

/// The part numbers the parts of each listing row are uploaded under, with gaps between them so
/// a marker is judged against the numbers the upload holds rather than a position in a list.
const PART_NUMBERS: [i32; 4] = [1, 3, 7, 12];

/// One page a listing is asked for, and what its two markers and its truncation flag must say.
#[derive(Debug)]
struct PageCase {
    /// What the row is reported as.
    case: &'static str,
    /// The page parameters the request carries.
    query: &'static str,
    /// The part numbers the page must carry, in order.
    parts: Vec<i32>,
    /// `IsTruncated`.
    truncated: &'static str,
    /// `PartNumberMarker` — where the page began.
    marker: &'static str,
    /// `NextPartNumberMarker` — where a next page resumes, or `0` where there is none.
    next_marker: &'static str,
}

#[tokio::test]
async fn a_part_listing_reports_a_next_marker_only_where_there_is_a_next_page() {
    let router = router();
    let name = "part-page-markers-bucket";
    bucket(&router, name).await;
    let key = "paged/parts.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    for part_number in PART_NUMBERS {
        upload_part(
            &router,
            name,
            key,
            &upload_id,
            part_number,
            &filler(64, part_number as u8),
        )
        .await;
    }

    // The rows differ along what the rule generalises over: the SIZE of the page (none stated,
    // smaller than the upload holds, exactly its size, larger, and zero) and WHERE it begins
    // (no marker, a marker between parts, and one past every part).
    let rows = vec![
        PageCase {
            case: "no marker and no bound",
            query: "",
            parts: PART_NUMBERS.to_vec(),
            truncated: "false",
            marker: "0",
            next_marker: "12",
        },
        PageCase {
            case: "a page smaller than the upload holds",
            query: "&max-parts=2",
            parts: vec![1, 3],
            truncated: "true",
            marker: "0",
            next_marker: "3",
        },
        PageCase {
            case: "the page that finishes the listing",
            query: "&max-parts=2&part-number-marker=3",
            parts: vec![7, 12],
            truncated: "false",
            marker: "3",
            next_marker: "12",
        },
        PageCase {
            case: "a page exactly as large as the upload holds",
            query: "&max-parts=4",
            parts: PART_NUMBERS.to_vec(),
            truncated: "false",
            marker: "0",
            next_marker: "12",
        },
        PageCase {
            case: "a page larger than the upload holds",
            query: "&max-parts=40",
            parts: PART_NUMBERS.to_vec(),
            truncated: "false",
            marker: "0",
            next_marker: "12",
        },
        PageCase {
            case: "a marker past every part",
            query: "&part-number-marker=12",
            parts: Vec::new(),
            truncated: "false",
            marker: "12",
            next_marker: "0",
        },
        PageCase {
            case: "a page bounded to no part at all",
            query: "&max-parts=0",
            parts: Vec::new(),
            truncated: "false",
            marker: "0",
            next_marker: "0",
        },
    ];

    for row in &rows {
        let listed = list_parts(&router, name, key, &upload_id, row.query).await;
        assert_eq!(
            listed.status,
            200,
            "case {:?}: expected HTTP 200 from ListParts, got {} with body {:?}",
            row.case,
            listed.status,
            text(&listed)
        );
        let reported: Vec<i32> = listed
            .elements("PartNumber")
            .iter()
            .filter_map(|number| number.parse().ok())
            .collect();
        assert_eq!(
            reported,
            row.parts,
            "case {:?}: expected the parts {:?}, got {reported:?} in body {:?}",
            row.case,
            row.parts,
            text(&listed)
        );
        for (element, expected) in [
            ("IsTruncated", row.truncated),
            ("PartNumberMarker", row.marker),
            ("NextPartNumberMarker", row.next_marker),
        ] {
            assert_eq!(
                listed.element(element).as_deref(),
                Some(expected),
                "case {:?}: expected {element} {expected:?}, got {:?} in body {:?}",
                row.case,
                listed.element(element),
                text(&listed)
            );
        }
    }
}

#[tokio::test]
async fn a_part_listing_echoes_the_encoding_method_it_was_asked_for() {
    let router = router();
    let name = "part-page-encoding-bucket";
    bucket(&router, name).await;
    let key = "encoded/parts.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    upload_part(&router, name, key, &upload_id, 1, &filler(32, 5)).await;

    // The rows differ along what the request SAID: no encoding method at all, the one method the
    // model publishes, that method in another case (S3 reads the value as the name of a method),
    // and a value naming no method — which asks for no encoding and so is echoed as none.
    let rows: [(&str, &str, Option<&str>); 4] = [
        ("no encoding method", "", None),
        ("the published method", "&encoding-type=url", Some("url")),
        (
            "the published method in another case",
            "&encoding-type=URL",
            Some("URL"),
        ),
        ("a value naming no method", "&encoding-type=punycode", None),
    ];

    for (case, query, expected) in rows {
        let listed = list_parts(&router, name, key, &upload_id, query).await;
        assert_eq!(
            listed.status,
            200,
            "case {case:?}: expected HTTP 200 from ListParts, got {} with body {:?}",
            listed.status,
            text(&listed)
        );
        assert_eq!(
            listed.element("EncodingType").as_deref(),
            expected,
            "case {case:?}: expected EncodingType {expected:?}, got {:?} in body {:?}",
            listed.element("EncodingType"),
            text(&listed)
        );
        // The listing still reports the page itself, so the echo is an addition to the result
        // rather than a replacement of it.
        assert_eq!(
            listed.element("UploadId").as_deref(),
            Some(upload_id.as_str()),
            "case {case:?}: the result must still name the upload, got {:?}",
            text(&listed)
        );
    }
}

/// One value of one enumerated header of a part read, and whether the read serves it.
#[derive(Debug)]
struct HeaderCase {
    /// The header the value arrives on.
    header: &'static str,
    /// The value, as the request spells it.
    value: &'static str,
    /// Whether the read is SERVED with it — a value the member publishes — or refused.
    served: bool,
}

#[tokio::test]
async fn a_part_read_refuses_an_enumerated_header_outside_its_published_values() {
    let router = router();
    let name = "part-read-enum-header-bucket";
    bucket(&router, name).await;
    let key = "enumerated/part.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    upload_part(&router, name, key, &upload_id, 1, &filler(48, 9)).await;

    // The rows differ along the HEADER (both enum-valued members this read binds) and along the
    // VALUE (the published one, a misspelling, another word, and a published value with
    // something appended). `RequestPayer` publishes `requester` and `ChecksumMode` `ENABLED`
    // (`smithy_query(query="operation",operation="GetPart")` targets both members at enums).
    let rows: [HeaderCase; 8] = [
        HeaderCase {
            header: "x-amz-request-payer",
            value: "requester",
            served: true,
        },
        HeaderCase {
            header: "x-amz-request-payer",
            value: "requestor",
            served: false,
        },
        HeaderCase {
            header: "x-amz-request-payer",
            value: "owner",
            served: false,
        },
        HeaderCase {
            header: "x-amz-request-payer",
            value: "requester!",
            served: false,
        },
        HeaderCase {
            header: "x-amz-checksum-mode",
            value: "ENABLED",
            served: true,
        },
        HeaderCase {
            header: "x-amz-checksum-mode",
            value: "enabled",
            served: true,
        },
        HeaderCase {
            header: "x-amz-checksum-mode",
            value: "DISABLED",
            served: false,
        },
        HeaderCase {
            header: "x-amz-checksum-mode",
            value: "ENABLED,ENABLED",
            served: false,
        },
    ];

    for row in &rows {
        let answer = get_part(
            &router,
            name,
            key,
            &upload_id,
            1,
            &[(row.header, row.value)],
        )
        .await;
        if row.served {
            assert_eq!(
                answer.status,
                200,
                "case {row:?}: a published value must be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {row:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            "InvalidArgument",
            "case {row:?}: expected InvalidArgument, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            format!("Value for {} is invalid.", row.header),
            "case {row:?}: expected the sentence S3 publishes for such a header, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("ArgumentName").as_deref(),
            Some(row.header),
            "case {row:?}: the refusal must name the header, got {:?}",
            text(&answer)
        );
        assert_eq!(
            answer.element("ArgumentValue").as_deref(),
            Some(row.value),
            "case {row:?}: the refusal must echo the value as sent, got {:?}",
            text(&answer)
        );
    }
}

#[tokio::test]
async fn a_part_read_refuses_a_range_that_states_no_single_span_of_the_part() {
    let router = router();
    let name = "part-read-range-argument-bucket";
    bucket(&router, name).await;
    let key = "ranged/part.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    let body = filler(64, 3);
    upload_part(&router, name, key, &upload_id, 1, &body).await;

    // The rows differ along the FORM the header got wrong: several ranges at once (the two
    // spellings a client sends), a unit that is no byte range, and text that states no range at
    // all. Each states no ONE stretch of the part, which is the whole of what this read can
    // answer.
    let rows: [(&str, &str); 4] = [
        ("two ranges", "bytes=0-9,20-29"),
        ("two ranges spaced", "bytes=0-9, 20-29"),
        ("another unit", "items=0-9"),
        ("no range at all", "bytes=what"),
    ];

    for (case, header) in rows {
        let answer = get_part(&router, name, key, &upload_id, 1, &[("range", header)]).await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            "InvalidArgument",
            "case {case:?}: expected InvalidArgument, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            "The requested range is not valid.",
            "case {case:?}: expected the sentence S3 publishes for such a range, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("ArgumentName").as_deref(),
            Some("range"),
            "case {case:?}: the refusal must name the header this read binds the range from, \
             got {:?}",
            text(&answer)
        );
        assert_eq!(
            answer.element("ArgumentValue").as_deref(),
            Some(header),
            "case {case:?}: the refusal must echo the range as sent, got {:?}",
            text(&answer)
        );
        assert!(
            answer.body != body,
            "case {case:?}: the part's bytes must not be served for a refused range"
        );
    }

    // And a range that DOES state one span of the part is served, so what the rows above refuse
    // is the form of the value rather than the header.
    let served = get_part(
        &router,
        name,
        key,
        &upload_id,
        1,
        &[("range", "bytes=0-9")],
    )
    .await;
    assert_eq!(
        served.status,
        206,
        "a range naming one stretch of the part must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    assert_eq!(
        served.body.as_ref(),
        &body[..10],
        "the served range must carry the bytes it named, got {:?}",
        text(&served)
    );
}

#[tokio::test]
async fn a_part_read_reports_the_digest_the_upload_is_protected_by() {
    let router = router();
    let name = "part-read-default-checksum-bucket";
    bucket(&router, name).await;

    // The CRC64NVME digest of the part's own bytes is what S3 protects a part of an upload that
    // named NO algorithm by — "the object was uploaded without a checksum (and Amazon S3 added
    // the default checksum, CRC64NVME, to the uploaded object)" (`Part$ChecksumCRC64NVME`), and
    // that value "is always a full object checksum"
    // (`CompleteMultipartUploadRequest$ChecksumCRC64NVME`) of the bytes it covers — so a read
    // carrying the whole of such a part reports it whether or not the read enabled the mode
    // (recorded behaviour), as it does for an upload that named that algorithm itself. A part the
    // upload named ANOTHER algorithm for is protected by that algorithm's digest and reports that
    // one alone, to a read that enabled the mode: "this checksum is only present if the checksum
    // was uploaded with the object" (`GetPartOutput$ChecksumCRC64NVME`).
    const DEFAULT_ALGORITHM: &str = "CRC64NVME";
    const DEFAULT_HEADER: &str = "x-amz-checksum-crc64nvme";

    // One row per algorithm an upload can be initiated under here: none, one whose digest is
    // the default itself, and two others. The digest an upload ASKED for is reported only to a
    // read that enabled the mode ("to retrieve the checksum, this mode must be enabled",
    // `GetPartRequest$ChecksumMode`).
    let rows: [(&str, Option<&str>); 4] = [
        ("an upload that named none", None),
        ("an upload that named CRC64NVME", Some("CRC64NVME")),
        ("an upload that named CRC32", Some("CRC32")),
        ("an upload that named SHA256", Some("SHA256")),
    ];

    for (case, named) in rows {
        let key = format!(
            "protected/{}.bin",
            named.unwrap_or("default").to_ascii_lowercase()
        );
        let headers: Vec<(&str, &str)> = named
            .map(|algorithm| vec![("x-amz-checksum-algorithm", algorithm)])
            .unwrap_or_default();
        let upload_id = initiate(&router, name, &key, &headers).await;
        let body = filler(96, key.len() as u8);
        upload_part(&router, name, &key, &upload_id, 1, &body).await;

        // Asked for, the digest the write recorded under the algorithm the upload named — and
        // the default digest for a part S3 protects by that algorithm, which is one of an upload
        // that named none or named it.
        let enabled = get_part(
            &router,
            name,
            &key,
            &upload_id,
            1,
            &[("x-amz-checksum-mode", "ENABLED")],
        )
        .await;
        let plain = get_part(&router, name, &key, &upload_id, 1, &[]).await;
        let protected_by_the_default = named.is_none_or(|algorithm| algorithm == DEFAULT_ALGORITHM);
        for (asked, answer) in [("with the mode", &enabled), ("without it", &plain)] {
            assert_eq!(
                answer.status,
                200,
                "case {case:?} {asked}: expected HTTP 200, got {} with body {:?}",
                answer.status,
                text(answer)
            );
            let wanted = protected_by_the_default.then(|| digest(DEFAULT_ALGORITHM, &body));
            assert_eq!(
                answer.header(DEFAULT_HEADER),
                wanted,
                "case {case:?} {asked}: expected {DEFAULT_HEADER} to carry {wanted:?}, got {:?}",
                answer.header(DEFAULT_HEADER)
            );
        }

        // The digest the upload ASKED for, in the member its algorithm names, to the read that
        // enabled the mode and to no other.
        let Some(algorithm) = named.filter(|algorithm| *algorithm != DEFAULT_ALGORITHM) else {
            continue;
        };
        let header = format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase());
        assert_eq!(
            enabled.header(&header).as_deref(),
            Some(digest(algorithm, &body).as_str()),
            "case {case:?}: expected {header} to carry the digest of the part's bytes, got {:?}",
            enabled.header(&header)
        );
        assert_eq!(
            plain.header(&header),
            None,
            "case {case:?}: a read that did not enable the mode reports no {header}, got {:?}",
            plain.header(&header)
        );
    }
}
