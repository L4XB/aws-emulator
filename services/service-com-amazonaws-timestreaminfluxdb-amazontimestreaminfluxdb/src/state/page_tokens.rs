// SPDX-License-Identifier: CC0-1.0

//! The continuation tokens this service's paginated listings hand back, and the refusal a
//! `nextToken` no listing of this store minted earns.
//!
//! A `NextToken` is OPAQUE: the position it names travels inside the token, with no page
//! kept on the side to look up, so a listing that reads a position straight out of the
//! value a caller sent honours any value at all — including a token another listing minted,
//! one another process minted, and one a client assembled. What this API documents for such
//! a value is a refusal, not a page: a corrupted or foreign token would otherwise restart a
//! paginating client at some other position, and it would re-read or skip records without
//! ever being told.
//!
//! So the position a token carries is SEALED under a secret this store draws from the
//! system's randomness and never reveals
//! ([`::service_common::page_tokens::PageTokenKey`], held on the state struct) — the shared
//! reading of a continuation token for the whole tree, so this service tells a token it
//! issued from one it did not exactly as every other does. Sealed rather than merely
//! authenticated because the cursor here is a stored record's own id, and a token is opaque
//! in both senses AWS's are: the caller hands it back verbatim, and nothing of the record the
//! position names can be read out of it. Beside the position the token carries the identity
//! of the SEQUENCE it names ([`listing_scope`]): a cursor means a position in one walk under
//! one set of filters, so a token minted for another listing, or for the same listing under
//! another filter, names no position in this one and is refused rather than seeked to.
//!
//! Every paginated listing of this service mints here and reads here
//! ([`listing_page_token`], [`listing_page_cursor`]), so the token FORM, the refusal's class
//! and its one fixed sentence are the same whichever collection a client is paging.

use ::service_common::page_tokens::{
    scope_digest, sealed_page_cursor, sealed_page_token, PageTokenKey,
};

use crate::ops::types::ValidationException;
use crate::state::VALIDATION_EXCEPTION_REASON_FIELD_VALIDATION_FAILED;

/// What a listing states when the `nextToken` it was handed names no position in the
/// sequence it walks: wholly fixed text, naming the member and asking for a value the
/// service itself minted, with nothing of the refused value interpolated.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str =
    "Invalid input for nextToken. Provide a valid nextToken value.";

/// What separates the parts of a sequence's identity, so two scopes built from different
/// parts cannot spell one string: a character none of the parts (an operation name, a
/// Region, a resource id) can carry.
const SCOPE_SEPARATOR: char = '\u{1f}';

/// The identity of the SEQUENCE a listing's cursors name: the operation walked and the
/// filters in force on that walk, in the order the listing applies them.
///
/// A cursor is a position in one walk, so a reader compares the sequence a token was minted
/// for with the sequence of the read replaying it and refuses a token whose sequence is not
/// its own. `filters` are the values the listing narrows by — the Region it is scoped to,
/// the parent resource it was taken under — with an omitted filter passed as the empty
/// string, so a page taken under a filter cannot be resumed without it.
#[must_use]
pub fn listing_scope(operation: &str, filters: &[&str]) -> String {
    let mut scope = String::from(operation);
    for filter in filters {
        scope.push(SCOPE_SEPARATOR);
        scope.push_str(filter);
    }
    scope
}

/// The `nextToken` a listing of `scope` hands back to resume strictly after `cursor`.
///
/// The cursor travels SEALED inside the token under this store's key, behind the digest of
/// the sequence it belongs to, so the value on the wire discloses nothing of the record the
/// position names and is readable only by [`listing_page_cursor`] under the same key.
#[must_use]
pub fn listing_page_token(key: &PageTokenKey, scope: &str, cursor: &str) -> String {
    sealed_page_token(key, &format!("{}{cursor}", scope_digest(scope)))
}

/// The position `token` resumes a listing of `scope` at, or `None` for any value this store
/// did not mint for that very sequence: one it did not seal at all, and one it sealed for
/// another listing or another filter.
#[must_use]
pub fn listing_page_cursor(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let carried = sealed_page_cursor(key, token)?;
    carried
        .strip_prefix(&scope_digest(scope))
        .map(ToOwned::to_owned)
}

