// SPDX-License-Identifier: CC0-1.0

//! How S3 READS the value of a request header that names a STATE or a NAMED ALGORITHM rather
//! than carrying free text — and which of them it refuses.
//!
//! Two headers of this service carry such a value:
//!
//! * `x-amz-sdk-checksum-algorithm` names which digest of the payload the client computed
//!   ("indicates the algorithm used to create the checksum for the object",
//!   `PutObjectRequest$ChecksumAlgorithm`). The ten spellings its enum publishes
//!   (`smithy_query(query="shape",shape="ChecksumAlgorithm")`) differ in more than case, so
//!   reading the value case-insensitively can turn no algorithm into another: S3 computes the
//!   digest the client named however the client cased it, and a value the enum does not publish
//!   at all is refused 400 `InvalidRequest` with the fixed sentence naming the header.
//! * a header bound to a BOOLEAN member names one of two STATES, and the two lexical forms a
//!   boolean takes are what such a member may carry: a value stating neither is refused where
//!   the header asks the service to CARRY SOMETHING OUT — 400 `InvalidArgument` with the fixed
//!   sentence stating the two forms and the `<ArgumentName>` naming the header — while the flag
//!   a `CreateBucket` merely asks for Object Lock with is served either way, which is pinned
//!   beside this suite ([`super::zz_probe`]).
//!
//! What the rows generalise over: the CASE a published value is spelled in, which OPERATION the
//! header arrived on, and — for the boolean — which state the value names and whether it names
//! one at all.

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The header naming the algorithm a request's own payload checksum is computed under.
const SDK_CHECKSUM_ALGORITHM_HEADER: &str = "x-amz-sdk-checksum-algorithm";

/// The code and the fixed sentence S3 answers a value that enum does not publish with.
const INVALID_REQUEST_CODE: &str = "InvalidRequest";
/// See [`INVALID_REQUEST_CODE`].
const UNPUBLISHED_ALGORITHM_MESSAGE: &str = "Value for x-amz-sdk-checksum-algorithm header is \
                                             invalid.";

/// The code and the fixed sentence S3 answers a boolean-valued header stating neither form with.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";
/// See [`INVALID_ARGUMENT_CODE`].
const BOOLEAN_ARGUMENT_MESSAGE: &str = "Value should be either 'true' or 'false'";

/// The tag set every `PutBucketTagging` below writes, as the document the request carries.
const TAGGING_DOCUMENT: &str =
    "<Tagging><TagSet><Tag><Key>team</Key><Value>storage</Value></Tag></TagSet></Tagging>";

