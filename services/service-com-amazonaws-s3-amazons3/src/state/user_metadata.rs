// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata a write carries, as the object stores it.
//!
//! "When uploading an object, you can also assign metadata to the object. You provide this
//! optional information as a name-value pair when you send a PUT or POST Object request"
//! (`PutObjectRequest$Metadata`), and the pairs travel as the `x-amz-meta-`-prefixed HEADERS
//! of that request and of every answer that reports them (`Metadata` is bound
//! `httpPrefixHeaders "x-amz-meta-"` on the writes and on `GetObjectOutput` /
//! `HeadObjectOutput` alike —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`).
//!
//! The VALUE is OPAQUE to Amazon S3. `Metadata` is a `map` of plain strings documented only as
//! "A map of metadata to store with the object in S3", and neither the map, its value shape
//! `MetadataValue` nor the member declares an encoding, a charset or a canonical form — so the
//! service stores the value the header carried and reports it back unchanged. Nothing here
//! reads a value, and nothing here re-spells one: a caller that writes text outside US-ASCII
//! the way a header field value states such text, as an RFC 2047 encoded word
//! (`=?<charset>?<encoding>?<text>?=`, in the `B` or the `Q` encoding), gets its OWN spelling
//! back, and so does a caller whose value is a base64 blob, a digest or a signature over the
//! metadata, or simply a string it compares with what it wrote.
//!
//! What a value is not stored as text-for-text is what a request can STATE: a header field
//! value is a byte string that declares no charset, and the routing copy of a request holds its
//! headers as text (`http::HeaderValue::to_str` admits the visible US-ASCII bytes alone), so a
//! pair carrying a byte outside that set — what a client holding its metadata as ISO-8859-1 or
//! UTF-8 text puts on the wire ("words of \*TEXT MAY contain characters from character sets
//! other than ISO-8859-1 only when encoded", RFC 2616, *Message Headers*) — reaches no
//! deserialized map at all, and is stored as the text its bytes spell, each byte the character
//! with its code point, rather than being dropped. And on the way out, a value carrying a byte
//! a response field value cannot hold is stated as one RFC 2047 encoded word of that text
//! ([`reported_metadata_value`]), which is how a header field states text it cannot carry as
//! itself; every value a field value CAN carry — all of US-ASCII, an encoded word included — is
//! reported exactly as it arrived.

use ::std::collections::{BTreeMap, HashMap};

/// The marks around an RFC 2047 encoded word: `=?` opens it and `?=` closes it. Only the
/// reported spelling of text a field value cannot carry is written with them; nothing here
/// reads them off an arriving value.
const ENCODED_WORD_OPEN: &str = "=?";
/// See [`ENCODED_WORD_OPEN`].
const ENCODED_WORD_CLOSE: &str = "?=";

/// The charset an encoded word this surface WRITES names: the one encoding of every text a
/// stored value can hold, since what is stored is Rust text and so is already UTF-8.
const ENCODED_WORD_CHARSET: &str = "UTF-8";

/// The ENCODING such a word names — `Q`, the quoted-printable-like one. It states any byte of
/// the text as well as the base64 encoding `B` does — every byte a field value cannot carry as
/// itself is written as `=` and its two hex digits ([`quoted_word`]) — and leaves the bytes
/// that CAN be carried readable.
const ENCODED_WORD_QUOTED: &str = "Q";

/// The character a `Q` encoded word states a SPACE as (RFC 2047, *The "Q" encoding*: the space
/// "may be represented as an underscore").
const QUOTED_SPACE: char = '_';

/// The characters a `Q` encoded word may never carry as themselves, whatever else it does (RFC
/// 2047, same section): the two that would close the word or open an escape, and the one that
/// stands for a space.
const QUOTED_ESCAPED: [char; 3] = ['=', '?', QUOTED_SPACE];

/// The prefix the pairs of a write travel under, which the model binds the `Metadata` map of
/// every write with (`smithy_query(query="operation",operation="PutObject")` reports
/// `Metadata: {httpPrefixHeaders: "x-amz-meta-"}`) and whose own binding strips it off the name
/// each pair is stored under.
const METADATA_HEADER_PREFIX: &str = "x-amz-meta-";

/// The user-defined metadata a write STORES, given the pairs its `x-amz-meta-` headers
/// carried: every value exactly as it arrived.
///
/// The names are kept exactly as the request sent them, and the order is the map's own, which
/// is what makes two writes of the same pairs store the same metadata.
///
/// `metadata` is the map the write's own binding deserialized and `parts` is the request AS IT
/// ARRIVED, which is what fills in the pairs that map could not carry: a pair carrying a byte
/// outside the visible US-ASCII a text copy of a header value admits reaches no `Metadata` map
/// at all, and a write reading its pairs from that map alone would store nothing for it, so
/// such a pair is stored as the text its bytes spell ([`field_text`]). A pair the map DOES
/// carry is the one kept: that is the value this write's own deserialization settled on, which
/// is the header's own text.
pub fn stored_user_metadata(
    metadata: Option<&HashMap<String, String>>,
    parts: &::http::request::Parts,
) -> BTreeMap<String, String> {
    let mut stored: BTreeMap<String, String> = metadata
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for (name, value) in parts.headers.iter() {
        let Some(pair) = name.as_str().strip_prefix(METADATA_HEADER_PREFIX) else {
            continue;
        };
        stored
            .entry(pair.to_string())
            .or_insert_with(|| field_text(value.as_bytes()));
    }
    stored
}

