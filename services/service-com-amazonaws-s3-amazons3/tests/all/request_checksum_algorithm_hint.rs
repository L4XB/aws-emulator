// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the REQUEST-CHECKSUM ALGORITHM HINT a write carries in
//! `x-amz-sdk-checksum-algorithm`.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, message, stored state) rather than any handler's
//! internals.
//!
//! The rule under test, asserted over a SET of inputs rather than one request: on an operation
//! the model marks `httpChecksum {requestAlgorithmMember: ChecksumAlgorithm}` that member
//! "indicates the algorithm used to create the checksum for the object when you use the SDK"
//! and "will not provide any additional functionality if you don't use the SDK"
//! (`PutObjectRequest$ChecksumAlgorithm`), so its value only selects which
//! `x-amz-checksum-<algorithm>` header the client computes: S3 verifies the checksum header
//! the request actually carried and never judges the hint itself. So a hint naming an
//! algorithm the model's `ChecksumAlgorithm` enum does not publish is SERVED when the checksum
//! beside it describes the payload, is refused `BadDigest` when it does not — named for the
//! algorithm of the checksum header that was sent — and is refused for the MISSING value when
//! the request supplies none at all, because "when you send this header, there must be a
//! corresponding `x-amz-checksum` or `x-amz-trailer` header sent" (the same member).
//!
//! The rows differ along what the rule generalises over: the OPERATION (and so the method, the
//! address and the payload the checksum covers), the HINT value (a digest family S3 has no
//! implementation of, a near-miss of a published name, a list where one value belongs, a
//! published name in another case) and the ALGORITHM the checksum value beside it is computed
//! under. The recorded case — a journal-table configuration whose hint is a digest family
//! outside the enum and whose `x-amz-checksum-crc32` is correct — is ONE row.
//!
//! The algorithm bound to `x-amz-checksum-algorithm` instead — the one a copy and a multipart
//! initiation name for the checksum S3 is to COMPUTE and store for the object, a parameter of
//! the operation rather than a client-side hint — keeps its own refusal, which
//! [`super::checksum_algorithm_refusal`] pins.

use std::time::{Duration, Instant};

use service_com_amazonaws_s3_amazons3::state::{checksum_header_name, full_object_checksum};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The header the SDK's request-algorithm hint travels in: the `@httpHeader` every
/// `ChecksumAlgorithm` member that is an `httpChecksum` request-algorithm member binds
/// (`smithy_query(query="operation",operation="CreateBucketMetadataConfiguration,PutObject,DeleteObjects")`
/// reports `ChecksumAlgorithm: {httpHeader: "x-amz-sdk-checksum-algorithm"}` on each).
const HINT_HEADER: &str = "x-amz-sdk-checksum-algorithm";

/// The code S3 answers a request it cannot carry out as given with, at HTTP 400 (Amazon S3
/// *Error responses*, list of error codes) — what a request that declares a checksum and sends
/// no value for it earns.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a digest that does not describe the bytes received with, at HTTP 400
/// (the same list) — the ONE refusal the verification of a declared checksum may raise.
const BAD_DIGEST: &str = "BadDigest";

/// The sentence S3 answers a request that named the algorithm of its request checksum and
/// supplied no value under it with, spelled out here rather than read from the service's own
/// constants so this suite pins the wire sentence: fixed text naming the header that declared
/// the algorithm and the two header families a value may arrive in.
const NO_CHECKSUM_VALUE_MESSAGE: &str =
    "x-amz-sdk-checksum-algorithm specified, but no corresponding x-amz-checksum-* or \
     x-amz-trailer headers were found.";

/// The sentence S3 answers a declared checksum that is not the digest of the payload with:
/// fixed text whose one variable part is the algorithm of the `x-amz-checksum-<algorithm>`
/// header the request actually sent, as the `ChecksumAlgorithm` enum spells it.
fn bad_digest_message(algorithm: &str) -> String {
    format!("The {algorithm} you specified did not match the calculated checksum.")
}

/// The key the batch-delete row retires, staged before that row's call so the delete has
/// something to do.
const STAGED_KEY: &str = "staged/retired.txt";

/// The bytes the batch-delete row's staged object holds.
const STAGED_BODY: &[u8] = b"the object a batch delete retires";

/// Bytes that are NOT any row's payload, so a digest of them is a well-formed checksum of the
/// right width that does not describe the body the request carries — which is the
/// MISMATCH leg, as distinct from a value that could not be a digest at all.
const OTHER_BYTES: &[u8] = b"bytes no request of this suite sends";

/// The journal-table configuration the metadata row asks for: the one the recorded case
/// carries, with record expiration turned off.
const JOURNAL_CONFIGURATION: &str = concat!(
    "<MetadataConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
    "<JournalTableConfiguration><RecordExpiration>",
    "<Expiration>DISABLED</Expiration>",
    "</RecordExpiration></JournalTableConfiguration>",
    "</MetadataConfiguration>"
);