#[tokio::test]
async fn a_checksum_algorithm_header_is_read_however_the_client_cases_it() {
    let router = router();
    let name = "checksum-algorithm-spellings";
    bucket(&router, name).await;

    let body: &[u8] = b"the payload the digest is computed over";
    // The spellings a client may state one published value in: the model's own, lower case, and
    // mixed case. Each names the SAME algorithm, so each must be served.
    let spellings = ["CRC32", "crc32", "Crc32", "cRc32"];

    for (index, spelling) in spellings.iter().enumerate() {
        let value = digest("CRC32", body);
        let key = format!("objects/{index}.bin");
        let written = put_object(
            &router,
            name,
            &key,
            body,
            &[
                (SDK_CHECKSUM_ALGORITHM_HEADER, spelling),
                ("x-amz-checksum-crc32", value.as_str()),
            ],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {spelling:?}/PutObject: a published algorithm must be served, got {} with \
             body {:?}",
            written.status,
            text(&written)
        );
        assert_eq!(
            written.header("x-amz-checksum-crc32").as_deref(),
            Some(value.as_str()),
            "case {spelling:?}/PutObject: the stored object's digest must be reported, got {:?}",
            written.header("x-amz-checksum-crc32")
        );

        // The same reading on another operation the model marks with the request-checksum
        // trait, whose payload is a DOCUMENT rather than an object's bytes.
        let tagged = send(
            &router,
            "PUT",
            &format!("/{name}?tagging"),
            &[
                (SDK_CHECKSUM_ALGORITHM_HEADER, spelling),
                (
                    "x-amz-checksum-crc32",
                    digest("CRC32", TAGGING_DOCUMENT.as_bytes()).as_str(),
                ),
            ],
            TAGGING_DOCUMENT,
        )
        .await;
        assert_eq!(
            tagged.status, 204,
            "case {spelling:?}/PutBucketTagging: a published algorithm must be served, got {} \
             with body {:?}",
            tagged.status,
            text(&tagged)
        );
    }

    // A value the enum publishes in NO case names no algorithm at all, and is still refused —
    // only the case is read loosely.
    for unpublished in ["crc33", "CRC-32", "nonsense"] {
        let refused = put_object(
            &router,
            name,
            "objects/unpublished.bin",
            body,
            &[(SDK_CHECKSUM_ALGORITHM_HEADER, unpublished)],
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {unpublished:?}: an unpublished algorithm must be refused, got {} with body \
             {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_CODE,
            "case {unpublished:?}: expected the code {INVALID_REQUEST_CODE}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            UNPUBLISHED_ALGORITHM_MESSAGE,
            "case {unpublished:?}: expected the sentence {UNPUBLISHED_ALGORITHM_MESSAGE:?}, got \
             {:?}",
            refused.error_message()
        );
    }
}

#[tokio::test]
async fn a_boolean_header_an_operation_acts_on_is_refused_for_a_value_naming_neither_state() {
    let router = router();
    let name = "boolean-header-values";
    bucket(&router, name).await;
    let stored = put_object(&router, name, "objects/held.txt", b"payload", &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The two forms the state a delete ACTS ON may be stated in ("indicates whether S3 Object
    // Lock should bypass Governance-mode restrictions",
    // `DeleteObjectRequest$BypassGovernanceRetention`): each names a state, so each is READ —
    // against a bucket that has S3 Object Lock, since the bypass asks for a governance-mode
    // retention to be lifted and only such a bucket holds one (a bucket without Object Lock
    // refuses the field for what it asks, whatever boolean it carries, which is pinned in
    // [`super::batch_delete_request_refusals`]).
    let locked = "boolean-header-values-locked";
    send(
        &router,
        "PUT",
        &format!("/{locked}"),
        &[("x-amz-bucket-object-lock-enabled", "true")],
        "",
    )
    .await;
    for spelling in ["true", "false"] {
        let key = format!("objects/{spelling}.txt");
        put_object(&router, locked, &key, b"payload", &[]).await;
        let deleted = send_bytes(
            &router,
            "DELETE",
            &format!("/{locked}/{key}"),
            &[("x-amz-bypass-governance-retention", spelling)],
            b"",
        )
        .await;
        assert_eq!(
            deleted.status, 204,
            "case {spelling:?}: the delete must be served, got {} with body {:?}",
            deleted.status,
            text(&deleted)
        );
    }

    // And a value naming NEITHER state is refused for the header, with the fixed sentence and
    // the `<ArgumentName>` the caller has to re-spell.
    for stated in ["TRUE", "yes", "1", "enabled"] {
        let refused: Answer = send_bytes(
            &router,
            "DELETE",
            &format!("/{name}/objects/held.txt"),
            &[("x-amz-bypass-governance-retention", stated)],
            b"",
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {stated:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_ARGUMENT_CODE,
            "case {stated:?}: expected the code {INVALID_ARGUMENT_CODE}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            BOOLEAN_ARGUMENT_MESSAGE,
            "case {stated:?}: expected the sentence {BOOLEAN_ARGUMENT_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("ArgumentName").as_deref(),
            Some("x-amz-bypass-governance-retention"),
            "case {stated:?}: the refusal must name the header, got {:?} in body {:?}",
            refused.element("ArgumentName"),
            text(&refused)
        );
    }
}
