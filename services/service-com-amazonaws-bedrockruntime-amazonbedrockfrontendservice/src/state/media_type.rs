// SPDX-License-Identifier: CC0-1.0

//! What the bytes of a submitted media block ARE, against what the request
//! DECLARED them to be.
//!
//! # The rule this module implements
//!
//! A content block that carries media declares the format those bytes are in —
//! an image block's `format`, a document block's `format`, an Anthropic-style
//! source's `media_type` — and the
//! model reads the bytes themselves, so the declaration has to agree with them.//! Where it does not, Amazon Bedrock refuses the invocation rather than answering
//! about a picture it never decoded, naming both types it compared
//! ([`mismatch_message`]): the MIME type sniffed from the supplied bytes and the
//! one the declared format implies ([`declared_mime`]).
//!
//! The comparison is [`agrees`]: the sniffed type is the declared one, or both are
//! text types — a text-based format publishes no signature, so text bytes are of
//! every text type alike and of no binary one.
//!
//! The type of the bytes is read from the bytes' own leading signature by the
//! `infer` crate, which matches each format's published magic number rather than
//! guessing from a name; bytes that announce no binary format at all and read as
//! text are text ([`TEXT_MIME`]), and bytes that are neither are reported as
//! unnamed binary. Nothing here is derived from the request's words.
//!
//! WHERE IT IS REPORTED is the reporting surface's decision, not this module's: a
//! unary invoke answers the modelled `ValidationException`, and a streaming one —
//! whose response has already begun — ends its event stream with the
//! `validationException` member of its own output union, which is how a model-side
//! failure reaches a client that is already reading frames.
//!
//! The work is bounded: at most [`MAX_MEDIA_BLOCKS`] blocks of one request are
//! read, at most [`SNIFFED_BASE64_CHARACTERS`] characters of each base64 payload
//! are decoded and [`SNIFFED_BYTES`] of each decoded one are sniffed — a format's
//! signature is in its first bytes, so nothing is gained by reading more of a
//! caller-sized payload — and the walk that finds them is
//! bounded in depth by [`super::MAX_DOCUMENT_DEPTH`], as every other walk over a
//! caller-supplied document of this service is.

use base64::Engine as _;

/// The MIME type bytes that carry no binary signature and read as text are.
pub const TEXT_MIME: &str = "text/plain";

/// The MIME type of bytes that announce no format and do not read as text.
pub const BINARY_MIME: &str = ::service_common::web_media_type::GENERIC_MEDIA_TYPE;

/// The most media blocks of one request body this plane reads.
///
/// The EMULATOR's bound on the work one request can be made to do: every block is
/// sniffed once, so the cost of the stage is fixed here rather than by how many
/// blocks a caller sends.
pub const MAX_MEDIA_BLOCKS: usize = 64;

/// The most base64 characters of one payload that are decoded to sniff it.
///
/// A format announces itself in its leading bytes, so the prefix decides the type;
/// the rest of a caller-sized payload is never decoded.
pub const SNIFFED_BASE64_CHARACTERS: usize = 4096;

/// The media kind whose declared format IS the MIME subtype of its bytes: an image
/// block.
///
/// The modelled `ImageBlock` of this service's own content block — whose native
/// counterpart the Converse-shaped invoke bodies carry under the same member name
/// — declares its format as one of `ImageFormat`'s values
/// (`smithy_query(query="shape",shape="ImageFormat")`, which
/// `crate::ops::types::IMAGE_FORMAT_VALUES` carries), and each of those is the
/// registered subtype of the `image` type: `png` under an image block is
/// `image/png`.
const IMAGE_BLOCK_MEMBER: &str = "image";

/// The media kind whose declared format NAMES a media type rather than spelling
/// one: a document block.
///
/// The modelled `DocumentBlock` declares its format as one of `DocumentFormat`'s
/// values (`smithy_query(query="shape",shape="DocumentFormat")`, which
/// `crate::ops::types::DOCUMENT_FORMAT_VALUES` carries), and each of those is a
/// file-name extension whose registered media type is spelled differently from the
/// extension itself — so the type a document declares is read off
/// [`DOCUMENT_FORMAT_MEDIA_TYPES`] rather than composed from the format's letters.
const DOCUMENT_BLOCK_MEMBER: &str = "document";

