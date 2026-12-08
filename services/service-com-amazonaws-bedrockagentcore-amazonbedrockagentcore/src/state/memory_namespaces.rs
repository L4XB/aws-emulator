// SPDX-License-Identifier: CC0-1.0

//! The FORM a memory-record namespace is held and addressed in, for the whole long-term
//! memory record plane.
//!
//! A namespace is a path, and this plane holds one in a single canonical spelling: the path
//! WRAPPED in exactly one leading and one trailing `/` ([`is_wrapped_namespace`]). That one
//! form has two consequences, and both are the same rule read from the two sides of the
//! store:
//!
//! * a namespace a record is STORED under is stored canonically
//!   ([`normalized_namespace`]), whichever spelling the request that wrote it used, so two
//!   writes of one path cannot land under two different namespaces; and
//! * a namespace a request ADDRESSES ONE RECORD by — the `namespace` `@httpQuery` of the
//!   per-record read and delete, and the `namespace` of a batch-delete entry — is taken only
//!   in that canonical form: it names one stored namespace, so a request that states another
//!   spelling of the same path is refused ([`namespace_form_error_message`]) rather than
//!   answered from a namespace it did not name. The refusal is per ENTRY where the operation
//!   reports per-entry outcomes ([`super::memory_record_deletes`]) and a
//!   `ValidationException` for the whole call where it reports one outcome.
//!
//! RECORDED: a record created under a bare path (`kitchen/recipes`) is read back under the
//! wrapped one (`/kitchen/recipes/`), and a delete scoped by a bare path is refused with the
//! sentence here.
//!
//! A namespace a LISTING or a relevance search narrows by is not an address: `namespace`
//! there is a FILTER over the container's records ("the exact namespace to filter memory
//! records by"), and `namespacePath` names a LEVEL rather than one stored key, so both are
//! canonicalised for the comparison ([`normalized_namespace`],
//! [`super::StoredMemoryRecord::under_namespace_path`]) and taken in whichever spelling the
//! request states them. RECORDED: a listing scoped by a path written with one leading `/`
//! and no trailing one is served.

/// The character that separates one level of a namespace from the next, and the one this
/// plane wraps a stored namespace in.
///
/// `Namespace`'s pattern (`^[a-zA-Z0-9/*][a-zA-Z0-9-_/*]*(?::[a-zA-Z0-9-_/*]+)*...$`) admits
/// `/` inside a level-separated path, and the member documented "for hierarchical
/// retrievals" is read against that path, so a level boundary is a `/`.
pub const NAMESPACE_SEPARATOR: char = '/';

/// The `errorCode` a per-record outcome carries for an entry whose `namespace` is stated in
/// a form this plane does not take.
///
/// `MemoryRecordOutput$errorCode` is an integer ("The error code returned when the memory
/// record operation fails", source: smithy_query query="doc" shape="MemoryRecordOutput"
/// member="errorCode"), and the condition it reports is a value the request stated that the
/// service does not accept — the `ValidationException` class, HTTP 400 — so the per-record
/// code is that status. Every per-entry refusal of a memory-record batch is a refused value
/// of that class, so this is the one code they all carry.
pub const MEMORY_RECORD_NAMESPACE_FORM_ERROR_CODE: i32 = 400;

/// How this plane refuses a memory-record LISTING that states no namespace scope at all.
///
/// `ListMemoryRecords` narrows by `namespace` ("the exact namespace") or by `namespacePath`
/// (the hierarchy), and the model marks neither required, but a listing of a container's
/// records is scoped: a request naming neither is refused rather than answered with every
/// record the container holds. Fixed text — it names no value the request carried.
pub const NAMESPACE_SCOPE_REQUIRED_MESSAGE: &str =
    "At least one of 'namespace' or 'namespacePath' must be provided";

/// Whether `namespace` is stated in the form this plane takes: a path WRAPPED in exactly
/// one leading and one trailing `/`.
///
/// `/ledger/` is that form; `ledger`, `/ledger`, `ledger/`, `//ledger/` and `/ledger//` are
/// not, and neither is a lone `/`, which carries no path between its ends. The form is the
/// WRAPPING only: what sits between the two ends is the caller's path, so a separator
/// inside it is deliberately none of this predicate's business.
#[must_use]
pub fn is_wrapped_namespace(namespace: &str) -> bool {
    namespace.len() >= 2
        && namespace.starts_with(NAMESPACE_SEPARATOR)
        && namespace.ends_with(NAMESPACE_SEPARATOR)
        && !namespace.starts_with("//")
        && !namespace.ends_with("//")
}

/// `namespace` in the canonical form this plane holds a namespace in: the path it names,
/// wrapped in exactly one leading and one trailing `/`.
///
/// Already-canonical input is returned unchanged, so normalising twice is normalising once,
/// and a path written with any number of leading or trailing separators names the same
/// namespace. A value with no path between its ends (`/`, `//`, the empty string) names the
/// root, which is the single separator wrapped: `/`.
#[must_use]
pub fn normalized_namespace(namespace: &str) -> String {
    let path = namespace.trim_matches(NAMESPACE_SEPARATOR);
    if path.is_empty() {
        return NAMESPACE_SEPARATOR.to_string();
    }
    format!("{NAMESPACE_SEPARATOR}{path}{NAMESPACE_SEPARATOR}")
}

