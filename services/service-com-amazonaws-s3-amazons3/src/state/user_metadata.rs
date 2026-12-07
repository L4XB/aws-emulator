// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata a write carries, as the object stores it.
//!
//! "When uploading an object, you can also assign metadata to the object. You provide this
//! optional information as a name-value pair when you send a PUT or POST Object request"
//! (`PutObjectRequest$Metadata`), and the pairs travel as the `x-amz-meta-`-prefixed HEADERS
//! of that request. An HTTP header field value carries US-ASCII text alone, so text outside it
//! is written the way a header field states non-ASCII text — as an RFC 2047 ENCODED WORD,
//! `=?<charset>?<encoding>?<text>?=`, in either of the two encodings that document defines:
//! `Q` (quoted-printable-like) and `B` (base64). Amazon S3 reads such a value as the text it
//! encodes, so the two spellings of one text are one metadata value, and every reader of the
//! object reports that text rather than the spelling it arrived in — as a `Q` word, the
//! spelling S3 writes one in, so a value a write sent as a `Q` word is reported exactly as that
//! write spelled it.
//!
//! The decoding itself is [`mailparse`]'s — the one reading of a header field this tree holds,
//! the same crate the mail services read an RFC 5322 header block with — so the encodings, the
//! charsets and the rule that whitespace between adjacent encoded words is dropped are the
//! codec's own rather than a second copy of them here. A value naming no encoded word at all is
//! stored exactly as it arrived.

use ::std::collections::{BTreeMap, HashMap};

/// The marks around an RFC 2047 encoded word, which is what makes a value one: `=?` opens it
/// and `?=` closes it. A value carrying neither is ordinary header text and is stored as sent,
/// so nothing about an everyday value passes through the codec at all.
const ENCODED_WORD_OPEN: &str = "=?";
/// See [`ENCODED_WORD_OPEN`].
const ENCODED_WORD_CLOSE: &str = "?=";

/// The charset an encoded word this surface WRITES names: the one encoding of every text a
/// stored value can hold, since what is stored is Rust text and so is already UTF-8.
const ENCODED_WORD_CHARSET: &str = "UTF-8";

/// The ENCODING an encoded word this surface writes names — `Q`, the quoted-printable-like one,
/// which is the spelling Amazon S3 writes a word in: a read of an object whose metadata was
/// written as a `Q` word carries that very spelling back, byte for byte, which only a surface
/// that writes `Q` itself can do.
///
/// It states any byte of the text as well as the base64 encoding `B` does — every byte a header
/// field cannot carry as itself is written as `=` and its two hex digits ([`quoted_word`]) —
/// and leaves the bytes that CAN be carried readable.
const ENCODED_WORD_QUOTED: &str = "Q";

/// The character a `Q` encoded word states a SPACE as (RFC 2047, *The "Q" encoding*: the space
/// "may be represented as an underscore").
const QUOTED_SPACE: char = '_';

/// The characters a `Q` encoded word may never carry as themselves, whatever else it does (RFC
/// 2047, same section): the two that would close the word or open an escape, and the one that
/// stands for a space.
const QUOTED_ESCAPED: [char; 3] = ['=', '?', QUOTED_SPACE];

/// A field name to parse one value under. Nothing about the name reaches the stored metadata —
/// the pairs keep the names their headers arrived with — it is only what makes the text a
/// header field the codec can read.
const FIELD_NAME: &str = "x-amz-meta";

/// The prefix the pairs of a write travel under, which the model binds the `Metadata` map of
/// every write with (`smithy_query(query="operation",operation="PutObject")` reports
/// `Metadata: {httpPrefixHeaders: "x-amz-meta-"}`) and whose own binding strips it off the name
/// each pair is stored under.
const METADATA_HEADER_PREFIX: &str = "x-amz-meta-";

