// SPDX-License-Identifier: CC0-1.0

//! The SPELLING a read carries a stored user-metadata value in.
//!
//! An object's user metadata travels as the `x-amz-meta-`-prefixed HEADERS of the write and of
//! every answer that reports them (`PutObjectRequest$Metadata`, `GetObjectOutput$Metadata` and
//! `HeadObjectOutput$Metadata`, each bound `httpPrefixHeaders "x-amz-meta-"` —
//! `smithy_query(query="operation",operation="GetObject,HeadObject")`), and the model puts no
//! constraint on either member: the value a read carries IS the value the object holds.
//!
//! RULE: a read states a stored metadata value the way an HTTP header field value states that
//! text — as itself for text a field value can carry (the visible US-ASCII characters, the
//! space and the horizontal tab), and otherwise as ONE RFC 2047 encoded word in the `Q`
//! encoding over `UTF-8`, which is the spelling Amazon S3 writes a word in. So a write that
//! sent its value AS a `Q` word reads back byte for byte as it was sent, every spelling of one
//! text reads back as that one spelling, and no read carries a value a field cannot hold.
//!
//! Why it matters: a client that stores application state in `x-amz-meta-*` compares what it
//! reads with what it wrote. A read that re-spells the value in the other encoding — the same
//! text, a different value — breaks that comparison for every non-ASCII value, and the client
//! cannot tell a re-spelling from a changed object.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the exact bytes of the header each reader carries.

use base64::Engine;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_user_metadata_encoded_words::stated_text;
use super::signed_request_bytes_as_sent::{emulator_holding, send, Reading, Signed};
use smithy_server_runtime::MultiServiceRouter;

/// The prefix the pairs travel under, which the model binds the `Metadata` map with.
const METADATA_PREFIX: &str = "x-amz-meta-";

/// The one pair the byte-valued rows below carry, named the way a client names one.
const NOTE_HEADER: &str = "x-amz-meta-note";

/// `HEAD /<bucket>/<key>` — `HeadObject`, the reader that carries the pairs and no body.
async fn head_object(router: &MultiServiceRouter, bucket: &str, key: &str) -> Answer {
    send_bytes(router, "HEAD", &format!("/{bucket}/{key}"), &[], b"").await
}

/// `text` spelled as an RFC 2047 `B` encoded word over UTF-8 — the OTHER spelling of a text,
/// written by the base64 codec rather than by hand so a row states the text it means.
fn b_word(text: &str) -> String {
    format!(
        "=?UTF-8?B?{}?=",
        base64::engine::general_purpose::STANDARD.encode(text)
    )
}

