// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata an object holds is OPAQUE: a read reports the value the write
//! put on the wire, byte for byte.
//!
//! An object's user metadata travels as the `x-amz-meta-`-prefixed HEADERS of the write and of
//! every answer that reports them (`PutObjectRequest$Metadata`, `GetObjectOutput$Metadata` and
//! `HeadObjectOutput$Metadata`, each bound `httpPrefixHeaders "x-amz-meta-"` —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`).
//!
//! RULE: `Metadata` is a map of plain strings documented only as "A map of metadata to store
//! with the object in S3", and neither the map, its value shape `MetadataValue` nor the member
//! declares an encoding, a charset or a canonical form — so Amazon S3 stores the value a
//! write's header carried and every read reports that value unchanged. A caller that spells
//! text outside US-ASCII the way a header field value states it, as an RFC 2047 encoded word
//! (`=?<charset>?<encoding>?<text>?=` in the `B` or the `Q` encoding), reads its OWN spelling
//! back; so does a caller whose value is a base64 blob, a digest over its metadata, or a string
//! it simply compares with what it wrote. The service neither reads such a value nor re-spells
//! it.
//!
//! Why it matters: a client that round-trips a metadata value through its own encoder — a
//! strict `=?UTF-8?B?…?=` reader, a signature computed over the header value, an equality
//! check against what it wrote — cannot read its own metadata back if what it gets is a
//! re-spelling of the text rather than the bytes it sent.
//!
//! The same rule over the OTHER writes that carry these pairs is pinned beside this suite
//! ([`super::object_user_metadata_encoded_words`]). Its one boundary — a stored value no
//! response header field can carry as itself, which only a write sending raw bytes can store —
//! is pinned by [`super::object_user_metadata_reported_spelling`]; every value a request
//! states as text, which is every row here, comes back byte for byte.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the exact bytes of the header each reader carries.

use base64::Engine;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The prefix the pairs travel under, which the model binds the `Metadata` map with.
pub(crate) const METADATA_PREFIX: &str = "x-amz-meta-";

/// The pair whose value every row below varies.
pub(crate) const NOTE_HEADER: &str = "x-amz-meta-note";

/// The ASCII-only companion pair every write of the first table also carries, so what is
/// pinned is a whole metadata map rather than one entry: an ordinary value no row touches.
const COMPANION_HEADER: &str = "x-amz-meta-owner";

/// See [`COMPANION_HEADER`].
pub(crate) const COMPANION_VALUE: &str = "team-storage";

/// The text whose spellings the tables here and in the suites beside them carry: outside
/// US-ASCII in two scripts, so a header field value cannot state it as itself at all and a
/// client has to encode it.
pub(crate) const TEXT: &str = "café crème 日本語";

/// `HEAD /<bucket>/<key>` — `HeadObject`, the other reader of the same pairs.
///
/// `pub(crate)`, like [`b_word`] and [`carried`] below it: the two suites beside this one read
/// the same pairs back through the same reader rather than standing up a second copy of it.
pub(crate) async fn head_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> Answer {
    send_bytes(router, "HEAD", &format!("/{bucket}/{key}"), &[], b"").await
}

/// `text` spelled as an RFC 2047 `B` encoded word over UTF-8 — written by the base64 codec a
/// client encodes with, so a row states the text it means rather than a pasted string.
pub(crate) fn b_word(text: &str) -> String {
    format!(
        "=?UTF-8?B?{}?=",
        base64::engine::general_purpose::STANDARD.encode(text)
    )
}

/// The bytes a read carried for the header `name`, which is what the rule is about: the header
/// as bytes rather than as text, so a value that was re-spelled cannot pass.
pub(crate) fn carried(answer: &Answer, name: &str) -> Option<Vec<u8>> {
    answer
        .headers
        .get(name)
        .map(|value| value.as_bytes().to_vec())
}

