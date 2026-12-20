// SPDX-License-Identifier: CC0-1.0

//! The `TextTransformation`s a statement normalizes an inspected component with, before
//! the criterion over it is evaluated.
//!
//! `ByteMatchStatement$TextTransformations` states what they are for and the order they
//! run in: "text transformations eliminate some of the unusual formatting that attackers
//! use in web requests in an effort to bypass detection… If you specify one or more
//! transformations to apply, WAF performs all transformations on the specified content,
//! starting from the lowest priority setting, and then uses the transformed component
//! contents."
//!
//! Every type the model declares
//! (`smithy_query(query="shape",shape="TextTransformationType")`) is performed here, each
//! with its own documented effect, because the transformation is what a rule's verdict
//! follows from: a rule is written with `BASE64_DECODE_EXT` or `REPLACE_COMMENTS`
//! precisely because the payload it hunts for is encoded or commented, so a transformation
//! left unperformed is a rule bypassed by exactly the encoding it exists to defeat. The
//! two hashing types produce the digest's RAW bytes, which is what the inspected content
//! becomes — a statement searching for a hash searches for those bytes, and a statement
//! searching for a hex or base64 RENDERING of the same digest does not match, because the
//! transformation renders nothing.

use super::*;

/// Emulator resource guard, NOT an AWS quota: the most bytes one transformation chain may
/// hand the next pass.
///
/// A chain is the CALLER's — a statement carries as many transformations as it was stored
/// with — and one of them, `UTF8_TO_UNICODE`, renders every character as six, so without a
/// ceiling the bytes one request's inspection costs would be the inspected component's
/// length times six per pass. The inspected component is itself bounded (a header at
/// [`HEADER_INSPECTION_LIMIT`], a body at the web ACL's own `SizeInspectionLimit`), so this
/// is far above every chain whose passes shrink or preserve their input and is only ever
/// reached by one that multiplies it.
pub const MAX_TRANSFORMED_BYTES: usize = 1024 * 1024;

