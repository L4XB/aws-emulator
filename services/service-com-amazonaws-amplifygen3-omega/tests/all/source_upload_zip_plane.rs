// SPDX-License-Identifier: CC0-1.0

//! The source-upload plane, end to end over HTTP: reserving a .zip artifact, writing it
//! to the destination the reservation publishes, and reading the reservation back.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol, the boundary constraint
//! validation, the handlers and the plane that serves a published destination all run.
//! The store is the one shared engine, so what one request writes is what the next
//! request reads.
//!
//! The rules under test:
//!
//! * `CreateSourceUpload` PERSISTS a source upload and publishes a destination that leads
//!   back to this emulator, and `GetSourceUpload` reports that stored reservation — the
//!   same id, the same digest, the same destination and the same instants;
//! * a source upload reserves exactly ONE artifact: the bytes PUT to its destination are
//!   stored only when they are the artifact whose digest the reservation carries, whatever
//!   form that digest was stated in, and the size a read reports is the size of the bytes
//!   the store holds;
//! * bytes that hash to anything else — another archive, the artifact of another
//!   reservation, the same archive with one byte changed — are refused and change nothing.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    // These requests carry an unverifiable placeholder signature: this suite tests the
    // operations and the plane, not SigV4.
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// What a dispatched request answered.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The error shape name, from `x-amzn-errortype`; empty on success.
    error_code: String,
    /// The entity tag a write that landed answered with; empty on anything else.
    etag: String,
    body: Value,
}

impl Reply {
    /// The response body, asserting the call succeeded.
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
            self.status, self.error_code, self.body
        );
        &self.body
    }

    /// Assert the call was refused with `status` and `code`, and that the message says
    /// something.
    fn refused(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.error_code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {} {:?} {:?}",
            self.status,
            self.error_code,
            self.body
        );
        assert!(
            !self.message().is_empty(),
            "case {case:?}: expected a refusal message, got {:?}",
            self.body
        );
    }

    /// The refusal's `message` member.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The body as the text it arrived as, for an answer that is not JSON.
    fn raw(&self) -> String {
        self.body
            .get("raw")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Assert a refusal of the upload plane: the status, the `<Code>` the `<Error>`
    /// document carries, and a `<Message>` that says something.
    fn plane_refused(&self, case: &str, status: u16, code: &str) {
        let body = self.raw();
        assert_eq!(
            self.status, status,
            "case {case:?}: expected HTTP {status}, got {} {body:?}",
            self.status
        );
        assert!(
            body.contains(&format!("<Code>{code}</Code>")),
            "case {case:?}: expected the error document to carry the code {code:?}, got {body:?}"
        );
        let message = body
            .split_once("<Message>")
            .and_then(|(_, rest)| rest.split_once("</Message>"))
            .map(|(message, _)| message.to_string())
            .unwrap_or_default();
        assert!(
            !message.is_empty(),
            "case {case:?}: expected the error document to carry a message, got {body:?}"
        );
    }

    /// One string member of a successful body.
    fn text(&self, case: &str, member: &str) -> String {
        self.ok(case)
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a string {member:?}, got {:?}",
                    self.body
                )
            })
            .to_string()
    }
}

/// Send one modelled request through the router, exactly as the server front door does.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: Option<&Value>) -> Reply {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    reply(router, request).await
}

/// Follow a published destination with `method` and `payload`, the way a client that was
/// handed the URL does: the URL exactly as the service published it, carrying its own
/// query-presigned authorisation and no `Authorization` header.
async fn follow(router: &MultiServiceRouter, method: &str, url: &str, payload: &[u8]) -> Reply {
    let request = http::Request::builder()
        .method(method)
        .uri(url)
        .body(Bytes::from(payload.to_vec()))
        .expect("a well-formed request");
    reply(router, request).await
}

/// Dispatch `request` and read the answer.
async fn reply(router: &MultiServiceRouter, request: http::Request<Bytes>) -> Reply {
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let etag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
    };
    Reply {
        status,
        error_code,
        etag,
        body,
    }
}

/// `CreateSourceUpload`: `POST /source-uploads`.
async fn create_source_upload(router: &MultiServiceRouter, digest: &str) -> Reply {
    send(
        router,
        "POST",
        "/source-uploads",
        Some(&json!({ "ZipUpload": { "Digest": digest } })),
    )
    .await
}