/// The user-defined metadata a write STORES, given the pairs its `x-amz-meta-` headers
/// carried: every value read as the text it states ([`decoded_metadata_value`]).
///
/// The names are kept exactly as the request sent them, and the order is the map's own, which
/// is what makes two writes of the same pairs store the same metadata.
///
/// `metadata` is the map the write's own binding deserialized and `parts` is the request AS IT
/// ARRIVED, which is what fills in the pairs that map could not carry. A header field value is
/// a byte string whose characters are ISO-8859-1 ("words of \*TEXT MAY contain characters from
/// character sets other than ISO-8859-1 only when encoded", RFC 2616, *Message Headers*), and
/// the routing copy of a request holds its headers as TEXT, so a pair whose value carries a
/// byte outside US-ASCII — what a client sending metadata it holds as text outside that set
/// puts on the wire — reaches no `Metadata` map at all, and a write reading its pairs from that
/// map alone would store nothing for it. A pair the map DOES carry is the one kept: that is the
/// value this write's own deserialization settled on.
pub fn stored_user_metadata(
    metadata: Option<&HashMap<String, String>>,
    parts: &::http::request::Parts,
) -> BTreeMap<String, String> {
    let mut stored: BTreeMap<String, String> = metadata
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), decoded_metadata_value(value)))
        .collect();
    for (name, value) in parts.headers.iter() {
        let Some(pair) = name.as_str().strip_prefix(METADATA_HEADER_PREFIX) else {
            continue;
        };
        stored
            .entry(pair.to_string())
            .or_insert_with(|| decoded_metadata_value(&field_text(value.as_bytes())));
    }
    stored
}

/// `value`'s bytes as the text its characters spell, by the reading above: each byte states the
/// ISO-8859-1 character with its code point.
fn field_text(value: &[u8]) -> String {
    value.iter().copied().map(char::from).collect()
}

/// The TEXT a metadata value states: the value itself for ordinary header text, and the text
/// an RFC 2047 encoded word encodes for a value written as one — whichever encoding (`Q` or
/// `B`) and charset the word names, so the two spellings of one text are one value.
///
/// A value the codec cannot read is stored exactly as it arrived: a spelling that is not an
/// encoded word states no other text, and a write is not refused for the text it carries. So is
/// a value carrying a LINE BREAK: a header field value cannot hold one, so such a value did not
/// arrive as a header field at all — the browser-form upload takes its pairs from the fields of
/// a `multipart/form-data` document ([`crate::service::post_object`]), whose value may hold any
/// text — and reading it as one would make several fields of it instead of the text it is.
pub fn decoded_metadata_value(value: &str) -> String {
    if !value.contains(ENCODED_WORD_OPEN) || !value.contains(ENCODED_WORD_CLOSE) {
        return value.to_string();
    }
    if value.contains('\r') || value.contains('\n') {
        return value.to_string();
    }
    let field = format!("{FIELD_NAME}: {value}\r\n\r\n");
    let Ok((headers, _body_at)) = ::mailparse::parse_headers(field.as_bytes()) else {
        return value.to_string();
    };
    ::mailparse::MailHeaderMap::get_first_value(headers.as_slice(), FIELD_NAME)
        .unwrap_or_else(|| value.to_string())
}

/// The user-defined metadata a READ of the object REPORTS, given the pairs it stores: every
/// value as a header field states that text ([`reported_metadata_value`]).
///
/// The map every reader's `Metadata` member is filled from, so a read and a head of one object
/// report one metadata.
pub fn reported_user_metadata(metadata: &BTreeMap<String, String>) -> HashMap<String, String> {
    metadata
        .iter()
        .map(|(name, value)| (name.clone(), reported_metadata_value(value)))
        .collect()
}

/// How a header field STATES the text of one metadata value: the text itself while a header
/// field value can carry it, and an RFC 2047 encoded word for text it cannot.
///
/// A header field value carries US-ASCII text alone, so text outside it has to be stated as an
/// encoded word on the way out exactly as it is on the way in — in ONE spelling, whichever of
/// the two encodings the write that stored it used, since what the object holds is the text and
/// not the spelling it arrived in. The spelling is the `Q` encoding over `UTF-8`
/// ([`ENCODED_WORD_CHARSET`]), the one Amazon S3 writes a word in, so a value a write sent AS a
/// `Q` word is reported byte for byte as that write spelled it ([`quoted_word`]).
///
/// What a field can carry as itself is what RFC 9110 admits in a field value: the visible
/// US-ASCII characters, the space and the horizontal tab. Anything else — a byte outside
/// US-ASCII, and a control character no field value may hold at all — is stated by the word.
///
/// ONE word, however long the text: the word-length bound of RFC 2047 is there so a MAIL header
/// can be folded across lines at the whitespace between words, and an HTTP field value may not
/// be folded at all (RFC 9110 deprecates obs-fold, and HTTP/2 cannot express it), so a value
/// split into several words could not be carried. What bounds the text is the metadata ceiling
/// the write is already judged against ([`super::Object::metadata_bytes`]).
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