/// `value` with the statement's `TextTransformations` applied in ascending `Priority`
/// ("WAF performs all transformations on the content… starting from the lowest
/// priority setting").
pub fn transformed(value: &[u8], transformations: &[TextTransformation]) -> Vec<u8> {
    applied(
        value,
        transformations
            .iter()
            .map(|transformation| (transformation.priority, transformation.r#type.as_str()))
            .collect(),
        apply_transformation,
    )
}

/// `value` with a statement's `PreParseTextTransformations` applied in ascending
/// `Priority`.
///
/// A stage of its own with a vocabulary of its own: `PreParseTextTransformation` is "a
/// pre-parse text transformation that normalizes the raw query string before WAF parses it
/// into individual query arguments", its `Priority` "sets the relative processing order",
/// and its `Type` is a `PreParseTextTransformationType`
/// (`smithy_query(query="shape",shape="PreParseTextTransformationType")` → `NONE`,
/// `URL_DECODE`, `URL_DECODE_UNI`, `COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA`,
/// `REPLACE_SEMICOLONS_WITH_AMPERSANDS`) — the three that are not a decode name what they
/// do to the raw string, and each of them normalizes one way a client can write an
/// argument set that the parse would otherwise read differently.
pub fn pre_parsed(value: &[u8], transformations: &[PreParseTextTransformation]) -> Vec<u8> {
    applied(
        value,
        transformations
            .iter()
            .map(|transformation| (transformation.priority, transformation.r#type.as_str()))
            .collect(),
        apply_pre_parse_transformation,
    )
}

/// `value` with `transformations` — each a `(Priority, Type)` pair — applied by `apply` in
/// ascending priority, the result of every pass clamped to [`MAX_TRANSFORMED_BYTES`].
///
/// The ONE walk over a chain, shared by both stages above, so the ordering and the ceiling
/// cannot differ between them.
fn applied(
    value: &[u8],
    mut transformations: Vec<(i32, &str)>,
    apply: fn(&[u8], &str) -> Vec<u8>,
) -> Vec<u8> {
    transformations.sort_by_key(|(priority, _)| *priority);
    let mut current = value.to_vec();
    for (_, transformation) in transformations {
        current = apply(&current, transformation);
        current.truncate(MAX_TRANSFORMED_BYTES);
    }
    current
}

/// One `PreParseTextTransformationType` applied to a raw query string.
fn apply_pre_parse_transformation(value: &[u8], transformation: &str) -> Vec<u8> {
    match transformation {
        "URL_DECODE" | "URL_DECODE_UNI" => url_decode(value),
        "COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA" => combine_duplicate_query_args(value),
        "REPLACE_SEMICOLONS_WITH_AMPERSANDS" => value
            .iter()
            .copied()
            .map(|byte| if byte == b';' { b'&' } else { byte })
            .collect(),
        // `NONE` is "no transformation".
        _ => value.to_vec(),
    }
}

/// The raw query string `value` with every argument name it repeats collapsed into ONE
/// argument whose value is the repeated values joined by a comma, which is what
/// `COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA` does.
///
/// The combined argument keeps the place of the name's FIRST occurrence, so the rewritten
/// string states the arguments in the order the client first named them. A name is repeated
/// when it is written the same way twice; the parse that follows is what reads the names
/// case-insensitively.
fn combine_duplicate_query_args(value: &[u8]) -> Vec<u8> {
    let query = String::from_utf8_lossy(value).into_owned();
    // The raw name and the raw values, uncombined and undecoded: this stage runs BEFORE
    // the parse, so it rewrites the text rather than interpreting it. The names already
    // seen are held in a map rather than scanned for, so the work is linear in the
    // arguments the REQUEST wrote rather than quadratic in them.
    let mut combined: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut seen: ::std::collections::HashMap<&str, usize> = ::std::collections::HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (pair, None),
        };
        match seen.get(name) {
            Some(held) => {
                if let Some((_, values)) = combined.get_mut(*held) {
                    values.extend(value);
                }
            }
            None => {
                seen.insert(name, combined.len());
                combined.push((name, value.into_iter().collect()));
            }
        }
    }
    combined
        .into_iter()
        .map(|(name, values)| {
            if values.is_empty() {
                name.to_string()
            } else {
                format!("{name}={}", values.join(","))
            }
        })
        .collect::<Vec<String>>()
        .join("&")
        .into_bytes()
}

/// [`transformed`], as the text a rate-based aggregate key carries.
pub(super) fn transformed_string(value: &[u8], transformations: &[TextTransformation]) -> String {
    String::from_utf8_lossy(&transformed(value, transformations)).into_owned()
}

/// One `TextTransformationType` applied to `value`.
pub(super) fn apply_transformation(value: &[u8], transformation: &str) -> Vec<u8> {
    match transformation {
        "LOWERCASE" => value.to_ascii_lowercase(),
        "UPPERCASE" => value.to_ascii_uppercase(),
        "URL_DECODE" | "URL_DECODE_UNI" => url_decode(value),
        "HTML_ENTITY_DECODE" => html_entity_decode(value),
        "COMPRESS_WHITE_SPACE" => compress_white_space(value),
        "REMOVE_WHITESPACE" => value
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect(),
        "REMOVE_NULLS" => value.iter().copied().filter(|byte| *byte != 0).collect(),
        "REPLACE_NULLS" => value
            .iter()
            .copied()
            .map(|byte| if byte == 0 { b' ' } else { byte })
            .collect(),
        "TRIM" => trim(value, true, true),
        "TRIM_LEFT" => trim(value, true, false),
        "TRIM_RIGHT" => trim(value, false, true),
        "NORMALIZE_PATH" | "NORMALIZE_PATH_WIN" => normalize_path(value),
        "BASE64_DECODE" => base64_decode(value).unwrap_or_else(|| value.to_vec()),
        "BASE64_DECODE_EXT" => base64_decode_ext(value).unwrap_or_else(|| value.to_vec()),
        "HEX_DECODE" => hex_decode(value).unwrap_or_else(|| value.to_vec()),
        "SQL_HEX_DECODE" => sql_hex_decode(value),
        "MD5" => md5_digest(value),
        "SHA256" => sha256_digest(value),
        "REPLACE_COMMENTS" => replace_comments(value),
        "REMOVE_COMMENTS_CHAR" => remove_comments_char(value),
        "CMD_LINE" | "CMD_LINE_WIN" | "CMD_LINE_UNIX" => command_line(value),
        "CSS_DECODE" => css_decode(value),
        "JS_DECODE" | "JS_DECODE_EXT" => js_decode(value),
        "ESCAPE_SEQ_DECODE" => escape_sequence_decode(value),
        "UTF8_TO_UNICODE" => utf8_to_unicode(value),
        // `NONE` is "no transformation".
        _ => value.to_vec(),
    }
}

/// `value` with its percent-escapes decoded, which is what `URL_DECODE` does ("decode
/// a URL-encoded value").
pub(super) fn url_decode(value: &[u8]) -> Vec<u8> {
    let replaced: Vec<u8> = value
        .iter()
        .copied()
        .map(|byte| if byte == b'+' { b' ' } else { byte })
        .collect();
    ::percent_encoding::percent_decode(&replaced).collect()
}

/// `value` with its HTML character references decoded, which is what
/// `HTML_ENTITY_DECODE` does ("decode HTML entities").
///
/// Through the maintained decoder rather than a hand-written table: a reference can be
/// named, decimal or hexadecimal, and what the transformation has to reproduce is what a
/// browser would make of the text.
pub(super) fn html_entity_decode(value: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(value);
    ::html_escape::decode_html_entities(text.as_ref())
        .into_owned()
        .into_bytes()
}

/// `value` with each run of whitespace collapsed to one space, which is what
/// `COMPRESS_WHITE_SPACE` does ("replace multiple spaces with one space").
pub(super) fn compress_white_space(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut in_space = false;
    for byte in value.iter().copied() {
        if byte.is_ascii_whitespace() {
            if !in_space {
                out.push(b' ');
            }
            in_space = true;
        } else {
            out.push(byte);
            in_space = false;
        }
    }
    out
}

/// `value` without its leading and/or trailing whitespace.
pub(super) fn trim(value: &[u8], left: bool, right: bool) -> Vec<u8> {
    let mut start = 0;
    let mut end = value.len();
    if left {
        while start < end && value[start].is_ascii_whitespace() {
            start += 1;
        }
    }
    if right {
        while end > start && value[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }
    value[start..end].to_vec()
}

/// `value` with its `.` and `..` path segments resolved and its separator runs
/// collapsed, which is what `NORMALIZE_PATH` does.
pub(super) fn normalize_path(value: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(value).replace('\\', "/");
    let absolute = text.starts_with('/');
    let mut segments: Vec<&str> = Vec::new();
    for segment in text.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let joined = segments.join("/");
    if absolute {
        format!("/{joined}").into_bytes()
    } else {
        joined.into_bytes()
    }
}

/// `value` decoded from standard base64, or `None` when it is not base64 at all.
///
/// Through the maintained coder rather than a hand-written one, with the padding-optional
/// alphabet: `BASE64_DECODE` is "decode a base64-encoded string", and a value an
/// attacker encoded does not have to be padded.
pub(super) fn base64_decode(value: &[u8]) -> Option<Vec<u8>> {
    use ::base64::Engine as _;
    let trimmed: Vec<u8> = value
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    ::base64::engine::general_purpose::STANDARD
        .decode(&trimmed)
        .or_else(|_| ::base64::engine::general_purpose::STANDARD_NO_PAD.decode(&trimmed))
        .ok()
}

/// `value` decoded by the FORGIVING base64 decoder, `BASE64_DECODE_EXT`.
///
/// The difference from [`base64_decode`] is exactly what makes it forgiving: a character
/// outside the base64 alphabet is SKIPPED rather than rejected, and a trailing group that
/// is too short to carry a byte is dropped, so input strict decoding refuses still
/// decodes. That is what a rule written with this type exists for — an attacker's encoded
/// payload arrives interrupted by punctuation or line noise that strict decoding stops at.
pub(super) fn base64_decode_ext(value: &[u8]) -> Option<Vec<u8>> {
    use ::base64::Engine as _;
    let alphabet: Vec<u8> = value
        .iter()
        .copied()
        .filter(|byte| {
            byte.is_ascii_alphanumeric() || *byte == b'+' || *byte == b'/'
        })
        .collect();
    // A trailing group of one character carries no byte at all, so it is punctuation to
    // drop rather than input to decode.
    let mut usable = alphabet.len();
    if usable % 4 == 1 {
        usable -= 1;
    }
    ::base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(&alphabet[..usable])
        .ok()
}

/// `value` decoded from a hex-encoded string, which is what `HEX_DECODE` does, or `None`
/// when it is not one.
pub(super) fn hex_decode(value: &[u8]) -> Option<Vec<u8>> {
    ::hex::decode(value).ok()
}

/// `value` with every SQL hexadecimal literal in it decoded, which is what
/// `SQL_HEX_DECODE` does: `0x` followed by an even run of hexadecimal digits is the bytes
/// those digits spell, and everything else travels unchanged.
pub(super) fn sql_hex_decode(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        let literal = value[index] == b'0'
            && value
                .get(index + 1)
                .is_some_and(|byte| byte.eq_ignore_ascii_case(&b'x'));
        if !literal {
            out.push(value[index]);
            index += 1;
            continue;
        }
        let mut end = index + 2;
        while value.get(end).is_some_and(u8::is_ascii_hexdigit) {
            end += 1;
        }
        let digits = end - (index + 2);
        if digits < 2 {
            out.push(value[index]);
            index += 1;
            continue;
        }
        let digits = digits - digits % 2;
        let decoded = ::hex::decode(&value[index + 2..index + 2 + digits]).unwrap_or_default();
        out.extend(decoded);
        index += 2 + digits;
    }
    out
}

/// The MD5 digest of `value`, as `MD5` leaves the content: "calculate an MD5 hash from
/// the data in the input. The computed hash is in a binary format", so the content
/// becomes the digest's RAW sixteen bytes and nothing renders them.
pub(super) fn md5_digest(value: &[u8]) -> Vec<u8> {
    use ::md5::Digest as _;
    ::md5::Md5::digest(value).to_vec()
}

/// The SHA-256 digest of `value`, the `SHA256` counterpart of [`md5_digest`] and binary
/// for the same reason.
pub(super) fn sha256_digest(value: &[u8]) -> Vec<u8> {
    use ::sha2::Digest as _;
    ::sha2::Sha256::digest(value).to_vec()
}

/// `value` with each C-style comment replaced by ONE space, which is what
/// `REPLACE_COMMENTS` does.
///
/// Its documented detail is what makes a rule written on it predictable: each occurrence
/// of `/* … */` becomes a single space, consecutive occurrences are NOT compressed into
/// one, an unterminated comment is replaced through to the end of the content, and a
/// standalone `*/` is not acted upon — it is not a comment, so it travels unchanged.
pub(super) fn replace_comments(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index..].starts_with(b"/*") {
            out.push(b' ');
            match find(&value[index + 2..], b"*/") {
                Some(end) => index += 2 + end + 2,
                // "Unterminated comments will also be replaced with a space": the rest
                // of the content is inside the comment.
                None => break,
            }
            continue;
        }
        out.push(value[index]);
        index += 1;
    }
    out
}

