// SPDX-License-Identifier: CC0-1.0

//! What a DELETE — one object's or a whole batch's — is refused for BEFORE it takes anything
//! away, and that a refused delete leaves every key it named exactly as it was.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — status, error code, message, the contextual members of the document — and what
//! the bucket holds afterwards.
//!
//! The two rules under test:
//!
//! 1. **An object key past the published byte ceiling names no object S3 can address.** "The
//!    name for a key is a sequence of Unicode characters whose UTF-8 encoding is at most 1,024
//!    bytes long" (Amazon S3 User Guide, *Creating object key names*), so a request naming a
//!    longer one is refused for the NAME — 400 `KeyTooLongError`, "Your key is too long", with
//!    the `<Size>` / `<MaxSizeAllowed>` pair — before anything is read or written. A
//!    multi-object delete names MANY keys in one document, and the refusal is about a name the
//!    document carries rather than about a delete that was attempted: the WHOLE request is
//!    refused, so none of the keys it named is taken away. A client told "deleted" for such a
//!    batch has lost the objects it did name.
//! 2. **A field that asks for behaviour only an Object Lock enabled bucket has is refused on a
//!    bucket without Object Lock.** `x-amz-bypass-governance-retention` "indicates whether S3
//!    Object Lock should bypass Governance-mode restrictions"
//!    (`DeleteObjectRequest$BypassGovernanceRetention`, and the same member on
//!    `DeleteObjects`), a retention only such a bucket holds — so on a bucket without Object
//!    Lock the field is refused, 400 `InvalidArgument` naming it in `<ArgumentName>`, with
//!    nothing deleted, rather than carried out with the field ignored.
//!
//! The rows span what each rule generalises over: for the key ceiling, HOW FAR past it the
//! name is, whether its characters are multi-byte, WHERE the over-long identifier sits among
//! the live ones, and how many keys the batch names beside it; for the bypass, which operation
//! carries the field, which state it names, and whether the addressed bucket has Object Lock.