/// RULE: a read reports the metadata value the write sent, byte for byte.
///
/// The rows differ along what the rule generalises over: the ENCODING a value outside US-ASCII
/// is spelled in (`B` and `Q` words of the same text), the case the word's charset and encoding
/// are written in, a word whose own text is US-ASCII, ordinary header text, text carrying the
/// characters a `Q` word reserves (`=`, `?`, `_`) and a space, a base64 blob that is no word at
/// all, text carrying a tab, a value that merely ends in a word's closing mark, and the empty
/// value.
#[tokio::test]
async fn a_read_reports_the_metadata_value_the_write_sent() {
    let router = router();
    let bucket_name = "metadata-opaque-values";
    bucket(&router, bucket_name).await;

    // (case, the value the write sends for `x-amz-meta-note`).
    let rows: Vec<(&str, String)> = vec![
        ("the B encoded word of text outside US-ASCII", b_word(TEXT)),
        (
            "the Q encoded word of that same text",
            "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me_=E6=97=A5=E6=9C=AC=E8=AA=9E?=".to_string(),
        ),
        (
            "a lower-cased charset and encoding",
            "=?utf-8?q?caf=C3=A9?=".to_string(),
        ),
        ("a B word whose own text is US-ASCII", b_word("plain note")),
        ("ordinary header text", "a plain value".to_string()),
        (
            "text carrying the characters a Q word reserves",
            "a=b?c_d e".to_string(),
        ),
        (
            "a base64 blob that is no encoded word",
            base64::engine::general_purpose::STANDARD.encode(TEXT),
        ),
        ("text carrying a tab", "left\tright".to_string()),
        (
            "text that merely ends in a word's closing mark",
            "why?=".to_string(),
        ),
        ("the empty value", String::new()),
    ];

    for (index, (case, sent)) in rows.iter().enumerate() {
        let key = format!("objects/{index}.txt");
        let written = put_object(
            &router,
            bucket_name,
            &key,
            b"payload",
            &[
                (NOTE_HEADER, sent.as_str()),
                (COMPANION_HEADER, COMPANION_VALUE),
            ],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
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
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            let got = carried(&read, NOTE_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(sent.as_bytes()),
                "case {case:?}: {reader} must carry {sent:?} for {NOTE_HEADER} byte for byte, \
                 got {:?}",
                got.as_deref().map(String::from_utf8_lossy)
            );
            let companion = carried(&read, COMPANION_HEADER);
            assert_eq!(
                companion.as_deref(),
                Some(COMPANION_VALUE.as_bytes()),
                "case {case:?}: {reader} must carry the companion pair unchanged, got {:?}",
                companion.as_deref().map(String::from_utf8_lossy)
            );
        }
    }

    // And the two spellings of one text stay TWO values, since neither is read as the other:
    // each object keeps what its own write sent.
    let (b_key, q_key) = ("objects/0.txt", "objects/1.txt");
    let b_read = get_object(&router, bucket_name, b_key, "", &[]).await;
    let q_read = get_object(&router, bucket_name, q_key, "", &[]).await;
    let (b_value, q_value) = (carried(&b_read, NOTE_HEADER), carried(&q_read, NOTE_HEADER));
    assert_ne!(
        b_value, q_value,
        "case \"one text in two spellings\": each object must keep the spelling its own write \
         sent, got {b_value:?} for both"
    );
}

/// RULE, over the COUNT of pairs one write carries: every pair is stored under its own name
/// with its own value, so a whole metadata map survives one write unchanged.
#[tokio::test]
async fn every_pair_of_one_write_is_reported_as_it_was_sent() {
    let router = router();
    let bucket_name = "metadata-opaque-pairs";
    bucket(&router, bucket_name).await;

    // (the name the pair travels under, the value sent for it).
    let pairs: Vec<(&str, String)> = vec![
        ("note", b_word(TEXT)),
        ("owner", COMPANION_VALUE.to_string()),
        ("label", "=?UTF-8?Q?na=C3=AFve?=".to_string()),
    ];

    for count in 1..=pairs.len() {
        let named: Vec<(String, &str)> = pairs
            .iter()
            .take(count)
            .map(|(name, sent)| (format!("{METADATA_PREFIX}{name}"), sent.as_str()))
            .collect();
        let headers: Vec<(&str, &str)> = named
            .iter()
            .map(|(header, sent)| (header.as_str(), *sent))
            .collect();
        let key = format!("objects/{count}-pairs.txt");
        let written = put_object(&router, bucket_name, &key, b"payload", &headers).await;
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
            for (index, (name, sent)) in pairs.iter().enumerate() {
                let header = format!("{METADATA_PREFIX}{name}");
                let got = carried(&read, &header);
                let wanted = (index < count).then(|| sent.as_bytes().to_vec());
                assert_eq!(
                    got, wanted,
                    "case \"{count} pairs\": {reader} must carry {:?} for {header}, got {:?}",
                    wanted.as_deref().map(String::from_utf8_lossy),
                    got.as_deref().map(String::from_utf8_lossy)
                );
            }
        }
    }
}