/// The media type each `DocumentFormat` value names.
///
/// The format member is "the format of a document, or its extension"
/// (`smithy_query(query="doc",shape="DocumentBlock",member="format")`), so each
/// value is an extension and the type it names is that extension's REGISTERED
/// media type: the IANA registrations for the portable document, comma-separated
/// values, HTML, plain text and Markdown types, and Microsoft's registered types
/// for the two Office generations. The MEMBERSHIP is the model's — this table
/// carries exactly `DOCUMENT_FORMAT_VALUES`, which the test below pins — so a
/// value the model adds cannot go unnoticed.
const DOCUMENT_FORMAT_MEDIA_TYPES: [(&str, &str); 9] = [
    ("csv", "text/csv"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("html", "text/html"),
    ("md", "text/markdown"),
    ("pdf", "application/pdf"),
    ("txt", TEXT_MIME),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
];

/// The MIME type a media block of `kind` declaring `format` says its bytes are in,
/// or `None` for a block of another kind or a format that kind's own modelled enum
/// does not declare.
#[must_use]
pub fn declared_mime(kind: &str, format: &str) -> Option<String> {
    let format = format.to_ascii_lowercase();
    match kind {
        IMAGE_BLOCK_MEMBER
            if crate::ops::types::IMAGE_FORMAT_VALUES.contains(&format.as_str()) =>
        {
            Some(format!("{IMAGE_BLOCK_MEMBER}/{format}"))
        }
        DOCUMENT_BLOCK_MEMBER => DOCUMENT_FORMAT_MEDIA_TYPES
            .iter()
            .find(|(declared, _)| *declared == format)
            .map(|(_, mime)| (*mime).to_string()),
        _ => None,
    }
}

/// Whether bytes read as `detected` ARE of the type a block declared.
///
/// The two types are the same type, or both are text types: a sniffer reads a
/// payload's own leading signature, and a text-based format publishes none — every
/// one of them is bytes that read as text — so text bytes are of each text type
/// this service names and of no binary one. A format that publishes a signature has
/// to announce it.
#[must_use]
pub fn agrees(detected: &str, declared: &str) -> bool {
    detected.eq_ignore_ascii_case(declared) || (is_text(detected) && is_text(declared))
}

/// Whether `mime` is a type of the `text` top-level type.
///
/// Read over BYTES: the value may be the `media_type` a caller's own body named,
/// so it is not this module's ASCII constants — a byte-range slice of such a value
/// is a panic waiting for the first multi-byte character.
fn is_text(mime: &str) -> bool {
    mime.len() > TEXT_TYPE_PREFIX.len()
        && mime
            .as_bytes()
            .get(..TEXT_TYPE_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(TEXT_TYPE_PREFIX.as_bytes()))
}

/// The top-level type every text media type is registered under.
const TEXT_TYPE_PREFIX: &str = "text/";

/// The MIME type `bytes` announce in their own leading bytes.
///
/// Read with the `infer` crate, which matches each format's published signature.
/// Bytes carrying no such signature are text where they read as text and unnamed
/// binary otherwise, so every payload is reported as some type and none is
/// reported as a format it is not.
#[must_use]
pub fn detected_mime(bytes: &[u8]) -> String {
    if let Some(kind) = ::infer::get(bytes) {
        return kind.mime_type().to_string();
    }
    if reads_as_text(bytes) {
        return TEXT_MIME.to_string();
    }
    BINARY_MIME.to_string()
}

/// Whether `bytes` read as text: printable characters and ordinary whitespace, and
/// nothing else.
///
/// Decided over the prefix that was decoded, so it is the same question for a long
/// payload as for a short one. Empty bytes announce nothing and are not text.
fn reads_as_text(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && ::std::str::from_utf8(bytes).is_ok_and(|text| {
            text.chars()
                .all(|c| !c.is_control() || c == '\n' || c == '\r' || c == '\t')
        })
}

/// The sentence Amazon Bedrock refuses a media block whose bytes are not of the
/// type it declared with.
///
/// Fixed text — `The detected file MIME type `, ` does not match the expected type
/// ` and the closing `. Reformat your input and try again.` — around the two types
/// it compared: the one sniffed from the supplied bytes and the one the declared
/// format implies.
#[must_use]
pub fn mismatch_message(detected: &str, declared: &str) -> String {
    format!(
        "The detected file MIME type {detected} does not match the expected type {declared}. \
         Reformat your input and try again."
    )
}

/// The refusal `body` earns for the first media block whose bytes are not of the
/// type the block declared, or `None` when every block it carries agrees with its
/// own declaration.
///
/// `body` is the invoked provider's own request object, which is where a native
/// invocation carries its media. Both spellings the families publish are read: a
/// Converse-shaped block naming its media kind and `format` with the bytes under
/// `source.bytes`, and an Anthropic-style source naming a `media_type` with the
/// bytes under `data`. A block whose payload is not base64 at all, or that
/// declares no format, declares nothing to disagree with and is passed over —
/// what a body must CARRY is the request schema's question
/// ([`super::body_schema`]).
#[must_use]
pub fn violation(body: &serde_json::Value) -> Option<String> {
    let mut read = 0usize;
    declared_media(body, 0, &mut read)
        .into_iter()
        .find_map(|(declared, bytes)| {
            let detected = detected_mime(&bytes);
            (!agrees(&detected, &declared)).then(|| mismatch_message(&detected, &declared))
        })
}

/// Every media block `value` carries, as (the MIME type it declared, the prefix of
/// its decoded bytes), walking at most [`MAX_MEDIA_BLOCKS`] of them and no deeper
/// than [`super::MAX_DOCUMENT_DEPTH`].
fn declared_media(
    value: &serde_json::Value,
    depth: usize,
    read: &mut usize,
) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    if depth > super::MAX_DOCUMENT_DEPTH {
        return found;
    }
    match value {
        serde_json::Value::Object(members) => {
            for (name, member) in members {
                if *read >= MAX_MEDIA_BLOCKS {
                    break;
                }
                // A Converse-shaped media block: the member names the kind, and
                // the block itself declares the format and carries the bytes.
                if let Some(declared) = member
                    .get("format")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|format| declared_mime(name, format))
                {
                    if let Some(bytes) = sniffable_payload(member.pointer("/source/bytes")) {
                        *read += 1;
                        found.push((declared, bytes));
                        continue;
                    }
                }
                found.extend(declared_media(member, depth + 1, read));
            }
            // An Anthropic-style source, which names the media type itself.
            if let (Some(declared), Some(bytes)) = (
                members.get("media_type").and_then(serde_json::Value::as_str),
                sniffable_payload(members.get("data")),
            ) {
                if *read < MAX_MEDIA_BLOCKS {
                    *read += 1;
                    found.push((declared.to_ascii_lowercase(), bytes));
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                if *read >= MAX_MEDIA_BLOCKS {
                    break;
                }
                found.extend(declared_media(item, depth + 1, read));
            }
        }
        _ => {}
    }
    found
}

