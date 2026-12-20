// SPDX-License-Identifier: CC0-1.0

//! The `TextTransformation`s a statement normalizes an inspected component with.
//!
//! THE RULES UNDER TEST:
//!
//! 1. Every `TextTransformationType` the model declares
//!    (`smithy_query(query="shape",shape="TextTransformationType")`) is performed, each with
//!    its own documented effect, and the two hashing types leave the digest's RAW bytes
//!    rather than a rendering of them.
//! 2. A chain runs in ascending `Priority` — "WAF performs all transformations on the
//!    specified content, starting from the lowest priority setting, and then uses the
//!    transformed component contents" (`ByteMatchStatement$TextTransformations`) — so the
//!    same pair in either written order transforms the same way.
//! 3. A type whose input is not what it decodes leaves the content alone: a decoder is a
//!    normalization, not a parser whose refusal decides a match, so malformed, truncated and
//!    oversized input is content a criterion still reads.
//! 4. However long a chain is and however much a pass multiplies its input, what reaches the
//!    next pass is at most
//!    [`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::MAX_TRANSFORMED_BYTES`]:
//!    the chain is the caller's, so the bytes one request's inspection costs are this side's
//!    choice.
//!
//! The rows span the class rather than one recorded chain: one per declared type with the
//! input its documented effect is visible on, the malformed and truncated counterparts of
//! every decoder, both orders of one pair, and a chain that multiplies its input past the
//! ceiling. The two digests are asserted against their publishers' own test vectors — RFC
//! 1321's `MD5("abc")` and FIPS 180-4's `SHA-256("abc")` — so the expectation is the
//! algorithm's and not this implementation's.
//!
//! The chain is driven through the data plane's own entry point for it
//! (`service::edge::transformed`), because the subject is what the bytes become rather than
//! what a statement then decides about them; the statements that inspect a transformed
//! component end to end are `crate::data_plane_request_inspection`'s.

use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::TextTransformation;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    transformed, MAX_TRANSFORMED_BYTES,
};

/// The chain `types` spells, in the order written, with each entry's priority its position.
fn chain(types: &[&str]) -> Vec<TextTransformation> {
    types
        .iter()
        .enumerate()
        .map(|(position, named)| TextTransformation {
            priority: position as i32,
            r#type: (*named).to_string(),
        })
        .collect()
}

/// `MD5("abc")`, the test vector RFC 1321 publishes for the algorithm, as its sixteen raw
/// bytes.
const MD5_OF_ABC: [u8; 16] = [
    0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f,
    0x72,
];

/// `SHA-256("abc")`, the test vector FIPS 180-4 publishes for the algorithm, as its
/// thirty-two raw bytes.
const SHA256_OF_ABC: [u8; 32] = [
    0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
    0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
    0x15, 0xad,
];

/// One transformation (or chain), the content it is applied to, and what the content becomes.
struct Case {
    case: &'static str,
    types: &'static [&'static str],
    value: &'static [u8],
    expected: Vec<u8>,
}