/// `value`'s bytes as the text its characters spell, by the reading above: each byte states the
/// ISO-8859-1 character with its code point.
fn field_text(value: &[u8]) -> String {
    value.iter().copied().map(char::from).collect()
}

/// The user-defined metadata a READ of the object REPORTS, given the pairs it stores: every
/// value as the object holds it ([`reported_metadata_value`]).
///
/// The map every reader's `Metadata` member is filled from, so a read and a head of one object
/// report one metadata — and each reports the value the write put on the wire, since that is
/// what the object holds ([`stored_user_metadata`]).
pub fn reported_user_metadata(metadata: &BTreeMap<String, String>) -> HashMap<String, String> {
    metadata
        .iter()
        .map(|(name, value)| (name.clone(), reported_metadata_value(value)))
        .collect()
}

/// One stored metadata value as a read states it: the value ITSELF — the stored metadata of an
/// object is opaque, so what a write sent is what a read carries, byte for byte — unless the
/// value carries a byte a response header field cannot hold at all, in which case it is stated
/// as one RFC 2047 encoded word of that text.
///
/// What a field can carry as itself is what a response field value may be built from here: the
/// visible US-ASCII characters and the horizontal tab. The bytes that need the word are the
/// ones no field value can state — a byte outside US-ASCII, which only a write sending its
/// value as raw bytes can store, and a control character — and a word is how a header field
/// states text it cannot carry as itself. The word is ONE, however long the text: the
/// word-length bound of RFC 2047 is there so a MAIL header can be folded across lines at the
/// whitespace between words, and an HTTP field value may not be folded at all (RFC 9110
/// deprecates obs-fold, and HTTP/2 cannot express it), so a value split into several words
/// could not be carried. What bounds the text is the metadata ceiling the write is already
/// judged against ([`super::Object::metadata_bytes`]).
pub fn reported_metadata_value(value: &str) -> String {
    if value.bytes().all(carried_as_itself) {
        return value.to_string();
    }
    let encoded = quoted_word(value);
    format!(
        "{ENCODED_WORD_OPEN}{ENCODED_WORD_CHARSET}?{ENCODED_WORD_QUOTED}?{encoded}\
         {ENCODED_WORD_CLOSE}"
    )
}

/// Whether a response header field value can carry `byte` as itself: the visible US-ASCII
/// characters, the space and the horizontal tab.
fn carried_as_itself(byte: u8) -> bool {
    matches!(byte, 0x20..=0x7e | b'\t')
}

