// SPDX-License-Identifier: CC0-1.0

//! How a function URL's CORS settings are STORED, which is what every read of the
//! configuration serves.
//!
//! A `Cors` holds two collections of HTTP HEADER NAMES — `AllowHeaders`, "the HTTP headers
//! that origins can include in requests to your function URL", and `ExposeHeaders`, "the HTTP
//! headers in your function response that you want to expose to origins that call your
//! function URL" — and both target the same shape
//! (`smithy_query(query="shape", shape="HeadersList")`: `@length(0..100)`, member `Header`
//! `@length(0..1024)`, `@pattern(".*")`). The model places no case constraint on a member, so
//! which SPELLING of a name is stored is recorded behavior: a header name is
//! case-insensitive (RFC 9110 §5.1), and the configuration keeps the one canonical spelling
//! of it, in lower case, whatever case the write stated.
//!
//! Every other member of a `Cors` is stored exactly as written: `AllowOrigins` holds origins,
//! whose scheme and host are case-insensitive but whose path is not, `AllowMethods` holds
//! methods, which are case-SENSITIVE (RFC 9110 §9.1), and the rest are not strings at all.
//! So the normalization here is the two header-name collections and nothing else.
//!
//! It happens on the WRITE ([`stored_cors`], called by the create and the update of a
//! function URL configuration), so the stored configuration is the normalized one and every
//! read path — the write's own answer, `GetFunctionUrlConfig`, `ListFunctionUrlConfigs`, and
//! the CORS answer the data plane decorates a response with — serves it without normalizing
//! again.

use super::*;

/// The `Cors` a write PERSISTS for `stated`: its header-name collections lower-cased
/// ([`lowercased_header_names`]), every other member as written.
///
/// Element for element and in the same order: the collection a caller stated is the
/// collection it reads back, with each name in its canonical spelling, and a collection the
/// request left out stays absent rather than being stored empty.
#[must_use]
pub fn stored_cors(stated: &Cors) -> Cors {
    Cors {
        allow_credentials: stated.allow_credentials,
        allow_headers: lowercased_header_names(stated.allow_headers.as_deref()),
        allow_methods: stated.allow_methods.clone(),
        allow_origins: stated.allow_origins.clone(),
        expose_headers: lowercased_header_names(stated.expose_headers.as_deref()),
        max_age: stated.max_age,
    }
}

/// The same `Cors` for a configuration a request STATED one for, and `None` for one it did
/// not: an update that names no `Cors` leaves the stored settings alone, which is a different
/// statement from an empty one.
#[must_use]
pub fn stored_cors_of(stated: Option<&Cors>) -> Option<Cors> {
    stated.map(stored_cors)
}