/// The comment characters `REMOVE_COMMENTS_CHAR` removes: the openers and closers
/// themselves, leaving what stood between them.
const COMMENT_CHARS: &[&[u8]] = &[b"/*", b"*/", b"--", b"#"];

/// `value` with the comment characters removed and nothing else changed, which is what
/// `REMOVE_COMMENTS_CHAR` does ("remove common comment characters").
pub(super) fn remove_comments_char(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    'outer: while index < value.len() {
        for chars in COMMENT_CHARS {
            if value[index..].starts_with(chars) {
                index += chars.len();
                continue 'outer;
            }
        }
        out.push(value[index]);
        index += 1;
    }
    out
}

/// `value` as a command line is read, which is what the `CMD_LINE` types do: the
/// characters a shell lets an attacker scatter through a command are deleted (`\`, `"`,
/// `'`, `^`), the space before a `/` or a `(` is deleted, `,` and `;` become spaces, runs
/// of spaces collapse to one, and the result is lowercased.
pub(super) fn command_line(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    for byte in value.iter().copied() {
        match byte {
            b'\\' | b'"' | b'\'' | b'^' => {}
            b',' | b';' => out.push(b' '),
            b'/' | b'(' => {
                while out.last() == Some(&b' ') {
                    out.pop();
                }
                out.push(byte);
            }
            other => out.push(other.to_ascii_lowercase()),
        }
    }
    compress_white_space(&out)
}