/// `GetSourceUpload`: `GET /source-uploads/{SourceUploadId}`.
async fn get_source_upload(router: &MultiServiceRouter, source_upload_id: &str) -> Reply {
    send(
        router,
        "GET",
        &format!("/source-uploads/{source_upload_id}"),
        None,
    )
    .await
}

/// `ListSourceUploads`: `GET /source-uploads`, with `maxResults` and `nextToken` where
/// they are given.
async fn list_source_uploads(
    router: &MultiServiceRouter,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Reply {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!(
            "nextToken={}",
            percent_encoding::utf8_percent_encode(next_token, percent_encoding::NON_ALPHANUMERIC)
        ));
    }
    let path = match query.is_empty() {
        true => "/source-uploads".to_string(),
        false => format!("/source-uploads?{}", query.join("&")),
    };
    send(router, "GET", &path, None).await
}

/// `DeleteSourceUpload`: `DELETE /source-uploads/{SourceUploadId}`.
async fn delete_source_upload(router: &MultiServiceRouter, source_upload_id: &str) -> Reply {
    send(
        router,
        "DELETE",
        &format!("/source-uploads/{source_upload_id}"),
        None,
    )
    .await
}

/// The destination a create published, read off its `ZipUpload`.
fn published_url(reply: &Reply, case: &str) -> String {
    let zip_upload = reply
        .ok(case)
        .get("ZipUpload")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ZipUpload, got {:?}", reply.body));
    zip_upload
        .get("UploadUrl")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an UploadUrl, got {zip_upload:?}"))
        .to_string()
}

/// The `SizeInBytes` a read reports.
fn reported_size(reply: &Reply, case: &str) -> i64 {
    reply
        .ok(case)
        .get("SizeInBytes")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a SizeInBytes, got {:?}",
                reply.body
            )
        })
}

/// An archive of `filler_bytes` bytes of content, distinct per `seed`: it opens with the
/// local file header signature a .zip carries, so the bytes a case uploads look like the
/// artifact they stand for.
fn archive(seed: &str, filler_bytes: usize) -> Vec<u8> {
    let mut bytes = b"PK\x03\x04".to_vec();
    bytes.extend_from_slice(seed.as_bytes());
    bytes.extend(
        seed.bytes()
            .cycle()
            .take(filler_bytes)
            .map(|byte| byte ^ 0x5a),
    );
    bytes
}

/// The lowercase hexadecimal SHA-256 of `bytes`.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// The padded Base64 SHA-256 of `bytes`.
fn sha256_base64(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    aws_smithy_types::base64::encode(sha2::Sha256::digest(bytes).as_slice())
}

/// One row of the table: how the digest of the artifact is stated, and the artifact.
struct Row {
    case: &'static str,
    /// The artifact's own bytes.
    artifact: Vec<u8>,
    /// The digest the source upload is created with, over those very bytes.
    digest: String,
}

/// The rows: the forms one artifact's digest is stated in, over artifacts that differ in
/// size and content — the empty archive, a small one, and one of a few thousand bytes.
fn rows() -> Vec<Row> {
    let small = archive("small", 64);
    let medium = archive("medium", 4_096);
    let labelled = archive("labelled", 512);
    let upper = archive("upper", 128);
    let empty: Vec<u8> = Vec::new();
    vec![
        Row {
            case: "hexadecimal sha-256 of a small archive",
            digest: sha256_hex(&small),
            artifact: small,
        },
        Row {
            case: "base64 sha-256 of a few thousand bytes",
            digest: sha256_base64(&medium),
            artifact: medium,
        },
        Row {
            case: "a digest labelled with its function",
            digest: format!("sha256:{}", sha256_hex(&labelled)),
            artifact: labelled,
        },
        Row {
            case: "uppercase hexadecimal sha-256",
            digest: sha256_hex(&upper).to_ascii_uppercase(),
            artifact: upper,
        },
        Row {
            case: "the digest of an empty body",
            digest: sha256_hex(&empty),
            artifact: empty,
        },
    ]
}