/// The table name S3 Metadata gives the journal table of a V2 configuration, and the status it
/// reports once the table "has been created successfully"
/// (`JournalTableConfigurationResult$TableStatus`).
const JOURNAL_TABLE: &str = "journal";
/// See [`JOURNAL_TABLE`].
const ACTIVE: &str = "ACTIVE";

/// One operation that binds the hint, as the model binds it: the method, the address after the
/// bucket, the payload the checksum covers, the algorithm the checksum VALUE is computed under
/// and the hint the request names instead.
struct Call {
    operation: &'static str,
    method: &'static str,
    /// Everything after `/{bucket}` in the address: a subresource, or the key a write
    /// addresses.
    target: &'static str,
    body: &'static str,
    /// The `ChecksumAlgorithm` the `x-amz-checksum-<algorithm>` value beside the hint is
    /// computed under — one the model publishes, which is what the client would have chosen.
    value_algorithm: &'static str,
    /// A `ChecksumAlgorithm` the model does NOT publish
    /// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumAlgorithm")` reports
    /// `[CRC32, CRC32C, CRC64NVME, MD5, SHA1, SHA256, SHA512, XXHASH128, XXHASH3, XXHASH64]`),
    /// written onto the request the way a signing, proxy or SDK layer of a client's own would.
    hint: &'static str,
}

/// The calls: one per kind of payload the hint rides on, over two methods, so what is pinned
/// is the MEMBER rather than one operation.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "CreateBucketMetadataConfiguration",
            method: "POST",
            target: "?metadataConfiguration",
            body: JOURNAL_CONFIGURATION,
            value_algorithm: "CRC32",
            hint: "SHA3",
        },
        Call {
            operation: "PutBucketTagging",
            method: "PUT",
            target: "?tagging",
            body: "<Tagging><TagSet><Tag><Key>owner</Key><Value>ledger</Value></Tag></TagSet>\
                   </Tagging>",
            value_algorithm: "SHA256",
            hint: "SHA3-256",
        },
        Call {
            operation: "PutObject",
            method: "PUT",
            target: "/written/payload.txt",
            body: "the body a write carries",
            value_algorithm: "CRC64NVME",
            hint: "CRC32,CRC32C",
        },
        Call {
            operation: "DeleteObjects",
            method: "POST",
            target: "?delete",
            body: "<Delete><Object><Key>staged/retired.txt</Key></Object></Delete>",
            value_algorithm: "MD5",
            hint: "BLAKE3",
        },
        Call {
            operation: "PutPublicAccessBlock",
            method: "PUT",
            target: "?publicAccessBlock",
            body: "<PublicAccessBlockConfiguration>\
                   <BlockPublicAcls>false</BlockPublicAcls>\
                   <IgnorePublicAcls>false</IgnorePublicAcls>\
                   <BlockPublicPolicy>false</BlockPublicPolicy>\
                   <RestrictPublicBuckets>false</RestrictPublicBuckets>\
                   </PublicAccessBlockConfiguration>",
            value_algorithm: "SHA1",
            hint: "crc32",
        },
    ]
}

/// The bucket one row of one leg works in: its own, so no row's effect is read through another
/// row's state (a bucket carries at most one metadata configuration, so the metadata row needs
/// a fresh one per leg).
fn bucket_for(leg: &str, index: usize) -> String {
    format!("hint-{leg}-{index}")
}

/// `call` sent against `bucket`, carrying the hint and whatever checksum value `declared`
/// names.
async fn send_call(
    router: &MultiServiceRouter,
    bucket: &str,
    call: &Call,
    declared: Option<(String, String)>,
) -> Answer {
    let uri = format!("/{bucket}{}", call.target);
    let mut headers: Vec<(&str, &str)> = vec![(HINT_HEADER, call.hint)];
    if let Some((name, value)) = declared.as_ref() {
        headers.push((name.as_str(), value.as_str()));
    }
    send(router, call.method, &uri, &headers, call.body).await
}

/// The `x-amz-checksum-<algorithm>` header and value a client computing `call`'s checksum
/// would send: the digest of the payload the request carries, under the algorithm the row
/// names.
fn declared_checksum(call: &Call) -> (String, String) {
    let digest = full_object_checksum(call.value_algorithm, call.body.as_bytes())
        .unwrap_or_else(|| panic!("the store must compute a {} digest", call.value_algorithm));
    (checksum_header_name(call.value_algorithm), digest)
}