/// One row of the table: the case, the name the pair travels under, the value the write sends,
/// and the exact value every read must carry for it.
type Row = (&'static str, &'static str, String, &'static str);

/// RULE: the value a read carries for a stored metadata entry is what a header field states
/// that text as — itself when a field value can carry it, and one `Q` encoded word over UTF-8
/// otherwise.
///
/// The rows differ along what the rule generalises over: the spelling the write arrived in (a
/// `Q` word, a `B` word, a lower-cased charset and encoding, no word at all), whether the text
/// it states is outside US-ASCII, which bytes of that text the `Q` encoding has to escape (an
/// accented character, a space, and the `=`, `?` and `_` the word reserves), and the kinds of
/// byte ordinary text carries (an interior tab, a stray `?=`).
#[tokio::test]
async fn a_read_carries_the_spelling_a_header_field_states_the_stored_text_in() {
    let router = router();
    let bucket_name = "metadata-reported-spelling";
    bucket(&router, bucket_name).await;

    let rows: Vec<Row> = vec![
        (
            "a Q word of text outside US-ASCII carrying a space",
            "q-spelling",
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=".to_string(),
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
        ),
        (
            "the B word of that very text",
            "b-spelling",
            b_word("café crème"),
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
        ),
        (
            "a lower-cased charset and encoding",
            "lower-cased",
            "=?utf-8?q?caf=C3=A9?=".to_string(),
            "=?UTF-8?Q?caf=C3=A9?=",
        ),
        (
            "text carrying the very characters a Q word may not state as themselves",
            "escaped",
            b_word("a=b?c_d é"),
            "=?UTF-8?Q?a=3Db=3Fc=5Fd_=C3=A9?=",
        ),
        (
            "a Q word whose text is US-ASCII, which a field carries as itself",
            "ascii-word",
            "=?UTF-8?Q?plain_note?=".to_string(),
            "plain note",
        ),
        (
            "ordinary header text",
            "ordinary",
            "a plain value".to_string(),
            "a plain value",
        ),
        (
            "ordinary text carrying an interior tab",
            "tabbed",
            "left\tright".to_string(),
            "left\tright",
        ),
        (
            "ordinary text carrying one of the word's marks without being one",
            "nearly",
            "why?=".to_string(),
            "why?=",
        ),
    ];

    for (case, name, sent, _) in &rows {
        let header = format!("{METADATA_PREFIX}{name}");
        let written = put_object(
            &router,
            bucket_name,
            &format!("objects/{name}"),
            b"bytes",
            &[(header.as_str(), sent.as_str())],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    for (case, name, _, expected) in &rows {
        let header = format!("{METADATA_PREFIX}{name}");
        let key = format!("objects/{name}");
        for (reader, read) in [
            (
                "GetObject",
                get_object(&router, bucket_name, &key, "", &[]).await,
            ),
            ("HeadObject", head_object(&router, bucket_name, &key).await),
        ] {
            assert_eq!(
                read.status, 200,
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            let carried = read.header(&header);
            assert_eq!(
                carried.as_deref(),
                Some(*expected),
                "case {case:?}: {reader} must carry {expected:?} for {header}, got {carried:?}"
            );
            // And the spelling it carries states the very text the write meant, so a client
            // reading the value recovers that text whichever spelling it sent.
            let stated = stated_text(expected);
            let round_tripped = stated_text(&carried.unwrap_or_default());
            assert_eq!(
                round_tripped, stated,
                "case {case:?}: {reader} carried a value stating {round_tripped:?}, expected \
                 {stated:?}"
            );
        }
    }
}

/// RULE, over the pairs no TEXT copy of a request can carry: a value whose bytes are not
/// US-ASCII is stored as the text those bytes spell and reported as one `Q` word of that text,
/// so a client whose metadata is not plain ASCII reads back what it wrote rather than nothing.
///
/// The rows differ along what the value's bytes carry: the ISO-8859-1 spelling of text with a
/// space in it, bytes that spell no text in any other encoding, US-ASCII text, US-ASCII text
/// with an interior tab, and an RFC 2047 word spelled in US-ASCII.
#[tokio::test]
async fn a_pair_whose_value_is_not_us_ascii_is_stored_and_reported_as_a_word() {
    let bucket_name = "metadata-bytes-as-sent";
    let emulator = emulator_holding(bucket_name).await;

    // (case, the bytes the header carries on the wire, the value every read must report).
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "the ISO-8859-1 bytes of text carrying a space",
            b"caf\xe9 cr\xe8me".to_vec(),
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
        ),
        (
            "bytes that spell no text in any other encoding",
            b"\xff\xfe".to_vec(),
            "=?UTF-8?Q?=C3=BF=C3=BE?=",
        ),
        (
            "US-ASCII bytes, which a field carries as themselves",
            b"plain note".to_vec(),
            "plain note",
        ),
        (
            "US-ASCII bytes carrying an interior tab",
            b"left\tright".to_vec(),
            "left\tright",
        ),
        (
            "an RFC 2047 word, whose own spelling comes back",
            b"=?UTF-8?Q?caf=C3=A9?=".to_vec(),
            "=?UTF-8?Q?caf=C3=A9?=",
        ),
    ];

    for (index, (case, sent, expected)) in rows.iter().enumerate() {
        let path = format!("/{bucket_name}/bytes-{index}.txt");
        let written = send(
            &emulator,
            &Signed {
                method: "PUT",
                path: &path,
                query: "",
                signs: &[(NOTE_HEADER, sent.clone())],
                body: b"the written bytes",
                declares: None,
                reading: Reading::Canonical,
            },
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        for reader in ["GET", "HEAD"] {
            let read = send(
                &emulator,
                &Signed {
                    method: reader,
                    path: &path,
                    query: "",
                    signs: &[],
                    body: b"",
                    declares: None,
                    reading: Reading::Canonical,
                },
            )
            .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            let carried = read.header(NOTE_HEADER);
            assert_eq!(
                carried.as_deref(),
                Some(*expected),
                "case {case:?}: {reader} must carry {expected:?} for {NOTE_HEADER}, got \
                 {carried:?}"
            );
        }
    }
}

/// RULE, over the COUNT of entries: every pair the write carried is reported, each in the
/// spelling that pair's own text states, so an object's whole metadata survives one write.
#[tokio::test]
async fn every_pair_of_one_write_is_reported_in_its_own_spelling() {
    let router = router();
    let bucket_name = "metadata-reported-pairs";
    bucket(&router, bucket_name).await;

    // (the name the pair travels under, the value sent, the value every read must carry).
    let pairs: Vec<(&str, String, &str)> = vec![
        (
            "note",
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=".to_string(),
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
        ),
        ("owner", "alice".to_string(), "alice"),
        ("label", b_word("naïve"), "=?UTF-8?Q?na=C3=AFve?="),
    ];

    for count in 1..=pairs.len() {
        let carried: Vec<(String, &str)> = pairs
            .iter()
            .take(count)
            .map(|(name, sent, _)| (format!("{METADATA_PREFIX}{name}"), sent.as_str()))
            .collect();
        let headers: Vec<(&str, &str)> = carried
            .iter()
            .map(|(header, sent)| (header.as_str(), *sent))
            .collect();
        let key = format!("objects/{count}-pairs.txt");
        let written = put_object(&router, bucket_name, &key, b"bytes", &headers).await;
        assert_eq!(
            written.status, 200,
            "case \"{count} pairs\": the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        for (reader, read) in [
            (
                "GetObject",
                get_object(&router, bucket_name, &key, "", &[]).await,
            ),
            ("HeadObject", head_object(&router, bucket_name, &key).await),
        ] {
            assert_eq!(
                read.status, 200,
                "case \"{count} pairs\": {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            for (index, (name, _, expected)) in pairs.iter().enumerate() {
                let header = format!("{METADATA_PREFIX}{name}");
                let got = read.header(&header);
                let wanted = (index < count).then_some(*expected);
                assert_eq!(
                    got.as_deref(),
                    wanted,
                    "case \"{count} pairs\": {reader} must carry {wanted:?} for {header}, got \
                     {got:?}"
                );
            }
        }
    }
}