/// RULE: a source upload reserves one artifact and publishes a destination for it; the
/// bytes PUT to that destination are stored when they are the artifact the reservation's
/// digest names, and the size a read reports is the size of the bytes the store holds.
#[tokio::test]
async fn an_artifact_put_to_its_destination_is_what_a_read_reports_the_size_of() {
    let router = emulator();
    for row in rows() {
        let case = row.case;
        let created = create_source_upload(&router, &row.digest).await;
        let source_upload_id = created.text(case, "SourceUploadId");
        assert!(
            !source_upload_id.is_empty()
                && source_upload_id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
            "case {case:?}: expected an id inside SourceUploadId's own pattern, got \
             {source_upload_id:?}"
        );
        let url = published_url(&created, case);
        assert!(
            url.contains("/source-uploads/") && url.contains("/zip/"),
            "case {case:?}: expected a destination under the source upload's own path, got \
             {url:?}"
        );

        // The read before anything is uploaded: the reservation as it was created, with
        // no artifact behind it yet.
        let before = get_source_upload(&router, &source_upload_id).await;
        assert_eq!(
            before.text(case, "SourceUploadId"),
            source_upload_id,
            "case {case:?}: expected the read to report the stored upload, got {:?}",
            before.body
        );
        assert_eq!(
            published_url(&before, case),
            url,
            "case {case:?}: expected the read to report the destination the create \
             published, got {:?}",
            before.body
        );
        assert_eq!(
            reported_size(&before, case),
            0,
            "case {case:?}: expected no artifact to be reported before one is uploaded, got \
             {:?}",
            before.body
        );

        // The write, followed exactly as a client that was handed the URL follows it.
        let written = follow(&router, "PUT", &url, &row.artifact).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected the artifact the digest names to be accepted, got {} \
             {:?} {:?}",
            written.status, written.error_code, written.body
        );
        // A write that lands answers with the entity tag of the bytes it stored.
        assert!(
            !written.etag.is_empty(),
            "case {case:?}: expected the stored artifact's entity tag, got none"
        );

        let after = get_source_upload(&router, &source_upload_id).await;
        let expected = i64::try_from(row.artifact.len()).expect("the artifact's length fits");
        assert_eq!(
            reported_size(&after, case),
            expected,
            "case {case:?}: expected the size of the {expected} bytes put to the destination, \
             got {:?}",
            after.body
        );
        // A read changes nothing: the same read again answers identically.
        let again = get_source_upload(&router, &source_upload_id).await;
        assert_eq!(
            again.ok(case),
            after.ok(case),
            "case {case:?}: expected a second read to answer identically"
        );
    }
}

/// RULE, the other way round: bytes that are not the artifact the reservation's digest
/// names are refused, and the reservation keeps whatever it held.
#[tokio::test]
async fn a_zip_that_is_not_the_one_reserved_is_refused() {
    let router = emulator();
    let reserved = archive("reserved", 256);
    let mut one_byte_changed = reserved.clone();
    let last = one_byte_changed.len() - 1;
    one_byte_changed[last] ^= 0xff;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("another archive entirely", archive("another", 1_024)),
        ("the same archive with one byte changed", one_byte_changed),
        ("a truncated archive", reserved[..reserved.len() / 2].to_vec()),
        ("the same bytes twice over", [reserved.clone(), reserved.clone()].concat()),
        ("no bytes at all", Vec::new()),
    ];
    for (case, offered) in cases {
        let created = create_source_upload(&router, &sha256_hex(&reserved)).await;
        let source_upload_id = created.text(case, "SourceUploadId");
        let url = published_url(&created, case);

        let refused = follow(&router, "PUT", &url, &offered).await;
        refused.plane_refused(case, 400, "BadDigest");

        let read = get_source_upload(&router, &source_upload_id).await;
        assert_eq!(
            reported_size(&read, case),
            0,
            "case {case:?}: expected the refused bytes to be stored nowhere, got {:?}",
            read.body
        );

        // The artifact the reservation DOES name still lands at the same destination,
        // which is what makes the refusal above about the bytes and not about the URL.
        let accepted = follow(&router, "PUT", &url, &reserved).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected the reserved artifact to still be accepted, got {} {:?}",
            accepted.status, accepted.body
        );
        assert_eq!(
            reported_size(&get_source_upload(&router, &source_upload_id).await, case),
            i64::try_from(reserved.len()).expect("the artifact's length fits"),
            "case {case:?}: expected the reserved artifact's size to be reported"
        );
    }
}