/// That same header carrying a digest of OTHER bytes: well-formed, of the width the algorithm
/// produces, and not the digest of this payload.
fn mismatched_checksum(call: &Call) -> (String, String) {
    let digest = full_object_checksum(call.value_algorithm, OTHER_BYTES)
        .unwrap_or_else(|| panic!("the store must compute a {} digest", call.value_algorithm));
    (checksum_header_name(call.value_algorithm), digest)
}

/// The bucket for one row of one leg, created, with whatever the row's call needs already in
/// it.
async fn prepared_bucket(router: &MultiServiceRouter, call: &Call, leg: &str, index: usize) -> String {
    let name = bucket_for(leg, index);
    bucket(router, &name).await;
    if call.operation == "DeleteObjects" {
        let staged = super::object_and_tagging_roundtrip::put_object(
            router,
            &name,
            STAGED_KEY,
            STAGED_BODY,
            &[],
        )
        .await;
        assert_eq!(
            staged.status,
            200,
            "case {}: the object a batch delete retires must be stored first, got {} with body \
             {:?}",
            call.operation,
            staged.status,
            text(&staged)
        );
    }
    name
}

/// Whether the state `call` asks for is there, read back through the operation that reports
/// it — so what is asserted is the service's own answer about its state rather than a status
/// code the write returned.
///
/// `settle` says whether a resource this call provisions is to be WAITED for: a served call
/// leaves one that falls due at a span the store records, while a refused call leaves none at
/// all and is read once.
async fn effect_is_there(
    router: &MultiServiceRouter,
    bucket: &str,
    call: &Call,
    settle: bool,
) -> (bool, String) {
    match call.operation {
        // The journal table the configuration asks for, reported by
        // `GetBucketMetadataConfiguration` once it falls due: polled for, because a table is
        // "`CREATING` … in the process of being created" until then.
        "CreateBucketMetadataConfiguration" => {
            let read = match settle {
                true => journal_table_once_active(router, bucket).await,
                false => read_metadata_configuration(router, bucket).await,
            };
            let body = text(&read);
            let reported = read.status == 200
                && inside(&body, "JournalTableConfigurationResult").is_some_and(|journal| {
                    inside(journal, "TableName") == Some(JOURNAL_TABLE)
                        && inside(journal, "TableStatus") == Some(ACTIVE)
                        && inside(journal, "RecordExpiration")
                            .and_then(|expiration| inside(expiration, "Expiration"))
                            == Some("DISABLED")
                });
            (reported, body)
        }
        "PutBucketTagging" => {
            let read = send(router, "GET", &format!("/{bucket}?tagging"), &[], "").await;
            let body = text(&read);
            (read.status == 200 && body.contains("<Key>owner</Key>"), body)
        }
        "PutObject" => {
            let read = send(router, "GET", &format!("/{bucket}{}", call.target), &[], "").await;
            let body = text(&read);
            (read.status == 200 && body == call.body, body)
        }
        // The batch delete's effect is the ABSENCE of the object it retired, so what is read
        // back is the staged key: there while the call was refused, gone once it was served.
        "DeleteObjects" => {
            let read = send(router, "GET", &format!("/{bucket}/{STAGED_KEY}"), &[], "").await;
            let body = text(&read);
            (read.status == 404, body)
        }
        "PutPublicAccessBlock" => {
            let read = send(
                router,
                "GET",
                &format!("/{bucket}?publicAccessBlock"),
                &[],
                "",
            )
            .await;
            let body = text(&read);
            (
                read.status == 200
                    && body.contains("<BlockPublicAcls>false</BlockPublicAcls>"),
                body,
            )
        }
        other => panic!("no row of this suite drives {other}"),
    }
}

/// `GetBucketMetadataConfiguration` read until the journal table it reports is no longer the
/// `CREATING` one — the condition, rather than a wait of any particular length: the table
/// falls due at a span the store records, and the read is repeated until it reports the table
/// in service or a deadline no healthy run comes near passes.
async fn journal_table_once_active(router: &MultiServiceRouter, bucket: &str) -> Answer {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let read = read_metadata_configuration(router, bucket).await;
        let settled = inside(&text(&read), "JournalTableConfigurationResult")
            .and_then(|journal| inside(journal, "TableStatus").map(str::to_string))
            .is_some_and(|status| status == ACTIVE);
        if settled || Instant::now() >= deadline {
            return read;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// `GET /<bucket>?metadataConfiguration` — `GetBucketMetadataConfiguration`.
async fn read_metadata_configuration(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        "",
    )
    .await
}

/// The inner XML of the first `<name>…</name>` container of `fragment`, for reading a leaf out
/// of the container it belongs to.
fn inside<'a>(fragment: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = fragment.split_once(&format!("<{name}>"))?;
    let (inner, _) = rest.split_once(&format!("</{name}>"))?;
    Some(inner)
}