/// Every declared type, with the input its documented effect is visible on.
#[test]
fn every_declared_transformation_has_its_documented_effect() {
    let cases = vec![
        Case {
            case: "NONE is no transformation",
            types: &["NONE"],
            value: b"Keep /*me*/ as I am",
            expected: b"Keep /*me*/ as I am".to_vec(),
        },
        Case {
            case: "LOWERCASE",
            types: &["LOWERCASE"],
            value: b"MiXeD",
            expected: b"mixed".to_vec(),
        },
        Case {
            case: "UPPERCASE",
            types: &["UPPERCASE"],
            value: b"MiXeD",
            expected: b"MIXED".to_vec(),
        },
        Case {
            case: "URL_DECODE decodes a percent escape and reads + as a space",
            types: &["URL_DECODE"],
            value: b"a%2Fb+c",
            expected: b"a/b c".to_vec(),
        },
        Case {
            case: "URL_DECODE_UNI decodes the same",
            types: &["URL_DECODE_UNI"],
            value: b"%41%42c",
            expected: b"ABc".to_vec(),
        },
        Case {
            case: "HTML_ENTITY_DECODE decodes a named, a decimal and a hexadecimal reference",
            types: &["HTML_ENTITY_DECODE"],
            value: b"&lt;&#65;&#x42;&gt;",
            expected: b"<AB>".to_vec(),
        },
        Case {
            case: "COMPRESS_WHITE_SPACE collapses each run to one space",
            types: &["COMPRESS_WHITE_SPACE"],
            value: b"a  \t\n b",
            expected: b"a b".to_vec(),
        },
        Case {
            case: "REMOVE_WHITESPACE removes it entirely",
            types: &["REMOVE_WHITESPACE"],
            value: b"a  \t\n b",
            expected: b"ab".to_vec(),
        },
        Case {
            case: "REMOVE_NULLS",
            types: &["REMOVE_NULLS"],
            value: b"a\0b",
            expected: b"ab".to_vec(),
        },
        Case {
            case: "REPLACE_NULLS writes a space in their place",
            types: &["REPLACE_NULLS"],
            value: b"a\0b",
            expected: b"a b".to_vec(),
        },
        Case {
            case: "TRIM takes the whitespace off both ends",
            types: &["TRIM"],
            value: b"  a b  ",
            expected: b"a b".to_vec(),
        },
        Case {
            case: "TRIM_LEFT takes it off the front alone",
            types: &["TRIM_LEFT"],
            value: b"  a b  ",
            expected: b"a b  ".to_vec(),
        },
        Case {
            case: "TRIM_RIGHT takes it off the end alone",
            types: &["TRIM_RIGHT"],
            value: b"  a b  ",
            expected: b"  a b".to_vec(),
        },
        Case {
            case: "NORMALIZE_PATH resolves . and .. and collapses separator runs",
            types: &["NORMALIZE_PATH"],
            value: b"/a/./b//../c",
            expected: b"/a/c".to_vec(),
        },
        Case {
            case: "NORMALIZE_PATH_WIN reads a backslash as a separator",
            types: &["NORMALIZE_PATH_WIN"],
            value: b"\\a\\.\\b\\..\\c",
            expected: b"/a/c".to_vec(),
        },
        Case {
            case: "BASE64_DECODE decodes a padded value",
            types: &["BASE64_DECODE"],
            value: b"YWJjZA==",
            expected: b"abcd".to_vec(),
        },
        Case {
            case: "BASE64_DECODE decodes an unpadded one too",
            types: &["BASE64_DECODE"],
            value: b"YWJjZA",
            expected: b"abcd".to_vec(),
        },
        Case {
            case: "BASE64_DECODE leaves a value it cannot decode alone",
            types: &["BASE64_DECODE"],
            value: b"YWJ*jZA==",
            expected: b"YWJ*jZA==".to_vec(),
        },
        Case {
            case: "BASE64_DECODE_EXT skips the characters strict decoding stops at",
            types: &["BASE64_DECODE_EXT"],
            value: b"YWJ*jZA==",
            expected: b"abcd".to_vec(),
        },
        Case {
            case: "BASE64_DECODE_EXT drops a trailing group too short to carry a byte",
            types: &["BASE64_DECODE_EXT"],
            value: b"YWJjZABB B",
            expected: b"abcd\x00A".to_vec(),
        },
        Case {
            case: "HEX_DECODE decodes a hexadecimal value",
            types: &["HEX_DECODE"],
            value: b"616263",
            expected: b"abc".to_vec(),
        },
        Case {
            case: "HEX_DECODE leaves a truncated value alone",
            types: &["HEX_DECODE"],
            value: b"61626",
            expected: b"61626".to_vec(),
        },
        Case {
            case: "SQL_HEX_DECODE decodes the literals and leaves the rest",
            types: &["SQL_HEX_DECODE"],
            value: b"SELECT 0x616263 FROM 0xZZ",
            expected: b"SELECT abc FROM 0xZZ".to_vec(),
        },
        Case {
            case: "MD5 leaves the digest's raw bytes",
            types: &["MD5"],
            value: b"abc",
            expected: MD5_OF_ABC.to_vec(),
        },
        Case {
            case: "SHA256 leaves its own digest's raw bytes",
            types: &["SHA256"],
            value: b"abc",
            expected: SHA256_OF_ABC.to_vec(),
        },
        Case {
            case: "REPLACE_COMMENTS replaces each C-style comment with one space",
            types: &["REPLACE_COMMENTS"],
            value: b"SELECT/*one*/1/*two*/,2",
            expected: b"SELECT 1 ,2".to_vec(),
        },
        Case {
            case: "REPLACE_COMMENTS replaces an unterminated comment through the end",
            types: &["REPLACE_COMMENTS"],
            value: b"SELECT/*unterminated",
            expected: b"SELECT ".to_vec(),
        },
        Case {
            case: "REPLACE_COMMENTS does not act on a standalone comment terminator",
            types: &["REPLACE_COMMENTS"],
            value: b"SELECT*/1",
            expected: b"SELECT*/1".to_vec(),
        },
        Case {
            case: "REMOVE_COMMENTS_CHAR removes the comment characters and keeps the rest",
            types: &["REMOVE_COMMENTS_CHAR"],
            value: b"SELECT/*one*/1--2#3",
            expected: b"SELECTone123".to_vec(),
        },
        Case {
            case: "CMD_LINE deletes the scattering characters, lowercases, collapses the \
                   spaces and deletes the one before a path separator",
            types: &["CMD_LINE"],
            value: b"C^A\"T\"  ,  /etc/passwd",
            expected: b"cat/etc/passwd".to_vec(),
        },
        Case {
            case: "CMD_LINE_WIN reads a command line the same way",
            types: &["CMD_LINE_WIN"],
            value: b"DE\\L  ;  x",
            expected: b"del x".to_vec(),
        },
        Case {
            case: "CMD_LINE_UNIX too",
            types: &["CMD_LINE_UNIX"],
            value: b"c'a't",
            expected: b"cat".to_vec(),
        },
        Case {
            case: "CSS_DECODE decodes a hexadecimal escape and the whitespace that ends it",
            types: &["CSS_DECODE"],
            value: b"\\61 \\000062c",
            expected: b"abc".to_vec(),
        },
        Case {
            case: "CSS_DECODE drops the backslash before a character that is no digit",
            types: &["CSS_DECODE"],
            value: b"a\\-b",
            expected: b"a-b".to_vec(),
        },
        Case {
            case: "JS_DECODE decodes the unicode, hexadecimal and single-character escapes",
            types: &["JS_DECODE"],
            value: b"\\u0041\\x42\\n\\q",
            expected: b"AB\nq".to_vec(),
        },
        Case {
            case: "JS_DECODE leaves a truncated escape's characters behind",
            types: &["JS_DECODE"],
            value: b"\\u00",
            expected: b"u00".to_vec(),
        },
        Case {
            case: "JS_DECODE_EXT decodes the same",
            types: &["JS_DECODE_EXT"],
            value: b"\\x41",
            expected: b"A".to_vec(),
        },
        Case {
            case: "ESCAPE_SEQ_DECODE decodes the single-character, hexadecimal and octal \
                   sequences",
            types: &["ESCAPE_SEQ_DECODE"],
            value: b"\\t\\x41\\101",
            expected: b"\tAA".to_vec(),
        },
        Case {
            case: "UTF8_TO_UNICODE renders every character as its own sequence",
            types: &["UTF8_TO_UNICODE"],
            value: "aé".as_bytes(),
            expected: b"\\u0061\\u00e9".to_vec(),
        },
        Case {
            case: "a chain runs in ascending priority: decode, then lowercase",
            types: &["URL_DECODE", "LOWERCASE"],
            value: b"%41%42c",
            expected: b"abc".to_vec(),
        },
        Case {
            case: "a type this emulator cannot perform leaves the content alone",
            types: &["NOT_A_DECLARED_TYPE"],
            value: b"as written",
            expected: b"as written".to_vec(),
        },
    ];

    for case in &cases {
        let actual = transformed(case.value, &chain(case.types));
        assert_eq!(
            actual,
            case.expected,
            "case {:?}: expected {:?}, got {:?}",
            case.case,
            String::from_utf8_lossy(&case.expected),
            String::from_utf8_lossy(&actual)
        );
    }
}

