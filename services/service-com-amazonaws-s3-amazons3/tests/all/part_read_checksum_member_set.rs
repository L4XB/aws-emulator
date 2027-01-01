// SPDX-License-Identifier: CC0-1.0

//! WHICH `x-amz-checksum-*` members a `GetPart` answer carries — the whole set of them, not
//! just the one a case expects.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status and bound headers) rather than any handler's internals.
//!
//! The rule under test, asserted over a SET of inputs rather than one request: a read of stored
//! bytes advertises the digest of the ONE algorithm those bytes are stored under and of no other
//! — each `Checksum*` member is "the Base64 encoded, … checksum of the part … present if the
//! multipart upload request was created with the <algorithm> checksum algorithm"
//! (`CompletedPart`'s members, and `GetPartOutput`'s), so the answer names the algorithm the
//! part really carries rather than every algorithm the service can compute. For an upload that
//! named NO algorithm that one is the default S3 adds itself — "the object was uploaded without
//! a checksum and Amazon S3 added the default checksum, CRC64NVME, to the uploaded object"
//! (`Part$ChecksumCRC64NVME`) — so such a part advertises that digest and a part stored under
//! another algorithm advertises that algorithm's digest alone. A response that carries fewer
//! bytes than the part describes nothing the digest covers and so advertises none at all.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the ALGORITHM the upload is created under: every value `ChecksumAlgorithm` publishes
//!   ([`ALGORITHMS`]), including the ones the recorded cases never named, plus an upload that
//!   names NONE, which S3 protects with the default it adds itself;
//! * the SIZE of the part, a different length per row, so the single member cannot be pinned to
//!   one body;
//! * the STATE of the upload: still in progress, and completed, where the part data "is
//!   immutable, and the full object exists";
//! * HOW the read names the bytes it wants: no range at all, a span naming every byte, a suffix
//!   wider than the part, and a span narrowed to fewer bytes than the part holds.
//!
//! Every expected digest is DERIVED from the part's bytes by this crate's own hash helper
//! ([`digest`]), so no assertion reads a value back out of the code under test.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::multipart_part_checksums::{digest, initiate, ALGORITHMS, CHECKSUM_HEADERS};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The two `MultipartUploadStatus` values the model declares
/// (`smithy_query(query="shape",shape="MultipartUploadStatus")` reports
/// `values: ["IN_PROGRESS", "COMPLETED"]`) — the two states this read serves a part in.
const IN_PROGRESS: &str = "IN_PROGRESS";
/// See [`IN_PROGRESS`].
const COMPLETED: &str = "COMPLETED";

/// The algorithm S3 protects an upload that named none with: "the object was uploaded without a
/// checksum and Amazon S3 added the default checksum, `CRC64NVME`, to the uploaded object"
/// (`Part$ChecksumCRC64NVME`).
const DEFAULT_ALGORITHM: &str = "CRC64NVME";

/// The `x-amz-checksum-*` member one algorithm's digest is reported in: the prefix followed by
/// the algorithm in lowercase, which is what every `Checksum*` member of this model binds
/// (`smithy_query(query="operation",operation="GetPart")` reports `ChecksumCRC32C ->
/// x-amz-checksum-crc32c`, `ChecksumXXHASH128 -> x-amz-checksum-xxhash128`, and so on for all
/// ten). Asserted to be one of the members the response can carry at all, so the catalog this
/// suite judges against cannot drift from the derivation.
fn checksum_header(algorithm: &str) -> String {
    let header = format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase());
    assert!(
        CHECKSUM_HEADERS.contains(&header.as_str()),
        "case {algorithm:?}: {header} must be one of the response's checksum members, \
         {CHECKSUM_HEADERS:?}"
    );
    header
}

/// `length` bytes from a fixed seed, so each row's part carries its own bytes: a 32-bit LCG (the
/// "ANSI C" multiplier and increment), taking the high byte of each step.
fn filler(length: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        })
        .collect()
}

/// Every checksum member the answer carries, as `(member, value)` in the order
/// [`CHECKSUM_HEADERS`] lists them — the whole set, which is what makes an UNASKED-FOR second
/// digest visible rather than only the one a case looked for.
fn reported_members(answer: &Answer) -> Vec<(String, String)> {
    CHECKSUM_HEADERS
        .iter()
        .filter_map(|member| {
            answer
                .header(member)
                .map(|value| ((*member).to_string(), value))
        })
        .collect()
}

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` — `UploadPart`, asserted accepted, with
/// the algorithm named by the initiation alone.
async fn upload_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    body: &[u8],
) -> Answer {
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        body,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "uploading the part must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    uploaded
}

/// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload` over the single part, naming
/// the per-part digest element where the upload was created under an algorithm, asserted
/// accepted.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    etag: &str,
    part_checksum: Option<(&str, &str)>,
) {
    let mut payload = format!(
        "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>"
    );
    if let Some((element, value)) = part_checksum {
        payload.push_str(&format!("<{element}>{value}</{element}>"));
    }
    payload.push_str("</Part></CompleteMultipartUpload>");
    let completed = send_bytes(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[("content-type", "application/xml")],
        payload.as_bytes(),
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "the completion must answer HTTP 200, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// `GET /<bucket>/<key>?part&partNumber=1&uploadId=<id>` — `GetPart`. The `part` literal is the
/// one the model binds this operation under
/// (`smithy_query(query="operation",operation="GetPart")` reports `uri: /{Bucket}/{Key+}?part`).
async fn get_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    range: Option<&str>,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = vec![("x-amz-checksum-mode", "ENABLED")];
    if let Some(range) = range {
        headers.push(("range", range));
    }
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{key}?part&partNumber=1&uploadId={upload_id}"),
        &headers,
        b"",
    )
    .await
}