/// RULE: a destination belongs to ONE reservation, so the artifact of another source
/// upload is refused at it and neither reservation is changed.
#[tokio::test]
async fn the_artifact_of_another_source_upload_is_refused_at_a_destination() {
    let case = "the artifact of another source upload";
    let router = emulator();
    let mine = archive("mine", 300);
    let theirs = archive("theirs", 300);
    let first = create_source_upload(&router, &sha256_hex(&mine)).await;
    let second = create_source_upload(&router, &sha256_base64(&theirs)).await;
    let first_id = first.text(case, "SourceUploadId");
    let second_id = second.text(case, "SourceUploadId");
    assert_ne!(
        first_id, second_id,
        "case {case:?}: expected two source uploads to be addressed by different ids"
    );
    let first_url = published_url(&first, case);
    let second_url = published_url(&second, case);
    assert_ne!(
        first_url, second_url,
        "case {case:?}: expected each reservation to publish its own destination"
    );

    follow(&router, "PUT", &first_url, &theirs)
        .await
        .plane_refused(case, 400, "BadDigest");
    follow(&router, "PUT", &second_url, &mine)
        .await
        .plane_refused(case, 400, "BadDigest");
    for (which, id) in [("the first", &first_id), ("the second", &second_id)] {
        assert_eq!(
            reported_size(&get_source_upload(&router, id).await, case),
            0,
            "case {case:?}: expected {which} reservation to hold nothing after the refusals"
        );
    }

    // Each artifact lands at its own destination.
    for (which, url, artifact, id) in [
        ("the first", &first_url, &mine, &first_id),
        ("the second", &second_url, &theirs, &second_id),
    ] {
        let written = follow(&router, "PUT", url, artifact).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected {which} artifact to be accepted at its own destination, \
             got {} {:?}",
            written.status, written.body
        );
        assert_eq!(
            reported_size(&get_source_upload(&router, id).await, case),
            i64::try_from(artifact.len()).expect("the artifact's length fits"),
            "case {case:?}: expected {which} reservation to report its own artifact's size"
        );
    }
}