/// The refusal a listing answers a `nextToken` it did not mint with: the modelled
/// `ValidationException` (HTTP 400) over [`INVALID_NEXT_TOKEN_MESSAGE`].
///
/// A field of the request is what failed, so the `reason` the model marks required is
/// [`VALIDATION_EXCEPTION_REASON_FIELD_VALIDATION_FAILED`] rather than the catch-all.
#[must_use]
pub fn invalid_next_token() -> ValidationException {
    ValidationException {
        message: INVALID_NEXT_TOKEN_MESSAGE.to_string(),
        reason: VALIDATION_EXCEPTION_REASON_FIELD_VALIDATION_FAILED.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scope standing for one listing's walk.
    fn scope() -> String {
        listing_scope("ListDbBackups", &["us-west-2", ""])
    }

    /// RULE: a token one listing minted names its own position back to that same listing,
    /// whatever the cursor holds.
    ///
    /// The rows span what the rule generalises over: the LENGTH and the character class of
    /// the cursor a listing resumes at — a minted id, a long one, one carrying the scope
    /// separator, and the empty one.
    #[test]
    fn a_minted_token_carries_its_own_cursor_back() {
        let key = PageTokenKey::new();
        let scope = scope();
        for (case, cursor) in [
            ("a minted backup id", "a1b2c3d4e5"),
            ("a cursor at the id length ceiling", &"z".repeat(64)),
            ("a cursor carrying the scope separator", "a\u{1f}b"),
            ("an empty cursor", ""),
        ] {
            let token = listing_page_token(&key, &scope, cursor);
            let read = listing_page_cursor(&key, &scope, &token);
            assert_eq!(
                read.as_deref(),
                Some(cursor),
                "case {case:?}: expected the cursor back, got {read:?}"
            );
            // And the token DISCLOSES nothing of the position: the cursor is sealed rather
            // than merely signed, so a stored id never travels readably on the wire.
            assert!(
                cursor.is_empty() || !token.contains(cursor),
                "case {case:?}: the token must not carry the cursor in the clear, got {token:?}"
            );
        }
    }

    /// RULE: a value this store did not mint for this very sequence names no position —
    /// whether nothing minted it, another store minted it, or it was minted for another
    /// listing or another filter.
    #[test]
    fn a_token_this_sequence_did_not_mint_names_no_position() {
        let key = PageTokenKey::new();
        let other_store = PageTokenKey::new();
        let scope = scope();
        let minted = listing_page_token(&key, &scope, "a1b2c3d4e5");
        let rows: Vec<(&str, String)> = vec![
            ("a token nothing minted", "zzzzzzzzzz".to_string()),
            ("an empty-looking opaque value", "AAAA".to_string()),
            ("a bare cursor, unsealed", "a1b2c3d4e5".to_string()),
            (
                "a token another store minted",
                listing_page_token(&other_store, &scope, "a1b2c3d4e5"),
            ),
            (
                "a token minted for another listing",
                listing_page_token(&key, &listing_scope("ListDbInstances", &[]), "a1b2c3d4e5"),
            ),
            (
                "a token minted under another filter",
                listing_page_token(
                    &key,
                    &listing_scope("ListDbBackups", &["us-west-2", "abc123"]),
                    "a1b2c3d4e5",
                ),
            ),
            (
                "a token minted in another Region",
                listing_page_token(&key, &listing_scope("ListDbBackups", &["eu-west-1", ""]), "a1"),
            ),
            (
                "a minted token with its last character dropped",
                minted[..minted.len() - 1].to_string(),
            ),
        ];
        for (case, token) in rows {
            let read = listing_page_cursor(&key, &scope, &token);
            assert_eq!(
                read, None,
                "case {case:?}: expected no position at all, got {read:?}"
            );
        }
    }

    /// RULE: the refusal such a token earns is the modelled client-input class over the one
    /// fixed sentence, with nothing of the refused value in it.
    #[test]
    fn the_refusal_states_the_one_fixed_sentence() {
        let refusal = invalid_next_token();
        assert_eq!(
            refusal.message, INVALID_NEXT_TOKEN_MESSAGE,
            "case \"a refused nextToken\": unexpected message {:?}",
            refusal.message
        );
        assert_eq!(
            refusal.reason, VALIDATION_EXCEPTION_REASON_FIELD_VALIDATION_FAILED,
            "case \"a refused nextToken\": expected the field-validation reason, got {:?}",
            refusal.reason
        );
    }
}
