// SPDX-License-Identifier: CC0-1.0

//! The continuation token a paginated listing of this service hands out, and how it tells
//! one it ISSUED from one a caller assembled.
//!
//! A `NextToken` of this service is an OPAQUE HANDLE: one short word in the spelling this
//! service gives an id it assigns ([`crate::state::new_page_token`]), which says nothing at
//! all. The position it names is kept HERE, in the store that issued it, and resolved by
//! looking the handle up — so nothing of the enumeration travels to the client. Three
//! properties follow, and each is what a listing needs:
//!
//! * the token discloses no stored record and no state of this store's — a cursor spelled as
//!   the last NAME on the page puts catalog contents into a value clients log, compare and
//!   pass around, and a cursor serialised into the token puts this store's own bookkeeping
//!   there;
//! * a token this store did not issue names no position at all, so it is refused instead of
//!   silently restarting or skipping an enumeration. That covers a value a caller built, a
//!   value another store issued (another emulator process, a restarted one), and a token
//!   issued for a DIFFERENT listing or a different request scope — a cursor spelled as a
//!   plain name is portable across the databases, catalogs and Regions whose listings
//!   happen to hold that name, which no real continuation token is; and
//! * one position of one listing is one token, however often it is read: a reporting
//!   operation answers a client that reads it twice the same way, so a handle is issued once
//!   per position and handed back again afterwards.
//!
//! What this module adds to a handle is what is this service's own: the SCOPE the position
//! belongs to, and the PAGE SIZE the listing it continues was started with.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

/// What separates the parts of a remembered position from each other: a control character,
/// which no name, id or Region this service's scopes are built from can contain (every
/// catalog, database, table and job name is drawn from `NameString`, whose pattern admits no
/// character below `\u{0020}`).
const CURSOR_SEPARATOR: char = '\u{1e}';

/// What separates the parts of a scope from each other, for the same reason.
const SCOPE_SEPARATOR: char = '\u{1f}';

/// The most positions ONE store remembers it issued a continuation token for.
///
/// CHOSEN, not documented: Glue publishes no lifetime and no ceiling for a continuation
/// token, so this is the emulator's own bound — large enough that every walk a client is in
/// the middle of, over every listing of this service at once, still resolves, and small
/// enough that the positions a long-running process remembers stay bounded. Past it the
/// OLDEST issued position is forgotten first, so a token a client abandoned part way through
/// a walk is what stops being honoured, and the walks in flight are not.
pub const MAX_ISSUED_PAGE_TOKENS: usize = 4_096;

/// The positions one store issued continuation tokens for.
///
/// Two indexes over the same set, because both directions are needed: a listing that reaches
/// a position asks for the token of it, and a continuation that hands a token back asks for
/// the position of that. The queue is the order they were issued in, which is what
/// [`MAX_ISSUED_PAGE_TOKENS`] drops from.
#[derive(Debug, Default)]
struct IssuedPositions {
    /// The position each issued token names, keyed by the token.
    position_of: BTreeMap<String, String>,
    /// The token one position was issued under, keyed by that position.
    token_of: BTreeMap<String, String>,
    /// The tokens in the order they were issued, oldest first.
    issued: VecDeque<String>,
}

impl IssuedPositions {
    /// The token `position` is named by: the one already issued for it, else a fresh handle.
    fn issue(&mut self, position: &str) -> String {
        if let Some(token) = self.token_of.get(position) {
            return token.clone();
        }
        while self.issued.len() >= MAX_ISSUED_PAGE_TOKENS {
            match self.issued.pop_front() {
                Some(oldest) => {
                    if let Some(position) = self.position_of.remove(&oldest) {
                        self.token_of.remove(&position);
                    }
                }
                None => break,
            }
        }
        let token = super::new_page_token();
        self.position_of.insert(token.clone(), position.to_string());
        self.token_of.insert(position.to_string(), token.clone());
        self.issued.push_back(token.clone());
        token
    }
}

/// The positions one store's paginated listings have issued continuation tokens for.
///
/// `Clone`, and a clone shares the positions: a read takes it off its store and goes on to
/// borrow the records it is about to report in the same call, and the token it issues is one
/// the next call resolves. Nothing of what it holds is rendered by its `Debug` beyond the
/// positions themselves, which are this store's own.
#[derive(Clone, Debug, Default)]
pub struct PageTokens {
    /// The positions issued, behind a guard of their own: a listing ISSUES while it holds
    /// nothing but the store's own guard, so the two are never taken in both orders.
    issued: Arc<Mutex<IssuedPositions>>,
}

impl PageTokens {
    /// A store that has issued no token yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The token this store names `position` by, issuing one if it has not already.
    fn issue(&self, position: &str) -> String {
        self.issued
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .issue(position)
    }

    /// The position `token` names, or `None` for a value this store did not issue.
    fn position_of(&self, token: &str) -> Option<String> {
        self.issued
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .position_of
            .get(token)
            .cloned()
    }

