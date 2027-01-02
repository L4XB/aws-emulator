// SPDX-License-Identifier: CC0-1.0

//! How EVERY paginated listing of this service cuts a page out of an ordered view, stated
//! once.
//!
//! A listing builds the ordered view its own rules define — which records belong to it,
//! under which filters, in which order — and from there the paging is one rule, the same
//! for a channel, a ban, a moderator, a membership, a message, a channel flow and a
//! sub-channel alike:
//!
//! * a `NextToken` names the LAST row of the previous page AND the VIEW it was issued for,
//!   so the page resumes at the row AFTER the cursor's position in THAT view;
//! * a token no cursor can be read out of is refused as the pagination-token failure it is
//!   ([`PageRefusal::Unresolvable`]), and so is one issued for ANOTHER view of the listing
//!   ([`PageRefusal::FilterParametersChanged`]) — the request asks for a view the token was
//!   not issued under, which is a property of the token presented rather than of the rows;
//!   a token whose row has since LEFT the view it was issued for is refused on the view
//!   ([`PageRefusal::NotInView`]);
//! * a page carries at most the requested number of rows, taken from the resume position;
//! * a `NextToken` comes back exactly while rows remain beyond the page, and it names the
//!   page's own LAST row, so the next call resumes where this one stopped and no row is
//!   repeated or skipped.
//!
//! A cursor alone cannot carry that last promise: one row sits in every view that holds it,
//! at a DIFFERENT position in each, so a token resumed against another view — the same rows
//! in the other order, a different filter, another resource's collection — would resume at a
//! position that view never offered and both repeat and skip rows. That is why a token
//! carries the FINGERPRINT of its own view beside its cursor ([`view_identity`]).
//!
//! What each listing passes in is only what differs: the view, that view's identity, the page
//! size, which field of a row is the cursor, and the noun its refusal names the row with.

use super::{decode_next_token, encode_next_token, NextTokenRefusal};

/// The largest page any listing of this service reports, which is also the page size an
/// omitted `MaxResults` takes.
///
/// Every paginated listing of this model binds its page size to the ONE `MaxResults` shape
/// (`smithy_query(query="shape", shape="MaxResults")`: `range 1..50`), so the bound is
/// stated here once rather than per listing.
pub const MAX_RESULTS_MAX: i32 = 50;

/// How many rows the page a listing reports holds: the `MaxResults` the request carries, or
/// [`MAX_RESULTS_MAX`] when it carries none, so a caller that asks for no size still gets a
/// bounded page.
///
/// A size OUTSIDE the modelled range never reaches a listing — a member whose value breaks
/// its own declared `@range` is refused by the request boundary ahead of every handler — so
/// the only reading left to this layer is what an ABSENT page size means. A value that
/// somehow did arrive is held to the modelled bounds rather than served as an empty page,
/// which is the one answer a page size can take that no `MaxResults` asks for.
pub fn page_size(max_results: Option<i32>) -> usize {
    let bounded = max_results
        .unwrap_or(MAX_RESULTS_MAX)
        .clamp(1, MAX_RESULTS_MAX);
    usize::try_from(bounded).unwrap_or(1)
}

/// One page of an ordered view: the rows to report, and the token the caller resumes with.
#[derive(Debug, PartialEq, Eq)]
pub struct Page<Item> {
    /// The rows this page reports, in the view's own order.
    pub items: Vec<Item>,
    /// The `NextToken` the response carries: `Some` exactly while the view holds rows
    /// beyond this page, naming the page's last row.
    pub next_token: Option<String>,
}

/// Why a presented `NextToken` names no position in the view it was presented to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRefusal {
    /// No cursor could be read out of the token at all: one of the steps of unwrapping it
    /// failed ([`NextTokenRefusal`]), which is the pagination-token refusal
    /// ([`super::pagination_token_exception`]) rather than anything about the view.
    Unresolvable(NextTokenRefusal),
    /// A cursor WAS read, and the token was issued for ANOTHER view of this listing: the
    /// view-selecting members of the request are not the ones it was issued under. The same
    /// pagination-token refusal as [`Self::Unresolvable`], with the reason that says the
    /// request's filters changed ([`super::pagination_filters_changed`]).
    FilterParametersChanged,
    /// A cursor was read, it was issued for THIS view, and the row it names has since left
    /// the view. This service's own client-input refusal, worded with the noun the listing
    /// reports its rows as ([`not_in_view_message`]).
    NotInView(String),
}