/// The prefix of the bytes `value` carries as base64, or `None` when it carries no
/// base64 payload at all.
fn sniffable_payload(value: Option<&serde_json::Value>) -> Option<Vec<u8>> {
    let encoded = value?.as_str()?;
    // Decoded on a four-character boundary, so the prefix is decodable on its own
    // however long the payload is; a payload shorter than one group is decoded
    // whole, which is also what tells a value that is not base64 at all from one
    // that is.
    let characters = encoded.len().min(SNIFFED_BASE64_CHARACTERS) / 4 * 4;
    let prefix = match characters {
        0 => encoded,
        taken => encoded.get(..taken)?,
    };
    let bytes = ::base64::engine::general_purpose::STANDARD.decode(prefix).ok()?;
    // Nothing was carried, so nothing announces a type: an empty payload declares
    // no bytes to disagree with the declaration.
    (!bytes.is_empty()).then_some(bytes)
}

/// The most bytes of one DECODED payload that are sniffed.
///
/// The same prefix the base64 path above decodes ([`SNIFFED_BASE64_CHARACTERS`]
/// characters are three bytes per four characters): a format announces itself in
/// its leading bytes, so the prefix decides the type however large the payload a
/// caller sent is.
pub const SNIFFED_BYTES: usize = SNIFFED_BASE64_CHARACTERS / 4 * 3;