/// How this plane words a request — or one entry of a batch — whose `namespace` is stated in
/// another form: the namespace IT stated, quoted, and the form to state it in.
///
/// The namespace is the sentence's only variable part — it is what the client has to change
/// — and it is the value as the request spelled it rather than a form the service derived.
#[must_use]
pub fn namespace_form_error_message(namespace: &str) -> String {
    format!("namespace '{namespace}' is not normalized. Use one leading and one trailing '/'.")
}

/// The refusal a per-record read or delete earns when the namespace it addresses is not in
/// the canonical form, and `None` for one that is (or that states no namespace at all, which
/// addresses the record by its id alone).
///
/// The one gate every operation that ADDRESSES a record by namespace asks, so no two of them
/// take a different set of spellings. A listing's namespace filter is not addressed through
/// this: see the module header.
#[must_use]
pub fn namespace_scope_refusal(namespace: Option<&str>) -> Option<String> {
    namespace
        .filter(|namespace| !is_wrapped_namespace(namespace))
        .map(namespace_form_error_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form this plane takes is a path wrapped in exactly one leading and one
    /// trailing `/`; every other form of the same path is not it.
    #[test]
    fn only_a_singly_wrapped_path_is_the_form_this_surface_takes() {
        // (case, the namespace, whether it is the form this surface takes)
        let rows = [
            ("a wrapped single segment", "/ledger/", true),
            ("a wrapped multi-segment path", "/support/facts/actor-1/", true),
            ("a wrapped wildcard", "/support/facts/*/", true),
            ("the shortest wrapped path", "/a/", true),
            ("no wrapping at all", "ledger", false),
            ("a leading slash only", "/ledger", false),
            ("a trailing slash only", "ledger/", false),
            ("two leading slashes", "//ledger/", false),
            ("two trailing slashes", "/ledger//", false),
            ("a lone slash, no path between its ends", "/", false),
            ("two slashes and nothing between them", "//", false),
        ];
        for (case, namespace, expected) in rows {
            let wrapped = is_wrapped_namespace(namespace);
            assert_eq!(
                wrapped, expected,
                "case {case:?}: expected is_wrapped_namespace({namespace:?}) to be {expected}, \
                 got {wrapped}"
            );
        }
    }

    /// RULE: every spelling of one path normalises to the single wrapped form, and the
    /// wrapped form normalises to itself.
    #[test]
    fn every_spelling_of_one_path_normalises_to_the_wrapped_form() {
        // (case, the namespace as stated, the canonical form of it)
        let rows = [
            ("a bare single segment", "ledger", "/ledger/"),
            ("a bare multi-segment path", "kitchen/recipes", "/kitchen/recipes/"),
            ("a leading slash only", "/kitchen/recipes", "/kitchen/recipes/"),
            ("a trailing slash only", "kitchen/recipes/", "/kitchen/recipes/"),
            ("the wrapped form itself", "/kitchen/recipes/", "/kitchen/recipes/"),
            ("repeated separators at the ends", "//kitchen/recipes//", "/kitchen/recipes/"),
            ("a wildcard level", "support/facts/*", "/support/facts/*/"),
            ("a path with a colon in it", "t/tenant-7:facts", "/t/tenant-7:facts/"),
            ("no path between the ends", "/", "/"),
            ("nothing at all", "", "/"),
        ];
        for (case, stated, expected) in rows {
            let normalized = normalized_namespace(stated);
            assert_eq!(
                normalized, expected,
                "case {case:?}: expected {stated:?} to normalise to {expected:?}, got \
                 {normalized:?}"
            );
            let twice = normalized_namespace(&normalized);
            assert_eq!(
                twice, normalized,
                "case {case:?}: normalising twice changed {normalized:?} into {twice:?}"
            );
            assert!(
                is_wrapped_namespace(&normalized) || normalized == "/",
                "case {case:?}: the canonical form {normalized:?} is not the wrapped form"
            );
        }
    }

    /// RULE: a scope stated in another form is refused with the form requirement over the
    /// value as stated; the canonical form, and no scope at all, are not refused.
    #[test]
    fn only_a_scope_outside_the_canonical_form_is_refused() {
        // (case, the scope the request stated, whether it is refused)
        let rows = [
            ("no scope at all", None, false),
            ("the canonical form", Some("/pottery/glazes/"), false),
            ("a bare path", Some("pottery/glazes"), true),
            ("a leading slash only", Some("/pottery/glazes"), true),
            ("a trailing slash only", Some("pottery/glazes/"), true),
        ];
        for (case, scope, refused) in rows {
            let refusal = namespace_scope_refusal(scope);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
            if let (Some(message), Some(scope)) = (refusal, scope) {
                assert!(
                    message.contains(scope),
                    "case {case:?}: expected the message to quote {scope:?}, got {message:?}"
                );
            }
        }
    }
}