/// The page of `view` that `next_token` resumes, at most `page_size` rows long.
///
/// `identity` is what tells this view from every other view of the same listing
/// ([`view_identity`]), `cursor_of` is the field of a row the listing's tokens name — unique
/// within the view, so a cursor names at most one position in it — and `record` is the noun
/// the refusal calls a row ([`not_in_view_message`]). `key` is the issuing store's own key,
/// so a token this store did not seal yields no cursor at all.
pub fn page_of<'cursor, Item: Copy>(
    view: &[Item],
    identity: &str,
    page_size: usize,
    key: ::service_common::page_tokens::PageTokenKey,
    next_token: Option<&str>,
    record: &str,
    cursor_of: impl Fn(Item) -> &'cursor str,
) -> Result<Page<Item>, PageRefusal> {
    let start = match next_token {
        None => 0,
        Some(token) => resume_position(
            &mut view.iter().map(|item| cursor_of(*item)),
            identity,
            key,
            token,
            record,
        )?,
    };

    let items: Vec<Item> = view.iter().skip(start).take(page_size).copied().collect();
    let next_token = (start + items.len() < view.len())
        .then(|| {
            items
                .last()
                .map(|item| encode_next_token(key, &sealed_payload(identity, cursor_of(*item))))
        })
        .flatten();
    Ok(Page { items, next_token })
}

/// The index the page resumes at, or why `token` resumes nothing — the whole TOKEN half of
/// the rule, over the view's cursors alone.
///
/// Not generic over the kind of row a listing pages, so every listing shares one compiled
/// copy of it rather than one per row type; what each listing hands in is its cursors in the
/// view's own order.
fn resume_position(
    cursors: &mut dyn Iterator<Item = &str>,
    identity: &str,
    key: ::service_common::page_tokens::PageTokenKey,
    token: &str,
    record: &str,
) -> Result<usize, PageRefusal> {
    let sealed = decode_next_token(key, token).map_err(PageRefusal::Unresolvable)?;
    // A payload this store sealed always splits back into the two values it was sealed
    // from; one that does not is no payload of this store's.
    let (issued_for, cursor) =
        split_sealed(&sealed).ok_or(PageRefusal::Unresolvable(NextTokenRefusal::Decryption))?;
    // A token this store DID seal that names no position in THIS view is a different
    // failure from the three steps of unwrapping one: it is refused on the view rather than
    // reported as a payload that failed to open. It names no position here either when the
    // row it carries has left the view, or when the request asks for another view
    // altogether — in which case the same row sits somewhere else in it, and resuming after
    // it is exactly what repeats and skips rows.
    if issued_for != view_fingerprint(identity) {
        return Err(PageRefusal::FilterParametersChanged);
    }
    for (position, candidate) in cursors.enumerate() {
        if candidate == cursor {
            return Ok(position + 1);
        }
    }
    Err(PageRefusal::NotInView(not_in_view_message(record)))
}

/// Order `view` by the cursor its rows are named by — the order every listing whose rows have
/// no order of their own pages in, since a cursor is unique within the view and so makes
/// successive pages agree.
///
/// The ordering itself runs over the cursors and their positions alone ([`sort_cursors`]), so
/// every listing shares one compiled copy of the sort rather than one per row type.
pub fn ordered_by_cursor<'cursor, Item: Copy>(
    view: &mut Vec<Item>,
    cursor_of: impl Fn(Item) -> &'cursor str,
) {
    let mut order: Vec<(&str, usize)> = view
        .iter()
        .enumerate()
        .map(|(position, item)| (cursor_of(*item), position))
        .collect();
    sort_cursors(&mut order);
    let ordered: Vec<Item> = order
        .iter()
        .filter_map(|(_, position)| view.get(*position).copied())
        .collect();
    *view = ordered;
}

/// Order cursors ascending, each beside the position it was read from. Not generic, so it is
/// compiled once for every listing ([`ordered_by_cursor`]); unstable because a cursor is
/// unique within a view, so no two entries compare equal.
fn sort_cursors(order: &mut [(&str, usize)]) {
    order.sort_unstable();
}