/// One collection of header names as it is stored: each name lower-cased, in the order it was
/// stated.
///
/// ASCII lower-casing, because a header name is an ASCII token (RFC 9110 §5.6.2): a byte
/// outside ASCII is no part of a name and travels on unchanged rather than being folded under
/// some locale's rules.
fn lowercased_header_names(stated: Option<&[String]>) -> Option<Vec<String>> {
    stated.map(|names| names.iter().map(|name| name.to_ascii_lowercase()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the case, the collection as a write stated it, and the collection stored.
    type HeaderRow<'r> = (&'r str, Option<&'r [&'r str]>, Option<&'r [&'r str]>);

    /// A collection of header names as a `Cors` member holds one.
    fn names(values: Option<&[&str]>) -> Option<Vec<String>> {
        values.map(|values| values.iter().map(|value| (*value).to_string()).collect())
    }

    /// The rows every header-name collection is stored over, spanning what the rule
    /// generalises over: the case of each name, the number of names, their order, the names
    /// of the headers the member's own documentation gives as examples, a name already
    /// canonical, an empty collection, an empty name, a name carrying bytes no header name is
    /// made of, and a collection a write left out.
    fn header_rows() -> Vec<HeaderRow<'static>> {
        vec![
            (
                "mixed-case names, in the order they were stated",
                Some(&["X-Expose-000", "X-Expose-001", "X-Expose-002"]),
                Some(&["x-expose-000", "x-expose-001", "x-expose-002"]),
            ),
            (
                // The three examples `Cors$AllowHeaders` and `Cors$ExposeHeaders` give:
                // "For example: Date, Keep-Alive, X-Custom-Header"
                // (smithy_query(query="shape", shape="Cors")).
                "the names the member's own documentation gives as examples",
                Some(&["Date", "Keep-Alive", "X-Custom-Header"]),
                Some(&["date", "keep-alive", "x-custom-header"]),
            ),
            (
                "names already in their canonical spelling",
                Some(&["content-type", "etag"]),
                Some(&["content-type", "etag"]),
            ),
            (
                "an upper-case name on its own",
                Some(&["CONTENT-LENGTH"]),
                Some(&["content-length"]),
            ),
            (
                "the same name stated twice in two spellings, kept element for element",
                Some(&["X-Twice", "x-twice"]),
                Some(&["x-twice", "x-twice"]),
            ),
            ("a collection stated empty", Some(&[]), Some(&[])),
            (
                "an empty name, which the member's length floor of 0 admits",
                Some(&[""]),
                Some(&[""]),
            ),
            (
                "a name carrying bytes no ASCII header name is made of",
                Some(&["X-Ünicode-Header"]),
                Some(&["x-Ünicode-header"]),
            ),
            ("a collection the write left out", None, None),
        ]
    }

    /// RULE: a function URL's CORS header-name collections are stored with each name
    /// lower-cased, element for element and in the order stated.
    #[test]
    fn a_stored_cors_holds_its_header_names_in_lower_case() {
        for (case, stated, expected) in header_rows() {
            let normalized = stored_cors(&Cors {
                allow_headers: names(stated),
                expose_headers: names(stated),
                ..Cors::default()
            });
            let expected = names(expected);
            assert_eq!(
                normalized.expose_headers, expected,
                "case {case:?}: expected ExposeHeaders {expected:?}, got {:?}",
                normalized.expose_headers
            );
            assert_eq!(
                normalized.allow_headers, expected,
                "case {case:?}: expected AllowHeaders {expected:?}, got {:?}",
                normalized.allow_headers
            );
        }
    }

    /// RULE: every member of a `Cors` that is not a collection of header names is stored
    /// exactly as it was stated — a method's case included, because a method is
    /// case-sensitive.
    #[test]
    fn every_other_cors_member_is_stored_as_stated() {
        let stated = Cors {
            allow_credentials: Some(true),
            allow_headers: None,
            allow_methods: names(Some(&["GET", "post", "*"])),
            allow_origins: names(Some(&["https://Example.test/Path", "*"])),
            expose_headers: None,
            max_age: Some(86_400),
        };
        let normalized = stored_cors(&stated);
        assert_eq!(
            normalized.allow_methods, stated.allow_methods,
            "case \"the methods a write stated\": expected {:?}, got {:?}",
            stated.allow_methods, normalized.allow_methods
        );
        assert_eq!(
            normalized.allow_origins, stated.allow_origins,
            "case \"the origins a write stated\": expected {:?}, got {:?}",
            stated.allow_origins, normalized.allow_origins
        );
        assert_eq!(
            normalized.allow_credentials, stated.allow_credentials,
            "case \"the credentials permission a write stated\": expected {:?}, got {:?}",
            stated.allow_credentials, normalized.allow_credentials
        );
        assert_eq!(
            normalized.max_age, stated.max_age,
            "case \"the max age a write stated\": expected {:?}, got {:?}",
            stated.max_age, normalized.max_age
        );
    }

    /// RULE: a write that states NO `Cors` stores none, and one that states an empty `Cors`
    /// stores an empty one — the two are different statements.
    #[test]
    fn a_cors_a_write_left_out_is_not_stored_as_an_empty_one() {
        assert!(
            stored_cors_of(None).is_none(),
            "case \"a write that stated no Cors\": expected no stored settings, got {:?}",
            stored_cors_of(None)
        );
        let empty = Cors::default();
        let stored = stored_cors_of(Some(&empty));
        assert!(
            stored
                .as_ref()
                .is_some_and(|cors| cors.expose_headers.is_none() && cors.allow_headers.is_none()),
            "case \"a write that stated an empty Cors\": expected empty stored settings, got \
             {stored:?}"
        );
    }
}