    /// How many positions this store currently remembers, which is what
    /// [`MAX_ISSUED_PAGE_TOKENS`] bounds.
    #[must_use]
    pub fn issued_positions(&self) -> usize {
        self.issued
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .position_of
            .len()
    }
}

/// The scope a listing's tokens are bound to: the operation that issued them, then the
/// resource whose contents it was enumerating.
///
/// A token is honoured only against the scope it was issued for, so a continuation of one
/// listing can never resume another: `within` names the parts of the request that decide
/// WHICH set is being paged (the catalog and database of a table listing, the Region of a
/// job listing), each as the store keys it.
#[must_use]
pub fn listing_scope(operation: &str, within: &[&str]) -> String {
    let mut scope = String::from(operation);
    for part in within {
        scope.push(SCOPE_SEPARATOR);
        scope.push_str(part);
    }
    scope
}

/// Where one page of a listing resumes: the cursor the next page starts after, and the page
/// size the listing it continues was started with, where that listing named one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePosition {
    /// The position the next page resumes after, as the listing that issued the token spells
    /// its cursors.
    pub cursor: String,
    /// The page size the request that STARTED this listing asked for, or `None` where it
    /// asked for none — so a continuation that names no page size of its own is served pages
    /// of the size the listing has been serving all along.
    pub page_size: Option<i32>,
}

/// The `NextToken` a listing in `scope` hands back for `cursor`, the position the next page
/// resumes from.
///
/// One opaque handle in this service's own spelling, which carries nothing: the position it
/// names stays in the store that issued it. A position already issued for is named by the
/// token it was issued under, so one position of one listing is one token.
#[must_use]
pub fn encode_page_token(tokens: &PageTokens, scope: &str, cursor: &str) -> String {
    encode_page_token_for_page(tokens, scope, cursor, None)
}

/// The same, for a listing whose page SIZE is part of the position: a continuation that names
/// no `MaxResults` of its own is served pages of `page_size`, the size the listing was started
/// with, so the sequence of pages a client walks is the one it asked for.
#[must_use]
pub fn encode_page_token_for_page(
    tokens: &PageTokens,
    scope: &str,
    cursor: &str,
    page_size: Option<i32>,
) -> String {
    let page_size = page_size.map(|size| size.to_string()).unwrap_or_default();
    tokens.issue(&format!(
        "{scope}{CURSOR_SEPARATOR}{page_size}{CURSOR_SEPARATOR}{cursor}"
    ))
}

/// The position `token` names for a listing in `scope`, or `None` for any value this store
/// does not honour: a value it never issued, one issued for another listing or another
/// resource, and one it no longer remembers ([`MAX_ISSUED_PAGE_TOKENS`]).
#[must_use]
pub fn decode_page_token(tokens: &PageTokens, scope: &str, token: &str) -> Option<String> {
    decode_page_position(tokens, scope, token).map(|position| position.cursor)
}