/// The refusal the submitted CONVERSATION earns for the first media block whose
/// bytes are not of the type that block declared, or `None` when every block it
/// carries agrees with its own declaration.
///
/// The Converse surfaces carry their media as MODELLED blocks rather than as a
/// provider's own JSON ([`violation`]), so the walk is over the deserialized
/// request: the `system` blocks it opens with, a turn's own image and document
/// blocks, those a `toolResult` carries back, and the image a `guardContent` block
/// submits for the guardrail to read. A block whose source is an Amazon S3 location
/// carries no bytes in the request, so there is nothing to read it against.
#[must_use]
pub fn conversation_violation(
    system: Option<&Vec<crate::ops::types::SystemContentBlock>>,
    messages: Option<&Vec<crate::ops::types::Message>>,
) -> Option<String> {
    system
        .into_iter()
        .flat_map(|blocks| blocks.iter())
        .flat_map(system_media)
        .chain(
            messages
                .into_iter()
                .flat_map(|turns| turns.iter())
                .flat_map(|message| message.content.iter())
                .flat_map(conversation_media),
        )
        .take(MAX_MEDIA_BLOCKS)
        .find_map(|(declared, bytes)| {
            let detected = detected_mime(sniffed_prefix(bytes));
            (!agrees(&detected, &declared)).then(|| mismatch_message(&detected, &declared))
        })
}

/// The media one SYSTEM block carries: the image a `guardContent` block submits for
/// the guardrail to read, which is the only media that surface carries.
fn system_media(block: &crate::ops::types::SystemContentBlock) -> Vec<(String, &[u8])> {
    match block {
        crate::ops::types::SystemContentBlock::guardContent(guard) => guard_media(guard),
        _ => Vec::new(),
    }
}

/// The media one `guardContent` block carries, on either surface that carries one.
fn guard_media(
    guard: &crate::ops::types::GuardrailConverseContentBlock,
) -> Vec<(String, &[u8])> {
    let crate::ops::types::GuardrailConverseContentBlock::Image(image) = guard else {
        return Vec::new();
    };
    let crate::ops::types::GuardrailConverseImageSource::Bytes(bytes) = &image.source;
    declared_mime(IMAGE_BLOCK_MEMBER, &image.format)
        .filter(|_| !bytes.is_empty())
        .map(|declared| (declared, bytes.as_slice()))
        .into_iter()
        .collect()
}

/// The prefix of `bytes` a type is read from ([`SNIFFED_BYTES`]).
fn sniffed_prefix(bytes: &[u8]) -> &[u8] {
    bytes.get(..SNIFFED_BYTES).unwrap_or(bytes)
}

/// Every media block ONE content block carries, as (the MIME type it declared, its
/// bytes). The bytes are BORROWED from the submitted request: a caller chose their
/// size, so nothing here copies them.
fn conversation_media(block: &crate::ops::types::ContentBlock) -> Vec<(String, &[u8])> {
    use crate::ops::types::{ContentBlock, ToolResultContentBlock};
    match block {
        ContentBlock::Image(image) => declared_image(image).into_iter().collect(),
        ContentBlock::Document(document) => declared_document(document).into_iter().collect(),
        ContentBlock::toolResult(result) => result
            .content
            .iter()
            .filter_map(|content| match content {
                ToolResultContentBlock::Image(image) => declared_image(image),
                ToolResultContentBlock::Document(document) => declared_document(document),
                _ => None,
            })
            .collect(),
        ContentBlock::guardContent(guard) => guard_media(guard),
        _ => Vec::new(),
    }
}

/// One image block as (the type it declared, its bytes), or `None` when it declares
/// a format this service does not read as a type or carries no bytes at all.
fn declared_image(image: &crate::ops::types::ImageBlock) -> Option<(String, &[u8])> {
    let crate::ops::types::ImageSource::Bytes(bytes) = &image.source else {
        return None;
    };
    let declared = declared_mime(IMAGE_BLOCK_MEMBER, &image.format)?;
    (!bytes.is_empty()).then_some((declared, bytes.as_slice()))
}