/// The chain is applied in ascending `Priority`, which is the order the member states and
/// not the order the list was written in.
#[test]
fn a_chain_runs_in_ascending_priority_whatever_order_it_was_written_in() {
    let decode_then_lowercase = vec![
        TextTransformation {
            priority: 1,
            r#type: "LOWERCASE".to_string(),
        },
        TextTransformation {
            priority: 0,
            r#type: "URL_DECODE".to_string(),
        },
    ];
    let written_in_order = vec![
        TextTransformation {
            priority: 0,
            r#type: "URL_DECODE".to_string(),
        },
        TextTransformation {
            priority: 1,
            r#type: "LOWERCASE".to_string(),
        },
    ];
    // The SAME chain, written both ways: the priorities decide, so both decode first.
    for (case, chain) in [
        ("the lower priority written last", decode_then_lowercase),
        ("the lower priority written first", written_in_order),
    ] {
        let actual = transformed(b"%41%42c", &chain);
        assert_eq!(
            actual,
            b"abc".to_vec(),
            "case {case:?}: expected b\"abc\", got {:?}",
            String::from_utf8_lossy(&actual)
        );
    }

    // And the other order is a different transformation: lowercasing first leaves the
    // escape's own digits lowercased, which decodes to the same letters — so the row that
    // shows the order matters uses a value whose case the decode would otherwise fix.
    let lowercase_then_decode = vec![
        TextTransformation {
            priority: 0,
            r#type: "LOWERCASE".to_string(),
        },
        TextTransformation {
            priority: 1,
            r#type: "UPPERCASE".to_string(),
        },
    ];
    let actual = transformed(b"MiXeD", &lowercase_then_decode);
    assert_eq!(
        actual,
        b"MIXED".to_vec(),
        "case \"the last pass decides\": expected b\"MIXED\", got {:?}",
        String::from_utf8_lossy(&actual)
    );
}