/// The same, answering the page size the position carries beside the cursor — for a listing
/// that serves a continuation naming no `MaxResults` the page size the listing was started
/// with.
#[must_use]
pub fn decode_page_position(
    tokens: &PageTokens,
    scope: &str,
    token: &str,
) -> Option<PagePosition> {
    let issued = tokens.position_of(token)?;
    let mut parts = issued.splitn(3, CURSOR_SEPARATOR);
    let issued_scope = parts.next()?;
    let page_size = parts.next()?;
    let cursor = parts.next()?;
    if issued_scope != scope {
        return None;
    }
    Some(PagePosition {
        cursor: cursor.to_string(),
        page_size: page_size.parse().ok(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cursor is named by the token the store issued for it, and by nothing else: the same
    /// token read under another scope, a token another store issued, and a value a caller
    /// assembled all name no position.
    #[test]
    fn a_cursor_resolves_only_under_the_store_and_the_scope_that_issued_its_token() {
        let tokens = PageTokens::new();
        let another_store = PageTokens::new();
        let scope = listing_scope("GetTables", &["123456789012", "sales"]);
        let other_scopes = [
            listing_scope("GetTables", &["123456789012", "marketing"]),
            listing_scope("GetTables", &["210987654321", "sales"]),
            listing_scope("GetTables", &["123456789012"]),
            listing_scope("ListJobs", &["123456789012", "sales"]),
        ];

        // Cursors spanning the positions a listing of this service names: a short name, a
        // long one, one holding the separators themselves, and the empty position.
        for cursor in ["", "a", "cloudfront_access_logs", "a\u{1f}b\u{1e}c"] {
            let token = encode_page_token(&tokens, &scope, cursor);
            assert_eq!(
                decode_page_token(&tokens, &scope, &token).as_deref(),
                Some(cursor),
                "case {cursor:?}: an issued token must name its own cursor"
            );
            // One position of one listing is one token, so a read repeated answers the same
            // way.
            assert_eq!(
                encode_page_token(&tokens, &scope, cursor),
                token,
                "case {cursor:?}: one position must be named by one token"
            );
            assert_eq!(
                decode_page_token(&another_store, &scope, &token),
                None,
                "case {cursor:?}: another store must not resolve this token"
            );
            for other in &other_scopes {
                assert_eq!(
                    decode_page_token(&tokens, other, &token),
                    None,
                    "case {cursor:?}: a token issued for {scope:?} must not resolve in \
                     {other:?}"
                );
            }
        }

        // Values a caller could assemble, none of which this store issued.
        for (case, forged) in [
            ("a plain name", "cloudfront_access_logs".to_string()),
            ("empty", String::new()),
            ("not a handle at all", "!!!!".to_string()),
            ("an issued token with its last character dropped", {
                let token = encode_page_token(&tokens, &scope, "a");
                token[..token.len() - 1].to_string()
            }),
            (
                "the shape of an issued token, all zero",
                "0".repeat(encode_page_token(&tokens, &scope, "a").len()),
            ),
        ] {
            assert_eq!(
                decode_page_token(&tokens, &scope, &forged),
                None,
                "case {case}: a value this store did not issue must name no position"
            );
        }
    }

    /// The page size a listing was started with belongs to the position, so a continuation
    /// that names none is served the size the listing has been serving.
    #[test]
    fn a_position_carries_the_page_size_its_listing_was_started_with() {
        let tokens = PageTokens::new();
        let scope = listing_scope("GetTables", &["123456789012", "sales"]);

        // The sizes a catalog getter is started with: the smallest page, one in the middle,
        // the largest it serves, and no page size at all.
        for page_size in [Some(1), Some(42), Some(1_000), None] {
            let token = encode_page_token_for_page(&tokens, &scope, "orders", page_size);
            assert_eq!(
                decode_page_position(&tokens, &scope, &token),
                Some(PagePosition {
                    cursor: "orders".to_string(),
                    page_size,
                }),
                "case {page_size:?}: a token must name the position and the page size it was \
                 issued for"
            );
        }
    }

    /// A token is ONE short opaque handle in this service's own spelling — 32 lowercase
    /// hexadecimal characters, the width an id it assigns is answered in — of one width
    /// whatever the position behind it is, and it discloses neither the resource being paged
    /// nor the position it stopped at.
    #[test]
    fn a_token_is_one_short_opaque_handle_that_discloses_nothing() {
        /// How many characters a value has to be before finding it inside a handle says
        /// anything: a short run of hexadecimal characters occurs in any rendering by chance,
        /// while a word does not.
        const MEANINGFUL_DISCLOSURE: usize = 4;

        /// How wide a handle this service issues is: see [`crate::state::new_page_token`].
        const HANDLE_WIDTH: usize = 32;

        let tokens = PageTokens::new();
        // The parts a catalog listing's scope and cursor are built from: the catalog id,
        // the database, and the table a page stopped at.
        let catalog_id = "000000000000";
        let database = "sales_warehouse";
        let scope = listing_scope("GetTables", &[catalog_id, database]);

        for cursor in ["", "a", "cloudfront_access_logs", "orders_2026"] {
            let token = encode_page_token(&tokens, &scope, cursor);
            assert_eq!(
                token.chars().count(),
                HANDLE_WIDTH,
                "case {cursor:?}: a token is {HANDLE_WIDTH} characters whatever position it \
                 names, got {token:?}"
            );
            assert!(
                token.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f')),
                "case {cursor:?}: a token is lowercase hexadecimal, got {token:?}"
            );
            for secret in ["GetTables", catalog_id, database, cursor] {
                // A word of several characters cannot appear in a handle by chance, where a
                // single character can.
                if secret.len() < MEANINGFUL_DISCLOSURE {
                    continue;
                }
                assert!(
                    !token.contains(secret),
                    "case {cursor:?}: a token must not disclose {secret:?}, got {token:?}"
                );
            }
        }
    }

    /// The positions one store remembers are BOUNDED: past
    /// [`MAX_ISSUED_PAGE_TOKENS`] the oldest issued position is forgotten, so its token names
    /// no position any more while the ones issued since still do.
    #[test]
    fn the_positions_a_store_remembers_are_bounded() {
        let tokens = PageTokens::new();
        let scope = listing_scope("ListJobs", &["us-east-1"]);

        let oldest = encode_page_token(&tokens, &scope, "job-000000");
        // One position past the bound, so exactly the oldest has to be dropped.
        for position in 1..=MAX_ISSUED_PAGE_TOKENS {
            let _issued = encode_page_token(&tokens, &scope, &format!("job-{position:06}"));
        }
        assert_eq!(
            tokens.issued_positions(),
            MAX_ISSUED_PAGE_TOKENS,
            "the store must remember at most {MAX_ISSUED_PAGE_TOKENS} positions"
        );
        assert_eq!(
            decode_page_token(&tokens, &scope, &oldest),
            None,
            "the oldest issued position must be the one forgotten, but {oldest:?} still \
             resolves"
        );
        let newest = encode_page_token(&tokens, &scope, "job-000001");
        assert_eq!(
            decode_page_token(&tokens, &scope, &newest).as_deref(),
            Some("job-000001"),
            "a position issued since must still resolve"
        );
    }
}