/// The identity of ONE ordered view of a listing: the request members that decide which rows
/// the view holds and in which order, rendered so that no two different member lists render
/// the same. What a token carries is this rendering's fingerprint, so the view a token was
/// issued for can be told from the view it is presented to without the token carrying any of
/// the request back out.
///
/// A present member is rendered with its byte length ahead of it, so a request can never
/// spell another request's identity by splitting a value differently, and an ABSENT member
/// (`None`) renders as itself — an omitted filter is a different view from one carrying any
/// value, including the empty one. A listing whose view the request shapes in a nested way
/// renders each part with this same function and hands the parts back in, which stays
/// unambiguous for the same reason.
pub fn view_identity(members: &[Option<&str>]) -> String {
    let mut identity = String::new();
    for member in members {
        match member {
            Some(value) => {
                identity.push_str(&value.len().to_string());
                identity.push(':');
                identity.push_str(value);
            }
            // A length is always written as digits, so no present member can render as this.
            None => identity.push('-'),
        }
    }
    identity
}

/// The payload a `NextToken` seals: the FINGERPRINT of the view the token was issued for,
/// then the cursor.
///
/// The fingerprint is a fixed width, so the two come apart again exactly as they went in
/// whatever either contains, and a token stays the same size however long the ARNs and
/// filters that shape the view are — well inside `NextToken`'s modelled 2048 characters.
/// Nothing of the request is recoverable from it either, which a continuation token has no
/// business carrying back out.
fn sealed_payload(identity: &str, cursor: &str) -> String {
    format!("{}{cursor}", view_fingerprint(identity))
}

/// The fixed-width fingerprint of a view identity: this service's one request fingerprint
/// ([`super::request_fingerprint`]), which is what a sealed payload carries and what a
/// presented token's own half is compared with.
fn view_fingerprint(identity: &str) -> String {
    super::request_fingerprint(identity)
}

/// How many characters of view fingerprint a sealed payload begins with: one SHA-256 digest,
/// hex ([`view_fingerprint`]).
const VIEW_FINGERPRINT_CHARS: usize = 64;

/// The view fingerprint and the cursor a sealed payload carries, or `None` for a payload that
/// is not one [`sealed_payload`] wrote.
fn split_sealed(sealed: &str) -> Option<(&str, &str)> {
    sealed.split_at_checked(VIEW_FINGERPRINT_CHARS)
}

/// The `Message` a `NextToken` whose cursor this view no longer holds is refused with,
/// beside this service's own client-input error.
///
/// One sentence for every listing, naming the row with the noun that listing reports —
/// a channel, a ban, a moderator, a membership, a message, a channel flow, a sub-channel.
pub fn not_in_view_message(record: &str) -> String {
    format!("NextToken does not resume this view: the {record} it names is no longer in it")
}