/// RULE: a destination admits only the authorization this service PUBLISHED for it — the
/// presigned presentation of the URL it signed, signature included — so a write presenting
/// a different signature, or none at all, is refused and stores nothing. It is also WRITTEN
/// and nothing else, and only a destination this service published exists at all.
#[tokio::test]
async fn a_destination_answers_only_the_write_it_was_published_for() {
    let case = "a destination this service published";
    let router = emulator();
    let artifact = archive("methods", 48);
    let created = create_source_upload(&router, &sha256_hex(&artifact)).await;
    let url = published_url(&created, case);

    for method in ["GET", "DELETE", "POST"] {
        let refused = follow(&router, method, &url, b"").await;
        refused.plane_refused(
            &format!("{case}: {method} on a destination"),
            405,
            "MethodNotAllowed",
        );
    }

    // The authorization the URL presents is what admits the write: a presentation this
    // service did not sign for this destination is refused, whatever else it carries.
    let (address, query) = url
        .split_once('?')
        .unwrap_or_else(|| panic!("case {case:?}: expected a presigned destination, got {url:?}"));
    let tampered: Vec<(&str, String)> = vec![
        (
            "another signature",
            format!(
                "{address}?{}",
                replace_field(query, "X-Amz-Signature", &"0".repeat(64))
            ),
        ),
        (
            "a window widened past the one that was signed",
            format!("{address}?{}", replace_field(query, "X-Amz-Expires", "604800")),
        ),
        (
            "a credential scope that was not signed",
            format!(
                "{address}?{}",
                replace_field(
                    query,
                    "X-Amz-Credential",
                    "AKIDEXAMPLE%2F20260101%2Fus-east-1%2Famplifygen3%2Faws4_request"
                )
            ),
        ),
    ];
    for (which, address) in tampered {
        let refused = follow(&router, "PUT", &address, &artifact).await;
        refused.plane_refused(
            &format!("{case}: {which}"),
            403,
            "SignatureDoesNotMatch",
        );
    }
    // And a request to the destination's path presenting no authorization at all.
    let unsigned = follow(&router, "PUT", address, &artifact).await;
    unsigned.plane_refused(&format!("{case}: no authorization at all"), 403, "AccessDenied");

    let unpublished = [
        (
            "a receipt this service never minted",
            format!(
                "https://amplifygen3.{REGION}.amazonaws.com/source-uploads/{}/zip/{}",
                created.text(case, "SourceUploadId"),
                "0123456789abcdef0123456789abcdef"
            ),
        ),
        (
            "a source upload that does not exist",
            format!(
                "https://amplifygen3.{REGION}.amazonaws.com/source-uploads/no-such-upload/zip/\
                 0123456789abcdef0123456789abcdef"
            ),
        ),
    ];
    for (unknown, url) in unpublished {
        let answered = follow(&router, "PUT", &url, &artifact).await;
        assert!(
            answered.status >= 400,
            "case {unknown:?}: expected a destination this service never published to be \
             served by nobody, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // And the reservation still holds nothing: none of the above wrote anything.
    assert_eq!(
        reported_size(
            &get_source_upload(&router, &created.text(case, "SourceUploadId")).await,
            case
        ),
        0,
        "case {case:?}: expected nothing to have been stored"
    );

    // The destination the service DID publish still takes the artifact it reserved, which
    // is what makes every refusal above about the authorization and not about the address.
    let written = follow(&router, "PUT", &url, &artifact).await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: expected the published destination to still accept the artifact, got \
         {} {:?}",
        written.status, written.body
    );
}

/// `query` with the value of `field` replaced by `value`, leaving every other field as the
/// service published it.
fn replace_field(query: &str, field: &str, value: &str) -> String {
    query
        .split('&')
        .map(|item| match item.split_once('=') {
            Some((name, _)) if name == field => format!("{name}={value}"),
            _ => item.to_string(),
        })
        .collect::<Vec<String>>()
        .join("&")
}

/// RULE: a read of a source upload this service holds nothing under is the modelled 404,
/// and the instants a reservation reports are its own — the destination expires no later
/// than the upload it belongs to.
#[tokio::test]
async fn a_reservation_reports_its_own_instants_and_an_unknown_id_is_not_found() {
    let case = "the instants of a reservation";
    let router = emulator();
    let artifact = archive("instants", 16);
    let created = create_source_upload(&router, &sha256_hex(&artifact)).await;
    let source_upload_id = created.text(case, "SourceUploadId");
    let read = get_source_upload(&router, &source_upload_id).await;
    let created_at = read
        .ok(case)
        .get("CreatedAt")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a CreatedAt, got {:?}", read.body));
    let upload_expires_at = read
        .ok(case)
        .get("UploadExpiresAt")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an UploadExpiresAt, got {:?}",
                read.body
            )
        });
    let url_expires_at = read
        .ok(case)
        .get("ZipUpload")
        .and_then(|zip| zip.get("UrlExpiresAt").cloned())
        .and_then(|value| value.as_f64())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a UrlExpiresAt, got {:?}",
                read.body
            )
        });
    assert!(
        created_at < url_expires_at && url_expires_at <= upload_expires_at,
        "case {case:?}: expected creation before the URL's expiry and the URL to expire no \
         later than the upload, got created_at={created_at}, url_expires_at={url_expires_at}, \
         upload_expires_at={upload_expires_at}"
    );
    assert_eq!(
        created
            .ok(case)
            .get("UploadExpiresAt")
            .and_then(Value::as_f64),
        Some(upload_expires_at),
        "case {case:?}: expected the create and the read to report one expiry"
    );

    let unknown = "no-such-source-upload";
    let refused = get_source_upload(&router, unknown).await;
    refused.refused("an id nothing is held under", 404, "ResourceNotFoundException");
    // The refusal names the resource class and nothing else — it does not quote the id
    // the request carried (`state::source_uploads::source_upload_not_found_message`).
    assert!(
        !refused.message().contains(unknown),
        "case \"an id nothing is held under\": expected a refusal that does not quote the id, \
         got {:?}",
        refused.message()
    );
}