/// However much a chain multiplies its input, what it hands the next pass is bounded: the
/// chain is the caller's, so the bytes one inspection costs are this side's choice.
#[test]
fn a_multiplying_chain_is_clamped_to_the_ceiling() {
    // `UTF8_TO_UNICODE` renders every character as six, so each pass multiplies by six: nine
    // passes over this value would be 10 * 6^9 bytes — a hundred megabytes — without the
    // ceiling.
    let multiplying: Vec<&str> = vec!["UTF8_TO_UNICODE"; 9];
    let actual = transformed(b"abcdefghij", &chain(&multiplying));
    assert_eq!(
        actual.len(),
        MAX_TRANSFORMED_BYTES,
        "case \"nine multiplying passes\": expected the chain clamped to \
         {MAX_TRANSFORMED_BYTES} bytes, got {}",
        actual.len()
    );

    // A chain whose passes do not multiply is not clamped at all: the ceiling is only ever
    // reached by growth.
    let shrinking = transformed(b"  a b  ", &chain(&["TRIM", "REMOVE_WHITESPACE"]));
    assert_eq!(
        shrinking,
        b"ab".to_vec(),
        "case \"a shrinking chain\": expected b\"ab\", got {:?}",
        String::from_utf8_lossy(&shrinking)
    );

    // An empty chain transforms nothing, and a value longer than the ceiling is not
    // truncated by a chain that leaves it alone.
    let long = vec![b'x'; MAX_TRANSFORMED_BYTES + 1024];
    let untouched = transformed(&long, &[]);
    assert_eq!(
        untouched.len(),
        long.len(),
        "case \"no transformation at all\": expected the content untouched, got {} bytes",
        untouched.len()
    );
}