/// `text` as the encoded part of a `Q` word: a space as `_`, a byte a field value cannot carry
/// as itself or that the word reserves as `=` and its two upper-case hex digits, and every
/// other byte as the character it is (RFC 2047, *The "Q" encoding*).
fn quoted_word(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.as_bytes().iter().copied() {
        match char::from(byte) {
            ' ' => encoded.push(QUOTED_SPACE),
            carried if carried_as_itself(byte) && !QUOTED_ESCAPED.contains(&carried) => {
                encoded.push(carried);
            }
            _ => encoded.push_str(&format!("={byte:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a metadata value is stored as the write sent it and reported as the object holds
    /// it, so what a read states for a pair is the very value that write put on the wire.
    ///
    /// The rows differ along what the rule generalises over: the spelling of a value whose text
    /// is outside US-ASCII (both RFC 2047 encodings of one text, a lower-cased charset and
    /// encoding), a word's own marks in ordinary text, a base64 blob, text carrying a space or
    /// a tab, and the empty value.
    #[test]
    fn a_metadata_value_is_stored_and_reported_as_it_arrived() {
        let rows = [
            ("the Q encoding of text outside US-ASCII", "=?UTF-8?Q?caf=C3=A9?="),
            ("the B encoding of that same text", "=?UTF-8?B?Y2Fmw6k=?="),
            ("a lower-cased charset and encoding", "=?utf-8?q?caf=C3=A9?="),
            ("a word whose text carries a space", "=?UTF-8?Q?caf=C3=A9_au_lait?="),
            ("a B word of text in two scripts", "=?UTF-8?B?Y2Fmw6kg5pel5pys6Kqe?="),
            ("ordinary text", "a plain value"),
            ("ordinary text carrying one of a word's marks", "why?="),
            ("a base64 blob a client compares with what it wrote", "Y2Fmw6k="),
            ("text carrying the characters a Q word reserves", "a=b?c_d e"),
            ("text carrying a tab", "left\tright"),
            ("the empty value", ""),
        ];
        for (case, sent) in rows {
            let stored = stored_user_metadata(
                Some(&HashMap::from([("note".to_string(), sent.to_string())])),
                &write_parts(&[]),
            );
            let held = stored.get("note").map(String::as_str);
            assert_eq!(
                held,
                Some(sent),
                "case {case:?}: expected the object to hold {sent:?}, got {held:?}"
            );
            let reported = reported_user_metadata(&stored);
            let carried = reported.get("note").map(String::as_str);
            assert_eq!(
                carried,
                Some(sent),
                "case {case:?}: expected a read to report {sent:?}, got {carried:?}"
            );
        }
    }

    /// Every pair of a write is stored under the name it arrived with, with its value as sent —
    /// including the pair whose value no text copy of the request could carry, which the
    /// request's own headers are what state.
    #[test]
    fn every_pair_of_a_write_is_stored() {
        let q_word = "=?UTF-8?Q?caf=C3=A9?=";
        let b_word = "=?UTF-8?B?Y2Fmw6k=?=";
        let carried = HashMap::from([
            ("q-spelling".to_string(), q_word.to_string()),
            ("b-spelling".to_string(), b_word.to_string()),
            ("plain".to_string(), "value".to_string()),
        ]);
        // The write as it ARRIVED: the three pairs above beside one whose value carries a byte
        // outside US-ASCII, which no text copy of a header value holds and so is in no map.
        let sent = write_parts(&[
            ("x-amz-meta-q-spelling", q_word.as_bytes()),
            ("x-amz-meta-b-spelling", b_word.as_bytes()),
            ("x-amz-meta-plain", b"value"),
            ("x-amz-meta-bytes", b"caf\xe9"),
        ]);
        let stored = stored_user_metadata(Some(&carried), &sent);
        for (case, name, expected) in [
            ("the Q spelling is kept", "q-spelling", q_word),
            ("the B spelling is kept", "b-spelling", b_word),
            ("ordinary text is stored as sent", "plain", "value"),
            ("bytes outside US-ASCII state the text they spell", "bytes", "café"),
        ] {
            let held = stored.get(name).map(String::as_str);
            assert_eq!(
                held,
                Some(expected),
                "case {case:?}: expected {expected:?} under {name:?}, got {stored:?}"
            );
        }
        let nothing = write_parts(&[]);
        assert!(
            stored_user_metadata(None, &nothing).is_empty(),
            "a write carrying no metadata stores none, got {:?}",
            stored_user_metadata(None, &nothing)
        );
    }

    /// A write whose headers carried `headers`, as it arrived.
    fn write_parts(headers: &[(&str, &[u8])]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("PUT").uri("/bucket/key");
        for (name, value) in headers {
            builder = builder.header(
                *name,
                ::http::HeaderValue::from_bytes(value).expect("the row must state a header"),
            );
        }
        builder
            .body(())
            .expect("the row must state a request")
            .into_parts()
            .0
    }

    /// RULE, over the text a response header field value cannot carry at all: it is stated as
    /// one RFC 2047 `Q` word of that text, so the pair is reported rather than dropped — and
    /// every text a field value CAN carry is reported as itself.
    ///
    /// The rows differ along which bytes the stored text carries: US-ASCII, US-ASCII with a
    /// tab, text outside US-ASCII, such text with a space in it, text carrying the characters
    /// the word reserves, and a control character no field value may hold.
    #[test]
    fn stored_text_a_field_value_cannot_carry_is_reported_as_a_word() {
        let rows = [
            ("US-ASCII text", "plain value", "plain value"),
            ("US-ASCII text carrying a tab", "left\tright", "left\tright"),
            ("an encoded word, which is US-ASCII", "=?UTF-8?B?Y2Fmw6k=?=", "=?UTF-8?B?Y2Fmw6k=?="),
            ("text outside US-ASCII", "café", "=?UTF-8?Q?caf=C3=A9?="),
            (
                "text outside US-ASCII carrying a space",
                "café crème",
                "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
            ),
            (
                "text outside US-ASCII carrying the characters a Q word reserves",
                "a=b?c_d é",
                "=?UTF-8?Q?a=3Db=3Fc=5Fd_=C3=A9?=",
            ),
            (
                "a control character no field value can carry",
                "left\nright é",
                "=?UTF-8?Q?left=0Aright_=C3=A9?=",
            ),
            ("the empty value", "", ""),
        ];
        for (case, stored, expected) in rows {
            let reported = reported_metadata_value(stored);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            // And what a read reports is always a value a response header field can carry,
            // whatever the object holds.
            assert!(
                reported.bytes().all(carried_as_itself),
                "case {case:?}: {reported:?} carries a byte no field value can hold"
            );
        }
    }
}