/// RULE: a listing of source uploads reports the SAME stored reservations a read of each
/// one reports — the same ids and the same artifact sizes — one page at a time, and
/// refuses a token it did not issue.
#[tokio::test]
async fn the_listing_reports_the_reservations_the_store_holds() {
    let case = "three reservations, two of them uploaded to";
    let router = emulator();
    let artifacts = [archive("one", 10), archive("two", 200), archive("three", 30)];
    let mut ids: Vec<String> = Vec::new();
    for (index, artifact) in artifacts.iter().enumerate() {
        let created = create_source_upload(&router, &sha256_hex(artifact)).await;
        let id = created.text(case, "SourceUploadId");
        // Only the first two artifacts are uploaded, so the third is listed with no
        // artifact behind it.
        if index < 2 {
            let written = follow(&router, "PUT", &published_url(&created, case), artifact).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: expected artifact {index} to be accepted, got {} {:?}",
                written.status, written.body
            );
        }
        ids.push(id);
    }

    // The whole listing, walked one page of two at a time.
    let mut listed: Vec<(String, i64)> = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..3 {
        let reply = list_source_uploads(&router, Some(2), next_token.as_deref()).await;
        let body = reply.ok(case);
        let uploads = body
            .get("SourceUploads")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected SourceUploads, got {body:?}"));
        assert!(
            uploads.len() <= 2,
            "case {case:?}: expected at most the page size the request asked for on page \
             {page}, got {}",
            uploads.len()
        );
        for upload in uploads {
            let id = upload
                .get("SourceUploadId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a SourceUploadId, got {upload:?}")
                })
                .to_string();
            let size = upload
                .get("SizeInBytes")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| panic!("case {case:?}: expected a SizeInBytes, got {upload:?}"));
            listed.push((id, size));
        }
        next_token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    assert!(
        next_token.is_none(),
        "case {case:?}: expected the walk to end, got a further token {next_token:?}"
    );
    assert_eq!(
        listed.len(),
        ids.len(),
        "case {case:?}: expected every reservation to be listed once, got {listed:?}"
    );
    // Every listed summary agrees with the read of that same reservation.
    for (id, size) in &listed {
        let read = get_source_upload(&router, id).await;
        assert_eq!(
            reported_size(&read, case),
            *size,
            "case {case:?}: expected the listing and the read of {id} to report one size"
        );
    }
    let mut listed_ids: Vec<String> = listed.iter().map(|(id, _)| id.clone()).collect();
    let mut expected_ids = ids.clone();
    listed_ids.sort();
    expected_ids.sort();
    assert_eq!(
        listed_ids, expected_ids,
        "case {case:?}: expected the listing to report the reservations the store holds"
    );

    list_source_uploads(&router, None, Some("not-a-token-this-listing-issued"))
        .await
        .refused("a token this listing did not issue", 400, "ValidationException");
}

/// RULE: deleting a source upload removes the reservation and the artifact written to its
/// destination together — a later read finds nothing, the listing no longer reports it,
/// and its destination names nothing at all.
#[tokio::test]
async fn deleting_a_source_upload_removes_its_artifact_with_it() {
    let case = "a reservation with an artifact behind it";
    let router = emulator();
    let artifact = archive("deleted", 128);
    let created = create_source_upload(&router, &sha256_hex(&artifact)).await;
    let source_upload_id = created.text(case, "SourceUploadId");
    let url = published_url(&created, case);
    let written = follow(&router, "PUT", &url, &artifact).await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: expected the artifact to be accepted, got {} {:?}",
        written.status, written.body
    );

    let deleted = delete_source_upload(&router, &source_upload_id).await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: expected the modelled 204, got {} {:?}",
        deleted.status, deleted.body
    );

    get_source_upload(&router, &source_upload_id)
        .await
        .refused("a read after the delete", 404, "ResourceNotFoundException");
    delete_source_upload(&router, &source_upload_id)
        .await
        .refused("a second delete", 404, "ResourceNotFoundException");
    let listed = list_source_uploads(&router, None, None).await;
    let uploads = listed
        .ok(case)
        .get("SourceUploads")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        uploads.is_empty(),
        "case {case:?}: expected the listing to report nothing after the delete, got {uploads:?}"
    );
    let answered = follow(&router, "PUT", &url, &artifact).await;
    assert!(
        answered.status >= 400,
        "case {case:?}: expected the destination of a deleted reservation to name nothing, got \
         {} {:?}",
        answered.status,
        answered.body
    );
}
