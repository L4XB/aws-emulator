// SPDX-License-Identifier: CC0-1.0

//! The VALUE a read carries for a stored user-metadata pair whose bytes no TEXT copy of a
//! request could hold.
//!
//! An object's user metadata travels as the `x-amz-meta-`-prefixed HEADERS of the write and of
//! every answer that reports them (`PutObjectRequest$Metadata`, `GetObjectOutput$Metadata` and
//! `HeadObjectOutput$Metadata`, each bound `httpPrefixHeaders "x-amz-meta-"` —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`), and the model
//! puts no constraint on any of them: the value a read carries IS the value the object holds,
//! byte for byte ([`super::object_user_metadata_opaque_values`] pins that identity over the
//! value forms a request states as text).
//!
//! RULE: what a value is NOT carried as itself for is what a header field value can hold. A
//! field value is a byte string that declares no charset — "words of \*TEXT MAY contain
//! characters from character sets other than ISO-8859-1 only when encoded" (RFC 2616, *Message
//! Headers*) — and only its visible US-ASCII bytes reach a deserialized `Metadata` map at all,
//! so a pair carrying a byte outside that set is stored as the text its bytes spell, each byte
//! the character with its code point, rather than being dropped; and a stored text a RESPONSE
//! field value cannot carry is stated as one RFC 2047 encoded word of that text, which is how a
//! header field states text it cannot carry as itself. Every value a field value CAN carry —
//! all of US-ASCII, an encoded word included — comes back exactly as sent.
//!
//! Why it matters: a client whose metadata is not plain ASCII must read back what it wrote. A
//! value the service drops leaves the object without the pair at all, and a read carrying a
//! value a field cannot hold is no response a client can parse.
//!
//! Every assertion drives a real SIGNED request at an emulator, so what is pinned is the wire
//! behaviour over the bytes the write really put on the wire.

use super::object_user_metadata_opaque_values::NOTE_HEADER;
use super::signed_request_bytes_as_sent::{emulator_holding, send, Reading, Signed};

/// RULE: a pair carrying a byte outside the visible US-ASCII a text copy of a header value
/// admits is stored as the text its bytes spell and reported as an encoded word of that text,
/// and a pair a field value can carry comes back as sent.
///
/// The rows differ along what the value's bytes carry: the ISO-8859-1 spelling of text with a
/// space in it, bytes that spell no text in any other encoding, US-ASCII text, US-ASCII text
/// with an interior tab, and an encoded word in US-ASCII.
#[tokio::test]
async fn a_pair_whose_bytes_are_not_us_ascii_is_reported_as_a_word_of_the_text_they_spell() {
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
            "US-ASCII bytes, which come back as themselves",
            b"plain note".to_vec(),
            "plain note",
        ),
        (
            "US-ASCII bytes carrying an interior tab",
            b"left\tright".to_vec(),
            "left\tright",
        ),
        (
            "an encoded word in US-ASCII, whose own spelling comes back",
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
            let got = read.header(NOTE_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(*expected),
                "case {case:?}: {reader} must carry {expected:?} for {NOTE_HEADER}, got {got:?}"
            );
        }
    }
}
