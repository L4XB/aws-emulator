// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WIDTH a `versionId` may carry: the published ceiling on a version
//! id, and which side of it a token has to be on to name a version at all.
//!
//! RULE: a version id is an OPAQUE token S3 issues, and the published ceiling on one
//! ("Version IDs are Unicode, UTF-8 encoded, URL-ready, opaque strings that are no more than
//! 1,024 bytes long", Amazon S3 User Guide, *Using versioning in S3 buckets*) bounds it from
//! above: a token must be SHORTER than that ceiling, so the ceiling itself is over it. A token
//! at or past it is no version id of any object in any bucket, which makes it a bad ARGUMENT —
//! HTTP 400 `InvalidArgument` with `Invalid version id specified` — while a token inside the
//! published widths that names no stored version is the absent version, HTTP 404
//! `NoSuchVersion`. The same classification holds on every operation that takes one `versionId`
//! argument, so one token is well-formed or malformed everywhere.
//!
//! The rows differ along what the rule generalises over: the token's WIDTH either side of the
//! ceiling (the shortest width the shape admits, a width between the bounds, one character
//! short of the ceiling, the ceiling itself, one past it, and far past it) and the ALPHABET the
//! token is drawn from at the two widths that bracket the ceiling (letters, digits, and the
//! unreserved characters the shape holds) — so a row that passes only for one kind of
//! character fails here.
//!
//! The sibling suite `version_id_classification.rs` pins the whole classification over the
//! shape's other dimensions; this one is about the ceiling itself.

use service_com_amazonaws_s3_amazons3::state::{
    MAX_VERSION_ID_CHARS, VERSION_ID_CHARS, VERSION_ID_WIDTH_CEILING,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_versioning::{head_object, set_versioning};

/// The key every row addresses.
const KEY: &str = "widths.bin";

/// What a row expects of the answer: the status, the wire error code and the message beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Expected {
    status: u16,
    code: &'static str,
    message: &'static str,
}

/// A `versionId` no issuer's token could be: HTTP 400, the refused argument.
const MALFORMED: Expected = Expected {
    status: 400,
    code: "InvalidArgument",
    message: "Invalid version id specified",
};

/// A `versionId` inside the published widths that names no stored version: HTTP 404.
const ABSENT: Expected = Expected {
    status: 404,
    code: "NoSuchVersion",
    message: "The specified version does not exist.",
};

/// One row: how wide the token is, which character it is written with, and how it is
/// classified.
struct Row {
    case: &'static str,
    width: usize,
    /// The character the token is built from. The shape restricts neither the case nor which
    /// of its alphabet a token draws on, so a row states its own.
    character: char,
    expected: Expected,
}

/// The table, built from the published widths rather than from numbers written out here.
fn rows() -> Vec<Row> {
    let ceiling = VERSION_ID_WIDTH_CEILING;
    vec![
        Row {
            case: "the shortest width the shape admits",
            width: VERSION_ID_CHARS,
            character: 'z',
            expected: ABSENT,
        },
        Row {
            case: "a width between the bounds",
            width: VERSION_ID_CHARS + 97,
            character: '7',
            expected: ABSENT,
        },
        Row {
            case: "the widest token the ceiling admits",
            width: MAX_VERSION_ID_CHARS,
            character: 'x',
            expected: ABSENT,
        },
        Row {
            case: "the widest token the ceiling admits, in digits",
            width: MAX_VERSION_ID_CHARS,
            character: '4',
            expected: ABSENT,
        },
        Row {
            case: "the widest token the ceiling admits, in one of the unreserved characters",
            width: MAX_VERSION_ID_CHARS,
            character: '-',
            expected: ABSENT,
        },
        Row {
            case: "the ceiling itself",
            width: ceiling,
            character: 'x',
            expected: MALFORMED,
        },
        Row {
            case: "the ceiling itself, in digits",
            width: ceiling,
            character: '4',
            expected: MALFORMED,
        },
        Row {
            case: "the ceiling itself, in one of the unreserved characters",
            width: ceiling,
            character: '-',
            expected: MALFORMED,
        },
        Row {
            case: "one character past the ceiling",
            width: ceiling + 1,
            character: 'x',
            expected: MALFORMED,
        },
        Row {
            case: "far past the ceiling",
            width: ceiling * 2,
            character: 'x',
            expected: MALFORMED,
        },
    ]
}

/// What one operation answered for one row, held to that row's expectation.
fn held_to(
    case: &str,
    operation: &str,
    answer: &Answer,
    version_id: &str,
    expected: Expected,
    reads_a_body: bool,
) {
    assert_eq!(
        answer.status, expected.status,
        "case {case:?}/{operation}: expected HTTP {} for a {}-character token, got {} with \
         body {:?}",
        expected.status,
        version_id.chars().count(),
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        expected.code,
        "case {case:?}/{operation}: expected {:?}, got {:?}",
        expected.code,
        answer.error_code()
    );
    // HEAD carries no body, so only the operations that answer one are held to the message.
    if reads_a_body {
        assert_eq!(
            answer.error_message(),
            expected.message,
            "case {case:?}/{operation}: expected the message {:?}, got {:?}",
            expected.message,
            answer.error_message()
        );
    }
}

/// RULE: a `versionId` has to be SHORTER than the published ceiling to name a version, and one
/// at or past it is the refused argument — the same way on every read that takes one.
#[tokio::test]
async fn a_version_id_at_the_published_ceiling_is_a_refused_argument() {
    let router: MultiServiceRouter = router();
    let name = "version-id-width-ceiling";
    bucket(&router, name).await;
    set_versioning(&router, name, "Enabled").await;
    let written = put_object(&router, name, KEY, b"held", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let minted = written
        .header("x-amz-version-id")
        .expect("a versioning-enabled bucket reports the version id it minted");

    for row in rows() {
        let case = row.case;
        let version_id: String = std::iter::repeat_n(row.character, row.width).collect();
        assert_ne!(
            version_id, minted,
            "case {case:?}: no row may name the id the store actually minted"
        );
        let query = format!("?versionId={version_id}");
        held_to(
            case,
            "GetObject",
            &get_object(&router, name, KEY, &query, &[]).await,
            &version_id,
            row.expected,
            true,
        );
        held_to(
            case,
            "HeadObject",
            &head_object(&router, name, KEY, &query).await,
            &version_id,
            row.expected,
            false,
        );
    }

    // The id the store DID mint is served throughout, so every row above failed on the width
    // of what it named rather than on the `versionId` parameter being refused outright.
    let read = get_object(&router, name, KEY, &format!("?versionId={minted}"), &[]).await;
    assert_eq!(
        read.status,
        200,
        "the minted version must still be readable, got {} with body {:?}",
        read.status,
        text(&read)
    );
}