/// `value` with its CSS escape sequences decoded, which is what `CSS_DECODE` does: a
/// backslash followed by up to six hexadecimal digits (and an optional single trailing
/// whitespace that terminates them) is the character those digits number, and a backslash
/// before any other character is dropped.
pub(super) fn css_decode(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index] != b'\\' {
            out.push(value[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < value.len() && end - (index + 1) < 6 && value[end].is_ascii_hexdigit() {
            end += 1;
        }
        if end == index + 1 {
            // A backslash before a character that is no hexadecimal digit escapes that
            // character itself.
            if let Some(escaped) = value.get(end) {
                out.push(*escaped);
            }
            index = end + 1;
            continue;
        }
        let digits = String::from_utf8_lossy(&value[index + 1..end]).into_owned();
        push_code_point(&mut out, u32::from_str_radix(&digits, 16).ok());
        // One whitespace character may terminate the escape, and is consumed by it.
        if value.get(end).is_some_and(u8::is_ascii_whitespace) {
            end += 1;
        }
        index = end;
    }
    out
}

/// `value` with its JavaScript escape sequences decoded, which is what the `JS_DECODE`
/// types do: `\uHHHH` and `\xHH` are the characters those digits number, `\0` is a null,
/// the single-character escapes are the characters they stand for, and a backslash before
/// anything else is dropped.
pub(super) fn js_decode(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index] != b'\\' || index + 1 >= value.len() {
            out.push(value[index]);
            index += 1;
            continue;
        }
        let marker = value[index + 1];
        let width = match marker {
            b'u' => 4,
            b'x' => 2,
            _ => 0,
        };
        if width > 0 {
            let digits = &value[index + 2..value.len().min(index + 2 + width)];
            if digits.len() == width && digits.iter().all(u8::is_ascii_hexdigit) {
                let digits = String::from_utf8_lossy(digits).into_owned();
                push_code_point(&mut out, u32::from_str_radix(&digits, 16).ok());
                index += 2 + width;
                continue;
            }
        }
        out.extend(single_escape(marker));
        index += 2;
    }
    out
}