/// One document block, the same way. A block naming no format is the format the
/// model defaults that member to (`smithy_query(query="shape",
/// shape="DocumentBlock")` — `txt`), which is the format the model would have read
/// it as.
fn declared_document(document: &crate::ops::types::DocumentBlock) -> Option<(String, &[u8])> {
    let crate::ops::types::DocumentSource::Bytes(bytes) = &document.source else {
        return None;
    };
    let format = document
        .format
        .as_deref()
        .unwrap_or(DEFAULT_DOCUMENT_FORMAT);
    let declared = declared_mime(DOCUMENT_BLOCK_MEMBER, format)?;
    (!bytes.is_empty()).then_some((declared, bytes.as_slice()))
}

/// The format a document block that names none is read as
/// (`DocumentBlock$format`'s own `@default`).
const DEFAULT_DOCUMENT_FORMAT: &str = "txt";

#[cfg(test)]
mod tests {
    use super::*;

    /// The leading bytes of a real PNG: the signature the format publishes.
    const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

    fn encoded(bytes: &[u8]) -> String {
        ::base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// RULE: a media block whose bytes announce another type than the block
    /// declared is refused naming both types, and one whose bytes agree with its
    /// declaration is not.
    #[test]
    fn a_media_block_is_read_against_the_type_it_declared() {
        let png = encoded(&PNG);
        let text = encoded(b"plain words, not pixels");
        // (case, body, the refusal owed)
        let rows: Vec<(&str, serde_json::Value, Option<String>)> = vec![
            (
                "text bytes under an image format",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"image": {"format": "png", "source": {"bytes": text.clone()}}},
                ]}]}),
                Some(mismatch_message(TEXT_MIME, "image/png")),
            ),
            (
                "the format the bytes really are",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"image": {"format": "png", "source": {"bytes": png.clone()}}},
                ]}]}),
                None,
            ),
            (
                "the same bytes declared as another image format",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"image": {"format": "jpeg", "source": {"bytes": png.clone()}}},
                ]}]}),
                Some(mismatch_message("image/png", "image/jpeg")),
            ),
            (
                "an Anthropic-style source naming the media type itself",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"type": "image", "source": {
                        "type": "base64", "media_type": "image/png", "data": encoded(b"not pixels"),
                    }},
                ]}]}),
                Some(mismatch_message(TEXT_MIME, "image/png")),
            ),
            (
                // The declared type is the CALLER's own string on this spelling, so
                // it is read as bytes and never sliced: a value whose fifth byte is
                // inside a character is a type like any other.
                "an Anthropic-style source naming a type of multi-byte characters",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"type": "image", "source": {
                        "type": "base64", "media_type": "text€/plain", "data": encoded(b"words"),
                    }},
                ]}]}),
                Some(mismatch_message(TEXT_MIME, "text€/plain")),
            ),
            (
                "a document declaring text, carrying text",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"document": {"format": "txt", "name": "notes", "source": {"bytes": text.clone()}}},
                ]}]}),
                None,
            ),
            (
                "a document declaring the portable document format, carrying text",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"document": {"format": "pdf", "name": "notes", "source": {"bytes": text.clone()}}},
                ]}]}),
                Some(mismatch_message(TEXT_MIME, "application/pdf")),
            ),
            (
                "a document declaring comma-separated values, carrying text",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"document": {"format": "csv", "name": "rows", "source": {"bytes": text.clone()}}},
                ]}]}),
                None,
            ),
            (
                "a body carrying no media at all",
                serde_json::json!({"messages": [{"role": "user", "content": [{"text": "Hi."}]}]}),
                None,
            ),
            (
                "a block whose payload is not base64",
                serde_json::json!({"messages": [{"role": "user", "content": [
                    {"image": {"format": "png", "source": {"bytes": "!!!"}}},
                ]}]}),
                None,
            ),
        ];
        for (case, body, expected) in rows {
            let actual = violation(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the type of a payload is read from its own leading bytes — the
    /// published signature where it has one, text where it reads as text, and
    /// unnamed binary otherwise.
    #[test]
    fn the_type_of_a_payload_is_read_from_its_own_bytes() {
        // (case, bytes, the type owed)
        let rows: Vec<(&str, Vec<u8>, &str)> = vec![
            ("a PNG signature", PNG.to_vec(), "image/png"),
            ("ASCII text", b"plain words, not pixels".to_vec(), TEXT_MIME),
            ("UTF-8 text", "Übersetze: 木星".as_bytes().to_vec(), TEXT_MIME),
            ("bytes of no format", vec![0x00, 0x01, 0x02, 0x03], BINARY_MIME),
            ("no bytes at all", Vec::new(), BINARY_MIME),
        ];
        for (case, bytes, expected) in rows {
            let actual = detected_mime(&bytes);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the type a media block declares is read off its kind's own modelled
    /// format enum — an image format IS the subtype, a document format NAMES a
    /// registered type — and a value outside that enum declares no type.
    #[test]
    fn the_type_a_declared_format_names() {
        // Every `DocumentFormat` value is carried, so a value the model adds or
        // drops cannot go unnoticed.
        let named: Vec<&str> = DOCUMENT_FORMAT_MEDIA_TYPES
            .iter()
            .map(|(format, _)| *format)
            .collect();
        assert_eq!(
            named,
            crate::ops::types::DOCUMENT_FORMAT_VALUES.to_vec(),
            "case \"the document formats the model declares\": expected {:?}, got {named:?}",
            crate::ops::types::DOCUMENT_FORMAT_VALUES
        );

        // (case, kind, format, the type it declares)
        let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
            ("an image format", "image", "webp", Some("image/webp")),
            ("an image format in another case", "image", "PNG", Some("image/png")),
            ("a document extension of its own type", "document", "pdf", Some("application/pdf")),
            (
                "a document extension whose type is spelled differently",
                "document",
                "docx",
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            ),
            ("a document extension of a text type", "document", "md", Some("text/markdown")),
            ("a format outside the image enum", "image", "tiff", None),
            ("a format outside the document enum", "document", "rtf", None),
            ("a kind carrying no declared type", "video", "mov", None),
        ];
        for (case, kind, format, expected) in rows {
            let actual = declared_mime(kind, format);
            let expected = expected.map(str::to_string);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The leading bytes of a real portable document: the signature that format
    /// publishes.
    const PDF: &[u8] = b"%PDF-1.7\n1 0 obj\n";

    /// A Converse-shaped image block over `bytes`.
    fn image_block(format: &str, bytes: &[u8]) -> crate::ops::types::ContentBlock {
        crate::ops::types::ContentBlock::Image(crate::ops::types::ImageBlock {
            format: format.to_string(),
            source: crate::ops::types::ImageSource::Bytes(bytes.to_vec()),
            error: None,
        })
    }

    /// A Converse-shaped document block over `bytes`, naming `format` where the
    /// case names one.
    fn document_block(format: Option<&str>, bytes: &[u8]) -> crate::ops::types::ContentBlock {
        crate::ops::types::ContentBlock::Document(crate::ops::types::DocumentBlock {
            format: format.map(str::to_string),
            name: "attachment".to_string(),
            source: crate::ops::types::DocumentSource::Bytes(bytes.to_vec()),
            context: None,
            citations: None,
        })
    }

    /// One user turn carrying `blocks`.
    fn turn(blocks: Vec<crate::ops::types::ContentBlock>) -> Vec<crate::ops::types::Message> {
        vec![crate::ops::types::Message {
            role: "user".to_string(),
            content: blocks,
        }]
    }

    /// RULE: a conversation's own media blocks are read against the type each one
    /// declared, wherever the conversation carries them.
    #[test]
    fn a_conversations_media_blocks_are_read_against_the_types_they_declared() {
        let text = b"plain words, not pixels".to_vec();
        // (case, the conversation, the refusal owed)
        let rows: Vec<(&str, Vec<crate::ops::types::Message>, Option<String>)> = vec![
            (
                "a picture declared as another picture format",
                turn(vec![image_block("jpeg", &PNG)]),
                Some(mismatch_message("image/png", "image/jpeg")),
            ),
            (
                "a picture declared as the format it is",
                turn(vec![image_block("png", &PNG)]),
                None,
            ),
            (
                "text declared as a portable document",
                turn(vec![document_block(Some("pdf"), &text)]),
                Some(mismatch_message(TEXT_MIME, "application/pdf")),
            ),
            (
                "a portable document declared as one",
                turn(vec![document_block(Some("pdf"), PDF)]),
                None,
            ),
            (
                "text declared as a spreadsheet",
                turn(vec![document_block(Some("xlsx"), &text)]),
                Some(mismatch_message(
                    TEXT_MIME,
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                )),
            ),
            (
                "text under a document naming no format at all",
                turn(vec![document_block(None, &text)]),
                None,
            ),
            (
                "a picture under a document naming no format at all",
                turn(vec![document_block(None, &PNG)]),
                Some(mismatch_message("image/png", TEXT_MIME)),
            ),
            (
                "a mislabelled picture handed back in a tool result",
                turn(vec![crate::ops::types::ContentBlock::toolResult(
                    crate::ops::types::ToolResultBlock {
                        tool_use_id: "tooluse_1".to_string(),
                        content: vec![crate::ops::types::ToolResultContentBlock::Image(
                            crate::ops::types::ImageBlock {
                                format: "gif".to_string(),
                                source: crate::ops::types::ImageSource::Bytes(PNG.to_vec()),
                                error: None,
                            },
                        )],
                        status: None,
                        r#type: None,
                    },
                )]),
                Some(mismatch_message("image/png", "image/gif")),
            ),
            (
                "a mislabelled picture submitted for the guardrail to read",
                turn(vec![crate::ops::types::ContentBlock::guardContent(
                    crate::ops::types::GuardrailConverseContentBlock::Image(
                        crate::ops::types::GuardrailConverseImageBlock {
                            format: "jpeg".to_string(),
                            source:
                                crate::ops::types::GuardrailConverseImageSource::Bytes(
                                    PNG.to_vec(),
                                ),
                        },
                    ),
                )]),
                Some(mismatch_message("image/png", "image/jpeg")),
            ),            (
                "a picture the request names in a bucket rather than carries",
                turn(vec![crate::ops::types::ContentBlock::Image(
                    crate::ops::types::ImageBlock {
                        format: "jpeg".to_string(),
                        source: crate::ops::types::ImageSource::s3Location(
                            crate::ops::types::S3Location {
                                uri: "s3://pictures/one.png".to_string(),
                                bucket_owner: None,
                            },
                        ),
                        error: None,
                    },
                )]),
                None,
            ),
            (
                "a conversation carrying no media at all",
                turn(vec![crate::ops::types::ContentBlock::Text(
                    "Hi.".to_string(),
                )]),
                None,
            ),
            (
                "the first mislabelled block of several, after a sound one",
                turn(vec![
                    image_block("png", &PNG),
                    document_block(Some("pdf"), &text),
                ]),
                Some(mismatch_message(TEXT_MIME, "application/pdf")),
            ),
        ];
        for (case, messages, expected) in rows {
            let actual = conversation_violation(None, Some(&messages));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        let actual = conversation_violation(None, None);
        assert!(
            actual.is_none(),
            "case \"a request carrying no conversation\": expected no refusal, got {actual:?}"
        );

        // The SYSTEM blocks a request opens with carry one media kind of their own —
        // the image a `guardContent` block submits for the guardrail to read — and
        // they are read by the same rule.
        let system = vec![
            crate::ops::types::SystemContentBlock::Text("You are terse.".to_string()),
            crate::ops::types::SystemContentBlock::guardContent(
                crate::ops::types::GuardrailConverseContentBlock::Image(
                    crate::ops::types::GuardrailConverseImageBlock {
                        format: "jpeg".to_string(),
                        source: crate::ops::types::GuardrailConverseImageSource::Bytes(
                            PNG.to_vec(),
                        ),
                    },
                ),
            ),
        ];
        let sound = vec![crate::ops::types::SystemContentBlock::Text(
            "You are terse.".to_string(),
        )];
        let conversation = turn(vec![crate::ops::types::ContentBlock::Text(
            "Hi.".to_string(),
        )]);
        for (case, blocks, expected) in [
            (
                "a mislabelled picture in the system blocks",
                system,
                Some(mismatch_message("image/png", "image/jpeg")),
            ),
            ("system blocks carrying no media", sound, None),
        ] {
            let actual = conversation_violation(Some(&blocks), Some(&conversation));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