/// One read of the part: how it names the bytes it wants, the status it must answer, and whether
/// the stored digest is advertised on it.
struct ReadCase {
    case: String,
    range: Option<String>,
    status: u16,
    advertises_the_digest: bool,
}

/// The reads of a part of `length` bytes: a read naming no range, two spellings of a range that
/// names every byte of it — "if the last-byte-pos value is absent, or greater than or equal to
/// the current length of the representation data, the byte range is interpreted as the remaining
/// bytes of the representation" (RFC 9110) — and one narrowed to fewer bytes than the part holds.
fn read_cases(length: usize) -> Vec<ReadCase> {
    vec![
        ReadCase {
            case: "no range at all".to_string(),
            range: None,
            status: 200,
            advertises_the_digest: true,
        },
        ReadCase {
            case: "every byte spelled as a span".to_string(),
            range: Some(format!("bytes=0-{}", length - 1)),
            status: 206,
            advertises_the_digest: true,
        },
        ReadCase {
            case: "a suffix wider than the part".to_string(),
            range: Some(format!("bytes=-{}", length + 64)),
            status: 206,
            advertises_the_digest: true,
        },
        ReadCase {
            case: "a span narrowed to fewer bytes than the part".to_string(),
            range: Some(format!("bytes=0-{}", length - 2)),
            status: 206,
            advertises_the_digest: false,
        },
    ]
}

/// RULE: a part read advertises the digest of the ONE algorithm the part is stored under — the
/// default S3 adds itself where the upload named none — and nothing at all to a response
/// carrying fewer bytes than the part.
#[tokio::test]
async fn a_part_read_advertises_only_the_digest_the_part_is_stored_under() {
    let router = router();
    let name = "part-read-checksum-members";
    bucket(&router, name).await;

    // Every algorithm an upload can be created under, and an upload that names NONE — where the
    // member advertised is the default S3 adds itself.
    let rows: Vec<Option<&str>> = ALGORITHMS
        .iter()
        .map(|algorithm| Some(*algorithm))
        .chain(std::iter::once(None))
        .collect();

    for (index, algorithm) in rows.iter().enumerate() {
        let named = algorithm.unwrap_or("none");
        // A different length per row, so "the whole part" is not pinned to one body.
        let length = 64 + index * 37;
        let body = filler(length, 19 + index as u32);
        let key = format!("members/{named}.bin");
        let created: Vec<(&str, &str)> = match algorithm {
            Some(algorithm) => vec![("x-amz-checksum-algorithm", algorithm)],
            None => Vec::new(),
        };
        let upload_id = initiate(&router, name, &key, &created).await;
        let written = upload_part(&router, name, &key, &upload_id, &body).await;
        let etag = written
            .header("etag")
            .unwrap_or_else(|| panic!("case {named:?}: a part upload must report an ETag header"));

        // The one member this part's bytes are stored under, and the value that describes them,
        // derived here from the bytes rather than read back off the service.
        let stored_algorithm = algorithm.unwrap_or(DEFAULT_ALGORITHM);
        let member = checksum_header(stored_algorithm);
        let expected = digest(stored_algorithm, &body);

        for state in [IN_PROGRESS, COMPLETED] {
            if state == COMPLETED {
                let element = format!("Checksum{stored_algorithm}");
                let part_checksum = algorithm.map(|_| (element.as_str(), expected.as_str()));
                complete(&router, name, &key, &upload_id, &etag, part_checksum).await;
            }
            for read in read_cases(length) {
                let case = format!("{named}/{state}/{}", read.case);
                let answer = get_part(&router, name, &key, &upload_id, read.range.as_deref()).await;
                assert_eq!(
                    answer.status,
                    read.status,
                    "case {case:?}: expected HTTP {}, got {} with body {:?}",
                    read.status,
                    answer.status,
                    text(&answer)
                );
                // Which of the two state's part this answer really served, so a row cannot
                // pass by re-reading the in-progress part: "the status of the multipart
                // upload" (`GetPartOutput$MultipartUploadStatus`).
                let served = answer.header("x-amz-multipart-upload-status");
                assert_eq!(
                    served.as_deref(),
                    Some(state),
                    "case {case:?}: expected the answer to report the upload as {state}, got \
                     {served:?}"
                );
                let carried = reported_members(&answer);
                // The ONE member the part is stored under, and nothing beside it: a second
                // digest would leave a caller unable to tell which algorithm protects the part.
                let wanted: Vec<(String, String)> = match read.advertises_the_digest {
                    true => vec![(member.clone(), expected.clone())],
                    false => Vec::new(),
                };
                assert_eq!(
                    carried, wanted,
                    "case {case:?}: expected the checksum members {wanted:?}, got {carried:?}"
                );
            }
        }
    }
}