/// RULE: a hint naming an algorithm the model does not publish selects no verification of its
/// own, so a request carrying a correct checksum beside it is SERVED and does what it asked
/// for.
#[tokio::test]
async fn an_unpublished_algorithm_hint_is_served_when_the_checksum_describes_the_payload() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} hinting {:?}", call.operation, call.hint);
        let bucket = prepared_bucket(&router, &call, "served", index).await;
        let answered = send_call(&router, &bucket, &call, Some(declared_checksum(&call))).await;
        // Each call has its own modelled success status, so what is asserted is that the
        // request was SERVED rather than refused.
        assert!(
            (200..300).contains(&answered.status),
            "case {case}: expected the call to be served, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        let (there, body) = effect_is_there(&router, &bucket, &call, true).await;
        assert!(
            there,
            "case {case}: a served call must do what it asked for, got {body:?} from the read"
        );
    }
}

/// RULE (the refusal the hint DOES leave open): the checksum the request carried is recomputed
/// over the payload received, and a value that does not describe it is refused `BadDigest`,
/// named for the algorithm of the checksum header that was sent — not for the hint.
#[tokio::test]
async fn a_checksum_that_does_not_describe_the_payload_is_refused_bad_digest() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} hinting {:?}", call.operation, call.hint);
        let bucket = prepared_bucket(&router, &call, "mismatch", index).await;
        let answered = send_call(&router, &bucket, &call, Some(mismatched_checksum(&call))).await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            BAD_DIGEST,
            "case {case}: expected the code {BAD_DIGEST}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            bad_digest_message(call.value_algorithm),
            "case {case}: expected the sentence naming the algorithm of the checksum sent, got \
             {:?}",
            answered.error_message()
        );
        let (there, read) = effect_is_there(&router, &bucket, &call, false).await;
        assert!(
            !there,
            "case {case}: a refused call must change nothing, got {read:?} from the read"
        );
    }
}

/// RULE (the other refusal): "when you send this header, there must be a corresponding
/// `x-amz-checksum` or `x-amz-trailer` header sent" — so a request carrying the hint and no
/// value at all is refused for the MISSING value, whatever algorithm the hint names, and still
/// not for the hint itself.
#[tokio::test]
async fn a_hint_with_no_checksum_value_beside_it_is_refused_for_the_missing_value() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} hinting {:?}", call.operation, call.hint);
        let bucket = prepared_bucket(&router, &call, "novalue", index).await;
        let answered = send_call(&router, &bucket, &call, None).await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {case}: expected the code {INVALID_REQUEST}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            NO_CHECKSUM_VALUE_MESSAGE,
            "case {case}: expected the sentence naming the headers a value may arrive in, got \
             {:?}",
            answered.error_message()
        );
        let (there, read) = effect_is_there(&router, &bucket, &call, false).await;
        assert!(
            !there,
            "case {case}: a refused call must change nothing, got {read:?} from the read"
        );
    }
}

/// Every `ChecksumAlgorithm` the model publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumAlgorithm")` reports exactly
/// these ten), written out here rather than imported so a change to the set fails this suite.
const PUBLISHED_ALGORITHMS: [&str; 10] = [
    "CRC32",
    "CRC32C",
    "CRC64NVME",
    "MD5",
    "SHA1",
    "SHA256",
    "SHA512",
    "XXHASH128",
    "XXHASH3",
    "XXHASH64",
];

/// RULE (the same hint, every published algorithm): the hint is not judged either way, so a
/// request whose hint IS a published value is served exactly as one whose hint is not — what
/// decides the answer is the checksum beside it.
///
/// Driven over every algorithm the model publishes, on one operation, so the row set spans the
/// whole enum as well as the values outside it.
#[tokio::test]
async fn every_published_algorithm_is_served_under_the_same_rule() {
    let router = router();
    let name = "hint-published-values";
    bucket(&router, name).await;
    for algorithm in PUBLISHED_ALGORITHMS {
        let body = format!("<Tagging><TagSet><Tag><Key>owner</Key><Value>{algorithm}</Value>\
                            </Tag></TagSet></Tagging>");
        let digest = full_object_checksum(algorithm, body.as_bytes())
            .unwrap_or_else(|| panic!("the store must compute a {algorithm} digest"));
        let header = checksum_header_name(algorithm);
        let answered = send(
            &router,
            "PUT",
            &format!("/{name}?tagging"),
            &[(HINT_HEADER, algorithm), (header.as_str(), digest.as_str())],
            &body,
        )
        .await;
        assert!(
            (200..300).contains(&answered.status),
            "case {algorithm}: expected the tag write to be served, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        let read = send(&router, "GET", &format!("/{name}?tagging"), &[], "").await;
        assert!(
            text(&read).contains(&format!("<Value>{algorithm}</Value>")),
            "case {algorithm}: the served write must be the stored tag set, got {:?}",
            text(&read)
        );
    }
}