/// `value` with its escape sequences decoded, which is what `ESCAPE_SEQ_DECODE` does:
/// the single-character escapes, `\xHH` and the octal `\OOO`.
pub(super) fn escape_sequence_decode(value: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index] != b'\\' || index + 1 >= value.len() {
            out.push(value[index]);
            index += 1;
            continue;
        }
        let marker = value[index + 1];
        if marker == b'x' {
            let digits = &value[index + 2..value.len().min(index + 4)];
            if digits.len() == 2 && digits.iter().all(u8::is_ascii_hexdigit) {
                let digits = String::from_utf8_lossy(digits).into_owned();
                push_code_point(&mut out, u32::from_str_radix(&digits, 16).ok());
                index += 4;
                continue;
            }
        }
        if marker.is_ascii_digit() && marker < b'8' {
            let mut end = index + 1;
            while end < value.len() && end - (index + 1) < 3 && (b'0'..b'8').contains(&value[end]) {
                end += 1;
            }
            let digits = String::from_utf8_lossy(&value[index + 1..end]).into_owned();
            push_code_point(&mut out, u32::from_str_radix(&digits, 8).ok());
            index = end;
            continue;
        }
        out.extend(single_escape(marker));
        index += 2;
    }
    out
}

/// The character one single-character escape sequence stands for, and the character
/// itself for a backslash that escapes nothing.
fn single_escape(marker: u8) -> Vec<u8> {
    match marker {
        b'n' => vec![b'\n'],
        b'r' => vec![b'\r'],
        b't' => vec![b'\t'],
        b'v' => vec![0x0b],
        b'b' => vec![0x08],
        b'f' => vec![0x0c],
        b'a' => vec![0x07],
        b'0' => vec![0],
        other => vec![other],
    }
}

/// `value` rendered as the `\uXXXX` sequences of its characters, which is what
/// `UTF8_TO_UNICODE` does ("convert all UTF-8 characters to Unicode characters").
pub(super) fn utf8_to_unicode(value: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let text = String::from_utf8_lossy(value);
    let mut out: Vec<u8> = Vec::with_capacity(text.len() * 6);
    for character in text.chars() {
        let code_point = character as u32;
        // Four hexadecimal digits, and the eight a character outside the basic plane needs:
        // the sequence names the character, so it carries every digit of it.
        let digits = if code_point > 0xffff { 8 } else { 4 };
        out.extend_from_slice(b"\\u");
        for digit in (0..digits).rev() {
            out.push(HEX[((code_point >> (digit * 4)) & 0xf) as usize]);
        }
    }
    out
}

/// Push the character numbered `code_point` onto `out`, as the UTF-8 bytes of it; a
/// number that is no character at all contributes nothing.
fn push_code_point(out: &mut Vec<u8>, code_point: Option<u32>) {
    if let Some(character) = code_point.and_then(char::from_u32) {
        let mut buffer = [0_u8; 4];
        out.extend(character.encode_utf8(&mut buffer).as_bytes());
    }
}

/// Where `needle` first occurs in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|start| &haystack[*start..start + needle.len()] == needle)
}