use service_com_amazonaws_s3_amazons3::state::MAX_OBJECT_KEY_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The code and the fixed sentence S3 answers a key past the published ceiling with (Amazon S3
/// API Reference, *Error responses*: "KeyTooLongError — Your key is too long").
const KEY_TOO_LONG_CODE: &str = "KeyTooLongError";
/// See [`KEY_TOO_LONG_CODE`].
const KEY_TOO_LONG_MESSAGE: &str = "Your key is too long";

/// The code S3 answers a request field carrying a value it cannot accept with.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";

/// The field a request asks to lift a governance-mode retention through, and the fixed
/// sentence S3 refuses it on a bucket without Object Lock with.
const BYPASS_HEADER: &str = "x-amz-bypass-governance-retention";
/// See [`BYPASS_HEADER`].
const BYPASS_WITHOUT_LOCK_MESSAGE: &str =
    "x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.";

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"batch-delete-subject";

/// `POST /<bucket>?delete` — `DeleteObjects`, with the `Delete` container as the payload.
async fn delete_objects(router: &MultiServiceRouter, name: &str, entries: &str) -> Answer {
    let body = format!("<Delete xmlns=\"{XMLNS}\">{entries}</Delete>");
    send(router, "POST", &format!("/{name}?delete"), &[], &body).await
}

/// One `<Object>` identifier naming `key` and nothing else.
fn identifier(key: &str) -> String {
    format!("<Object><Key>{key}</Key></Object>")
}

/// A key of exactly `bytes` UTF-8 bytes spelled in ASCII, one character per byte.
fn ascii_key(bytes: usize) -> String {
    "k".repeat(bytes)
}

/// A key of exactly `bytes` UTF-8 bytes whose characters are MULTI-BYTE: `é` is two bytes in
/// UTF-8, so such a key carries half as many characters as it does bytes — which is what pins
/// that the ceiling counts BYTES, the unit the published rule states.
fn multibyte_key(bytes: usize) -> String {
    assert!(bytes % 2 == 1, "the row must spell an odd byte count");
    let mut key: String = "é".repeat(bytes / 2);
    key.push('k');
    assert_eq!(key.len(), bytes, "the key must measure {bytes} bytes");
    key
}

/// The keys every row of the key-ceiling table holds live objects at, which a refused batch
/// must leave exactly as they are.
const LIVE_KEYS: [&str; 3] = ["live/first.txt", "live/second.txt", "live/third.txt"];

#[tokio::test]
async fn a_batch_naming_an_over_long_key_is_refused_whole_and_deletes_nothing() {
    let router = router();

    // (case, the over-long key, where it sits among the live identifiers) — the rows differ
    // along how far past the ceiling the name is, how it is spelled, and its position in the
    // document, none of which may change the answer.
    let rows: Vec<(&str, String, usize)> = vec![
        (
            "one byte past the ceiling, named first",
            ascii_key(MAX_OBJECT_KEY_BYTES + 1),
            0,
        ),
        (
            "one byte past the ceiling, named between two live keys",
            ascii_key(MAX_OBJECT_KEY_BYTES + 1),
            1,
        ),
        (
            "far past the ceiling, named last",
            ascii_key(MAX_OBJECT_KEY_BYTES * 4),
            LIVE_KEYS.len(),
        ),
        (
            "a multi-byte key one byte past the ceiling",
            multibyte_key(MAX_OBJECT_KEY_BYTES + 1),
            2,
        ),
    ];

    for (index, (case, over_long, position)) in rows.iter().enumerate() {
        // A bucket of its own per row, so what one row left behind cannot answer for the next.
        let name = format!("batch-key-ceiling-{index}");
        bucket(&router, &name).await;
        for key in LIVE_KEYS {
            let stored = put_object(&router, &name, key, BODY, &[]).await;
            assert_eq!(
                stored.status, 200,
                "case {case:?}: the fixture write of {key:?} must succeed, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
        }

        let mut identifiers: Vec<String> = LIVE_KEYS.iter().map(|key| identifier(key)).collect();
        identifiers.insert(*position, identifier(over_long));
        let refused = delete_objects(&router, &name, &identifiers.concat()).await;

        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for a batch naming a key of {} bytes, got {} with \
             body {:?}",
            over_long.len(),
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            KEY_TOO_LONG_CODE,
            "case {case:?}: expected the code {KEY_TOO_LONG_CODE}, got {:?} in body {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            KEY_TOO_LONG_MESSAGE,
            "case {case:?}: expected the sentence {KEY_TOO_LONG_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
        // The sentence names neither number, so the pair is the only place the refusal says by
        // how much the caller has to shorten the name.
        assert_eq!(
            refused.element("Size").as_deref(),
            Some(over_long.len().to_string().as_str()),
            "case {case:?}: expected the submitted key's own byte count {} in <Size>, got {:?}",
            over_long.len(),
            refused.element("Size")
        );
        assert_eq!(
            refused.element("MaxSizeAllowed").as_deref(),
            Some(MAX_OBJECT_KEY_BYTES.to_string().as_str()),
            "case {case:?}: expected the ceiling {MAX_OBJECT_KEY_BYTES} in <MaxSizeAllowed>, got \
             {:?}",
            refused.element("MaxSizeAllowed")
        );
        // And the whole point: not one of the keys the batch named is gone.
        for key in LIVE_KEYS {
            let after = get_object(&router, &name, key, "", &[]).await;
            assert_eq!(
                after.status, 200,
                "case {case:?}: the refused batch must leave {key:?} exactly as it was, got {} \
                 with body {:?}",
                after.status,
                text(&after)
            );
            assert_eq!(
                after.body.as_ref(),
                BODY,
                "case {case:?}: {key:?} must still hold the bytes it was written with"
            );
        }
    }

    // The control: a batch whose keys are all INSIDE the ceiling — one of them of exactly the
    // ceiling, the longest name S3 stores — is carried out, so every row above was refused for
    // the bytes the one key carried rather than for being a batch of long names.
    let name = "batch-key-ceiling-served";
    bucket(&router, name).await;
    let longest = ascii_key(MAX_OBJECT_KEY_BYTES);
    for key in [LIVE_KEYS[0], longest.as_str()] {
        let stored = put_object(&router, name, key, BODY, &[]).await;
        assert_eq!(
            stored.status, 200,
            "the fixture write of a key of {} bytes must succeed, got {} with body {:?}",
            key.len(),
            stored.status,
            text(&stored)
        );
    }
    let served = delete_objects(
        &router,
        name,
        &format!("{}{}", identifier(LIVE_KEYS[0]), identifier(&longest)),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a batch inside the ceiling must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    for key in [LIVE_KEYS[0], longest.as_str()] {
        let after = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            after.status, 404,
            "the served batch must have taken a key of {} bytes away, got {}",
            key.len(),
            after.status
        );
    }
}

/// `DELETE /<bucket>/<key>` carrying `headers` — `DeleteObject`.
async fn delete_object(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    send(router, "DELETE", &format!("/{name}/{key}"), headers, "").await
}

/// A bucket created with S3 Object Lock enabled — "specifies whether you want S3 Object Lock
/// to be enabled for the new bucket" (`CreateBucketRequest$ObjectLockEnabledForBucket`), the
/// one request header that brings a bucket into being with it.
async fn object_lock_bucket(router: &MultiServiceRouter, name: &str) {
    let created = send(
        router,
        "PUT",
        &format!("/{name}"),
        &[("x-amz-bucket-object-lock-enabled", "true")],
        "",
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the Object Lock bucket {name:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

#[tokio::test]
async fn a_governance_bypass_is_refused_on_a_bucket_without_object_lock() {
    let router = router();
    let plain = "governance-bypass-plain";
    let locked = "governance-bypass-locked";
    bucket(&router, plain).await;
    object_lock_bucket(&router, locked).await;

    // (case, the bucket, the value the field carries, whether the delete is carried out) — the
    // rows span both kinds of bucket and both states the field may name: the field is refused
    // wherever it is STATED of a bucket that holds no governance retention, whichever state it
    // names, and served wherever the bucket has Object Lock.
    let rows: [(&str, &str, &str, bool); 4] = [
        ("a bypass asked for on a lock-less bucket", plain, "true", false),
        ("a bypass NOT asked for on a lock-less bucket", plain, "false", false),
        ("a bypass asked for on an Object Lock bucket", locked, "true", true),
        ("a bypass NOT asked for on an Object Lock bucket", locked, "false", true),
    ];

    for (index, (case, name, value, carried_out)) in rows.iter().enumerate() {
        // One key per row for the single-object delete and one for the batch, so a row that is
        // carried out cannot take another row's subject away.
        let single = format!("bypass/single-{index}.txt");
        let batched = format!("bypass/batched-{index}.txt");
        for key in [&single, &batched] {
            let stored = put_object(&router, name, key, BODY, &[]).await;
            assert_eq!(
                stored.status, 200,
                "case {case:?}: the fixture write of {key:?} must succeed, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
        }

        let answered = delete_object(&router, name, &single, &[(BYPASS_HEADER, value)]).await;
        let batch = send(
            &router,
            "POST",
            &format!("/{name}?delete"),
            &[(BYPASS_HEADER, value)],
            &format!("<Delete xmlns=\"{XMLNS}\">{}</Delete>", identifier(&batched)),
        )
        .await;

        if *carried_out {
            assert_eq!(
                answered.status, 204,
                "case {case:?}/DeleteObject: the delete must be carried out, got {} with body \
                 {:?}",
                answered.status,
                text(&answered)
            );
            assert_eq!(
                batch.status, 200,
                "case {case:?}/DeleteObjects: the batch must be carried out, got {} with body \
                 {:?}",
                batch.status,
                text(&batch)
            );
            for key in [&single, &batched] {
                let after = get_object(&router, name, key, "", &[]).await;
                assert_eq!(
                    after.status, 404,
                    "case {case:?}: {key:?} must be gone, got {}",
                    after.status
                );
            }
            continue;
        }

        for (operation, refused) in [("DeleteObject", &answered), ("DeleteObjects", &batch)] {
            assert_eq!(
                refused.status, 400,
                "case {case:?}/{operation}: expected HTTP 400, got {} with body {:?}",
                refused.status,
                text(refused)
            );
            assert_eq!(
                refused.error_code(),
                INVALID_ARGUMENT_CODE,
                "case {case:?}/{operation}: expected the code {INVALID_ARGUMENT_CODE}, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                BYPASS_WITHOUT_LOCK_MESSAGE,
                "case {case:?}/{operation}: expected the published sentence, got {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("ArgumentName").as_deref(),
                Some(BYPASS_HEADER),
                "case {case:?}/{operation}: the refusal must name the field, got {:?} in body \
                 {:?}",
                refused.element("ArgumentName"),
                text(refused)
            );
        }
        // Nothing was taken away by either refused call.
        for key in [&single, &batched] {
            let after = get_object(&router, name, key, "", &[]).await;
            assert_eq!(
                after.status, 200,
                "case {case:?}: a refused delete must leave {key:?} exactly as it was, got {}",
                after.status
            );
        }
    }
}