/// Whether a header field value can carry `byte` as itself: RFC 9110's `field-vchar` (the
/// visible US-ASCII characters), the space and the horizontal tab.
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

    /// The text every spelling below states, outside US-ASCII so a header field has to state
    /// it as an encoded word at all.
    const TEXT: &str = "café";

    /// One text, many spellings: both RFC 2047 encodings of it state the same value, and
    /// ordinary text is stored as sent.
    #[test]
    fn a_metadata_value_is_stored_as_the_text_it_states() {
        let rows = [
            ("the Q encoding", "=?UTF-8?Q?caf=C3=A9?=", TEXT),
            ("the B encoding", "=?UTF-8?B?Y2Fmw6k=?=", TEXT),
            ("a lower-cased charset and encoding", "=?utf-8?q?caf=C3=A9?=", TEXT),
            ("ASCII text in the Q encoding", "=?US-ASCII?Q?plain?=", "plain"),
            ("ordinary text", "a plain value", "a plain value"),
            ("ordinary text carrying a question mark", "why?=", "why?="),
            // A value a header field could not have carried: a line break makes it several
            // fields rather than one, so such a value states nothing but itself.
            (
                "an encoded word beyond a line break",
                "=?UTF-8?Q?caf=C3=A9?=\r\nx-amz-meta-other: added",
                "=?UTF-8?Q?caf=C3=A9?=\r\nx-amz-meta-other: added",
            ),
            ("the empty value", "", ""),
        ];
        for (case, spelling, expected) in rows {
            let stored = decoded_metadata_value(spelling);
            assert_eq!(
                stored, expected,
                "case {case:?}: expected {expected:?}, got {stored:?}"
            );
        }
    }

    /// Every pair of a write is stored under the name it arrived with, with its value read —
    /// including the pair whose value no text copy of the request could carry, which the
    /// request's own headers are what state.
    #[test]
    fn every_pair_of_a_write_is_stored() {
        let mut carried = HashMap::new();
        carried.insert("q-spelling".to_string(), "=?UTF-8?Q?caf=C3=A9?=".to_string());
        carried.insert("b-spelling".to_string(), "=?UTF-8?B?Y2Fmw6k=?=".to_string());
        carried.insert("plain".to_string(), "value".to_string());
        // The write as it ARRIVED: the three pairs above beside one whose value is the
        // ISO-8859-1 bytes of the same text, which is no text and so is in no map.
        let sent = write_parts(&[
            ("x-amz-meta-q-spelling", "=?UTF-8?Q?caf=C3=A9?=".as_bytes()),
            ("x-amz-meta-b-spelling", "=?UTF-8?B?Y2Fmw6k=?=".as_bytes()),
            ("x-amz-meta-plain", b"value"),
            ("x-amz-meta-bytes", b"caf\xe9"),
        ]);
        let stored = stored_user_metadata(Some(&carried), &sent);
        assert_eq!(
            stored.get("q-spelling").map(String::as_str),
            Some(TEXT),
            "the Q spelling states {TEXT:?}, got {stored:?}"
        );
        assert_eq!(
            stored.get("b-spelling").map(String::as_str),
            Some(TEXT),
            "the B spelling states {TEXT:?}, got {stored:?}"
        );
        assert_eq!(
            stored.get("plain").map(String::as_str),
            Some("value"),
            "ordinary text is stored as sent, got {stored:?}"
        );
        assert_eq!(
            stored.get("bytes").map(String::as_str),
            Some(TEXT),
            "a value outside US-ASCII states the text its bytes spell, got {stored:?}"
        );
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

    /// What a read REPORTS states the text the object holds, in a header field's own terms:
    /// text a field value can carry as itself, and anything else as one `Q` encoded word — so
    /// whichever spelling a write arrived in, the pairs a read reports are equal and each
    /// states its text.
    #[test]
    fn a_read_reports_the_text_the_object_holds() {
        let rows = [
            ("ASCII text", "plain value", "plain value"),
            ("ASCII text carrying a tab", "left\tright", "left\tright"),
            ("text outside ASCII", TEXT, "=?UTF-8?Q?caf=C3=A9?="),
            (
                "text outside ASCII carrying a space",
                "café crème",
                "=?UTF-8?Q?caf=C3=A9_cr=C3=A8me?=",
            ),
            (
                "the characters a Q word may not carry as themselves",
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
            // And what a reader reports states the very text the object holds: a value
            // round-trips through the two halves of this surface.
            let round_tripped = decoded_metadata_value(&reported);
            assert_eq!(
                round_tripped, stored,
                "case {case:?}: {reported:?} states {stored:?}, got {round_tripped:?}"
            );
        }
    }
}