/// The error a listing answers a [`PageRefusal`] with, in that listing's own error channel.
///
/// Which error each refusal is does not depend on the operation. A token this service will
/// not resume AS A TOKEN — one no cursor can be read out of, and one issued for another view
/// of the listing — is the framework-level pagination-token refusal (HTTP 400,
/// `ValidationException`), naming the operation AS INVOKED and the reason the token resumes
/// nothing: the step that failed to open it
/// ([`super::pagination_token_exception`]), or that the request's filters are not the ones
/// it was issued under ([`super::pagination_filters_changed`]). A token that WAS issued for
/// this view and whose row has left it is the modelled client-input error the operation
/// declares instead. Only that last one is operation-specific — each operation's modelled
/// `BadRequestException` lives in its own error enum — so the call site hands in the one
/// function that builds it and the mapping itself is stated here once.
pub fn page_refusal_error<E>(
    operation: &str,
    refusal: PageRefusal,
    bad_request: impl FnOnce(String) -> crate::scaffolded::Scaffolded<E>,
) -> crate::scaffolded::Scaffolded<E> {
    match refusal {
        PageRefusal::Unresolvable(refusal) => crate::scaffolded::Scaffolded::validation(
            super::pagination_token_exception(operation, &refusal),
        ),
        PageRefusal::FilterParametersChanged => crate::scaffolded::Scaffolded::validation(
            super::pagination_filters_changed(operation),
        ),
        PageRefusal::NotInView(message) => bad_request(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key every case below pages under: one store's own.
    fn key() -> ::service_common::page_tokens::PageTokenKey {
        ::service_common::page_tokens::PageTokenKey::new()
    }

    /// The identity of the ONE view most cases below page: a listing whose view the request
    /// shapes in no way at all still has an identity, and it is the same one every time.
    fn identity() -> String {
        view_identity(&[Some("rows")])
    }

    /// RULE: the page size a listing reports is the `MaxResults` the request carries, and
    /// the modelled maximum when it carries none — the one reading every paginated listing
    /// of this service shares.
    ///
    /// The cases span the sizes a request can carry inside the modelled range: both
    /// published bounds, a size between them, and the absent member.
    #[test]
    fn an_absent_page_size_takes_the_modelled_maximum() {
        // (the case, what the request carried, the rows the page then holds)
        let cases: [(&str, Option<i32>, usize); 4] = [
            ("absent", None, MAX_RESULTS_MAX as usize),
            ("the modelled minimum", Some(1), 1),
            ("between the bounds", Some(25), 25),
            (
                "the modelled maximum",
                Some(MAX_RESULTS_MAX),
                MAX_RESULTS_MAX as usize,
            ),
        ];
        for (case, carried, expected) in cases {
            let reported = page_size(carried);
            assert_eq!(
                reported, expected,
                "case {case}: expected a page of {expected} rows, got {reported}"
            );
        }
    }

    /// RULE: walking a view page by page under the tokens it hands out reports the whole
    /// view exactly once, in the view's own order, whatever the page size — and the last
    /// page, and only the last page, carries no `NextToken`.
    ///
    /// The cases span the sizes that divide a view differently (one row at a time, a size
    /// that divides it exactly, one that leaves a partial page, the whole view, and one
    /// past its length) against views of every length from empty up to more rows than the
    /// largest page holds.
    #[test]
    fn walking_the_pages_of_a_view_reports_it_once_in_order() {
        let key = key();
        for rows in 0..=7_usize {
            let view: Vec<&str> = ["a", "b", "c", "d", "e", "f", "g"][..rows].to_vec();
            for page_size in [1_usize, 2, 3, 7, 50] {
                let case = format!("{rows} rows at page size {page_size}");
                let mut walked: Vec<&str> = Vec::new();
                let mut token: Option<String> = None;
                loop {
                    let page = page_of(
                        &view,
                        &identity(),
                        page_size,
                        key,
                        token.as_deref(),
                        "row",
                        |row| row,
                    )
                    .unwrap_or_else(|refusal| {
                        panic!("case {case}: expected a page, got {refusal:?}")
                    });
                    assert!(
                        page.items.len() <= page_size,
                        "case {case}: a page holds at most {page_size} rows, got {:?}",
                        page.items
                    );
                    walked.extend(page.items.iter().copied());
                    match page.next_token {
                        Some(next) => {
                            assert!(
                                walked.len() < view.len(),
                                "case {case}: a NextToken comes back only while rows remain, \
                                 got {walked:?}"
                            );
                            token = Some(next);
                        }
                        None => break,
                    }
                }
                assert_eq!(
                    walked, view,
                    "case {case}: walking the pages must report the whole view, in its own order"
                );
            }
        }
    }

    /// RULE: a token names the position AFTER the row it carries, so a cursor the view no
    /// longer holds resumes nothing and is refused on the view, while a value this store
    /// never sealed yields no cursor at all.
    #[test]
    fn a_token_that_names_no_position_in_the_view_is_refused() {
        let key = key();
        let view: Vec<&str> = vec!["a", "b", "c"];
        let first = page_of(&view, &identity(), 1, key, None, "row", |row| row)
            .unwrap_or_else(|refusal| panic!("expected a first page, got {refusal:?}"));
        let issued = first
            .next_token
            .clone()
            .unwrap_or_else(|| panic!("a partial view hands out a NextToken, got {first:?}"));

        // The same token against a view the row it names has left: refused on the view,
        // with the noun this listing calls its rows.
        let shrunk: Vec<&str> = vec!["b", "c"];
        assert_eq!(
            page_of(&shrunk, &identity(), 1, key, Some(&issued), "row", |row| row),
            Err(PageRefusal::NotInView(not_in_view_message("row"))),
            "case a cursor the view no longer holds: expected the view refusal"
        );

        // A value no store sealed: no cursor at all, reported as the step that failed.
        for (case, token, refusal) in [
            (
                "characters outside the token encoding",
                "!!!!",
                NextTokenRefusal::Decoding,
            ),
            (
                "a length no whole base64 group comes out of",
                "A",
                NextTokenRefusal::Decoding,
            ),
            (
                "a decoded value too short to carry a schema version",
                "AA==",
                NextTokenRefusal::NoSchemaVersion,
            ),
            (
                "an envelope schema this service never issues",
                "enp6",
                NextTokenRefusal::WrappingSchema(31354),
            ),
        ] {
            assert_eq!(
                page_of(&view, &identity(), 1, key, Some(token), "row", |row| row),
                Err(PageRefusal::Unresolvable(refusal)),
                "case {case}: expected the pagination-token refusal"
            );
        }
    }

    /// RULE: every paginated listing refuses a `NextToken` it reads no cursor out of with
    /// one sentence — the operation the token was presented to, then the STEP of reading it
    /// back that failed — and a value nothing decodes out of at all failed at the DECODE,
    /// which is what its refusal states, distinct from a value that DID decode and carried no
    /// schema version, one under a foreign envelope, and one whose sealed payload does not
    /// open. The token itself never travels in the sentence.
    ///
    /// The rows differ along the FORM of the presented value — characters outside the
    /// encoding, a length no whole group comes out of, caller-assembled text, a decoded value
    /// shorter than the schema version, a foreign envelope, and an issued token altered on
    /// the way back — and each is put to two different operations, so a sentence written for
    /// one operation or one form cannot pass.
    #[test]
    fn the_step_of_reading_a_token_back_that_failed_is_what_the_refusal_states() {
        let key = key();
        let view: Vec<&str> = vec!["a", "b", "c"];
        let first = page_of(&view, &identity(), 1, key, None, "row", |row| row)
            .unwrap_or_else(|refusal| panic!("expected a first page, got {refusal:?}"));
        let issued = first
            .next_token
            .clone()
            .unwrap_or_else(|| panic!("a partial view hands out a NextToken, got {first:?}"));
        // The issued token with its last eight characters replaced: still the encoding, at
        // the same length and under this service's own envelope, so only the sealed payload
        // behind it fails to open.
        let altered = format!("{}AAAAAAAA", &issued[..issued.len() - 8]);

        // (case, the value presented, the reason clause the refusal owes it)
        let rows: Vec<(&str, String, &str)> = vec![
            (
                "characters outside the token encoding",
                "not a token!".to_string(),
                "decoding error; possible tampering detected",
            ),
            (
                "a length no whole base64 group comes out of",
                "A".to_string(),
                "decoding error; possible tampering detected",
            ),
            (
                "caller-assembled text whose length leaves a lone character",
                "unissued-00000000000000000000000000000000".to_string(),
                "decoding error; possible tampering detected",
            ),
            (
                // base64 of the single byte 0x00: one byte short of a schema version.
                "a decoded value too short to carry a schema version",
                "AA==".to_string(),
                "invalid payload (no encryption schema version)",
            ),
            (
                // base64 of the three bytes `zzz`, whose leading two read as 0x7a7a.
                "an envelope schema this service never issues",
                "enp6".to_string(),
                "invalid payload wrapping schema 31354",
            ),
            (
                "a token this service issued, with its tail altered",
                altered,
                "decryption error",
            ),
        ];

        for (case, token, reason) in &rows {
            for operation in ["ListChannelBans", "ListSubChannels"] {
                let refusal = page_of(&view, &identity(), 1, key, Some(token), "row", |row| row)
                    .err()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a refusal for {token:?}"));
                let PageRefusal::Unresolvable(refusal) = refusal else {
                    panic!("case {case:?}: expected the pagination-token refusal, got {refusal:?}");
                };
                let stated = crate::state::pagination_token_exception(operation, &refusal);
                let expected = format!(
                    "Pagination token exception in operation '{operation}': {reason}"
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?} at {operation}: expected {expected:?}, got {stated:?}"
                );
                assert!(
                    !stated.contains(token.as_str()),
                    "case {case:?} at {operation}: the token itself must not travel in the \
                     sentence, got {stated:?}"
                );
            }
        }
    }

    /// RULE: a token resumes only the view it was ISSUED for, so one presented to any other
    /// view of the same listing is refused on the view instead of resuming at a position
    /// that view never offered — however the two views differ, and even when the row the
    /// token names is in both of them.
    ///
    /// The cases span the ways one listing's views differ: the same rows in the other order,
    /// a narrower and a wider row set under a filter, and the same filter over another
    /// resource's collection.
    #[test]
    fn a_token_is_refused_by_every_view_but_the_one_it_was_issued_for() {
        let key = key();
        let rows: Vec<&str> = vec!["a", "b", "c", "d"];
        let reversed: Vec<&str> = rows.iter().copied().rev().collect();
        // (the case, the view, its identity) — the cursor "b" sits in every one of them.
        let views: [(&str, Vec<&str>, String); 4] = [
            (
                "ascending",
                rows.clone(),
                view_identity(&[Some("hub"), Some("ASCENDING"), None]),
            ),
            (
                "descending",
                reversed,
                view_identity(&[Some("hub"), Some("DESCENDING"), None]),
            ),
            (
                "filtered",
                vec!["a", "b", "c"],
                view_identity(&[Some("hub"), Some("ASCENDING"), Some("c")]),
            ),
            (
                "another collection",
                rows.clone(),
                view_identity(&[Some("other"), Some("ASCENDING"), None]),
            ),
        ];

        for (issuing, view, identity) in &views {
            let first = page_of(view, identity, 2, key, None, "row", |row| row)
                .unwrap_or_else(|refusal| panic!("case {issuing}: expected a page, got {refusal:?}"));
            let token = first.next_token.clone().unwrap_or_else(|| {
                panic!("case {issuing}: a partial view hands out a NextToken, got {first:?}")
            });

            for (presented, other_view, other_identity) in &views {
                let resumed = page_of(other_view, other_identity, 2, key, Some(&token), "row", |row| row);
                if presented == issuing {
                    // The view the token WAS issued for resumes it, after the row it names.
                    let page = resumed.unwrap_or_else(|refusal| {
                        panic!("case {issuing} resumed by itself: expected a page, got {refusal:?}")
                    });
                    assert_eq!(
                        page.items,
                        view.iter().copied().skip(2).take(2).collect::<Vec<&str>>(),
                        "case {issuing} resumed by itself: the page must resume after the row \
                         the token names"
                    );
                } else {
                    assert_eq!(
                        resumed,
                        Err(PageRefusal::FilterParametersChanged),
                        "case a {issuing} token presented to the {presented} view: expected the \
                         changed-filters refusal, got {resumed:?}"
                    );
                }
            }
        }
    }

    /// RULE: ordering a view by its cursor puts its rows in ascending cursor order and keeps
    /// every row, whatever order they arrived in — the order a listing whose rows have no
    /// order of their own pages in.
    #[test]
    fn ordering_a_view_by_its_cursor_sorts_it_and_keeps_every_row() {
        // (the case, the rows as the store hands them out) — spanning an empty view, one
        // row, an already-ordered view, a reversed one and an arbitrary order.
        let cases: [(&str, Vec<&str>); 5] = [
            ("empty", Vec::new()),
            ("one row", vec!["b"]),
            ("already ordered", vec!["a", "b", "c"]),
            ("reversed", vec!["c", "b", "a"]),
            ("arbitrary", vec!["b", "d", "a", "c"]),
        ];
        for (case, rows) in &cases {
            let mut view = rows.clone();
            ordered_by_cursor(&mut view, |row| row);
            let mut expected = rows.clone();
            expected.sort_unstable();
            assert_eq!(
                view, expected,
                "case {case}: ordering by the cursor must sort the view and keep every row"
            );
        }
    }

    /// RULE: two different member lists never render the same view identity, so no request
    /// can spell another request's view — not by splitting a value differently, and not by
    /// sending an empty value where another omits the member.
    #[test]
    fn every_distinct_member_list_renders_its_own_view_identity() {
        let lists: [(&str, Vec<Option<&str>>); 6] = [
            ("one value", vec![Some("ab")]),
            ("the same characters, split", vec![Some("a"), Some("b")]),
            ("an absent member", vec![None]),
            ("an empty member", vec![Some("")]),
            ("an absent member beside a value", vec![Some("a"), None]),
            ("a value beside an absent member", vec![None, Some("a")]),
        ];
        for (case, members) in &lists {
            for (other_case, other_members) in &lists {
                let rendered = view_identity(members);
                let other = view_identity(other_members);
                assert_eq!(
                    rendered == other,
                    case == other_case,
                    "case {case} against {other_case}: identities must differ exactly while the \
                     member lists do, got {rendered:?} and {other:?}"
                );
            }
        }
    }
}
