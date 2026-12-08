// SPDX-License-Identifier: CC0-1.0

//! PAGE TOKENS: what a `nextToken` of this service is bound to, and how each paginated
//! operation refuses one it did not issue.
//!
//! # A token is bound to the listing that issued it
//!
//! A pagination token is only meaningful for an otherwise identical request, so a token this
//! service hands out carries the position AND the listing it was computed over: the resource
//! the page was read from and the criteria that selected it ([`page_scope`]). A token
//! replayed against another selection — a different metadata filter, another session, another
//! container — resumes nothing, because the offset it carries indexes a list that was never
//! described; it is refused rather than served from a page computed for something else.
//!
//! The binding is done by composing the token's KIND
//! ([`super::encode_next_token`] keys a token by it), so a listing that narrows nothing is
//! bound to its resource alone and nothing else about the coding changes.
//!
//! # Each operation refuses in its OWN words
//!
//! The refusal is not one sentence service-wide: each operation publishes the error class it
//! models for an unusable token and the sentence AWS answers with. RECORDED, by surface:
//!
//! * the memory container's ACTORS and SESSIONS listings — `InvalidInputException` with
//!   [`MEMORY_INDEX_PAGE_TOKEN_MESSAGE`];
//! * a session's EVENTS listing — `ValidationException` with
//!   [`EVENT_PAGE_TOKEN_MESSAGE`];
//! * the memory RECORD listing and the relevance search over records —
//!   `InvalidInputException` with [`MEMORY_RECORD_PAGE_TOKEN_MESSAGE`];
//! * the EVALUATION surface's listings — `ValidationException` with
//!   [`EVALUATION_PAGE_TOKEN_MESSAGE`];
//! * the PAYMENTS surface's listings — `ValidationException` with
//!   [`PAYMENT_PAGE_TOKEN_MESSAGE`].
//!
//! An operation whose model declares no `InvalidInputException` cannot answer one, so the
//! class is the one its own model carries; the sentence is the one its surface publishes.
//! The TOOLS surface's session listings (browsers, code interpreters) publish none of their
//! own and model `ValidationException` alone, so they refuse as the plane whose listings
//! they are — with [`EVENT_PAGE_TOKEN_MESSAGE`], the `ValidationException` sentence of this
//! service's own data-plane listings.

/// The sentence the memory container's ACTORS and SESSIONS listings refuse an unusable
/// `nextToken` with, carried by the `InvalidInputException` both of them model.
pub const MEMORY_INDEX_PAGE_TOKEN_MESSAGE: &str = "Invalid next token";

/// The sentence a session's EVENTS listing refuses an unusable `nextToken` with, carried by
/// the `ValidationException` it models. It is the one of these sentences that ends in a full
/// stop, which is how a client tells it from the others.
pub const EVENT_PAGE_TOKEN_MESSAGE: &str = "Invalid next token.";

/// The sentence the memory RECORD listing and the relevance search over records refuse an
/// unusable `nextToken` with, carried by the `InvalidInputException` both of them model.
pub const MEMORY_RECORD_PAGE_TOKEN_MESSAGE: &str = "Provided next token is not valid";

/// The sentence the EVALUATION surface's listings refuse an unusable `nextToken` with,
/// carried by the `ValidationException` they model — the only class they declare for a
/// refused value.
pub const EVALUATION_PAGE_TOKEN_MESSAGE: &str =
    "The provided nextToken is invalid. Use the nextToken value returned by a previous request.";

/// The sentence the PAYMENTS surface's listings refuse an unusable `nextToken` with, carried
/// by the `ValidationException` they model. That surface reports a token it cannot resume as
/// a precondition of its data layer rather than naming the member.
pub const PAYMENT_PAGE_TOKEN_MESSAGE: &str =
    "The request failed a data-layer precondition. Please check your input parameters.";

/// The sentence a session's EVENTS listing refuses a `nextToken` it DID issue, but for
/// another metadata filter, with: a page token carries the criteria it was computed over, so
/// resuming it under a different filter is reported as that disagreement rather than as a
/// token the operation does not know.
pub const EVENT_PAGE_TOKEN_FILTER_MISMATCH_MESSAGE: &str =
    "Initial metadata filter in the token does not match provided metadata filter";

/// The page KIND a listing issues and accepts tokens under: the operation's own `kind`,
/// bound to the listing `scope` the page was computed over.
///
/// `scope` is the parts that SELECT the list — the resource the page is read from and the
/// criteria the request narrowed it by, in a fixed order — mixed into one opaque label by
/// this tree's one stable mixing of parts
/// ([`::service_common::stable_hex_id`]), so the token stays opaque and of bounded length
/// however long the criteria are. A caller that changes any of those parts between pages
/// presents a token of another kind, which the operation refuses.
#[must_use]
pub fn page_scope(kind: &str, scope: &[&str]) -> String {
    format!("{kind}#{}", ::service_common::stable_hex_id(scope))
}

/// What a `nextToken` presented to a listing that binds its CRITERIA separately turns out to
/// be.
///
/// A listing whose refusals tell the two conditions apart — a token it never issued, and one
/// it issued for other criteria — needs the criteria to be a part of the token it can READ
/// back rather than one folded into the kind, which is what [`encode_criteria_next_token`]
/// writes and this reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentedPageToken {
    /// A token this listing issued for THESE criteria: resume at this offset.
    Resumes(usize),
    /// A token this listing issued, for other criteria than the request now states.
    OtherCriteria,
    /// No token this listing issued at all.
    Unissued,
}

/// The page kind a listing that binds its CRITERIA separately issues tokens under: the
/// operation's own `kind` (which already carries the resource the page was read from) with
/// the criteria as one further part.
///
/// A listing passes this to [`super::paginate_with`] and reads a presented token back
/// against it ([`presented_page_token`]), so the two cannot code a token differently.
#[must_use]
pub fn criteria_page_kind(kind: &str, criteria: &[&str]) -> String {
    page_scope(kind, criteria)
}

/// What `token` is to the listing `kind` over `criteria` ([`PresentedPageToken`]).
#[must_use]
pub fn presented_page_token(kind: &str, criteria: &[&str], token: &str) -> PresentedPageToken {
    if let Some(offset) = super::decode_next_token(&criteria_page_kind(kind, criteria), token) {
        return PresentedPageToken::Resumes(offset);
    }
    // A token of this listing carries the kind and then ONE criteria segment, whatever the
    // criteria were; a token that decodes under the kind alone was issued by this listing
    // for criteria other than the ones the request states now.
    let Ok(raw) = ::aws_smithy_types::base64::decode(token) else {
        return PresentedPageToken::Unissued;
    };
    let Ok(text) = String::from_utf8(raw) else {
        return PresentedPageToken::Unissued;
    };
    match text.strip_prefix(kind).and_then(|rest| rest.strip_prefix('#')) {
        Some(rest) if rest.rsplit_once(':').is_some_and(|(_, offset)| offset.parse::<usize>().is_ok()) => {
            PresentedPageToken::OtherCriteria
        }
        _ => PresentedPageToken::Unissued,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{decode_next_token, encode_next_token};
    use super::*;

    /// RULE: a token is accepted only under the very scope that issued it; every other
    /// scope — one differing in the resource, in one criterion, or in the ORDER two
    /// criteria are stated in — is another kind, and the token does not decode under it.
    #[test]
    fn a_token_decodes_only_under_the_scope_that_issued_it() {
        let issued = page_scope("events", &["mem-1", "actor-1", "session-1", "topic=glaze"]);
        let token = encode_next_token(&issued, 7);
        assert_eq!(
            decode_next_token(&issued, &token),
            Some(7),
            "expected the issuing scope to resume at 7, got {:?}",
            decode_next_token(&issued, &token)
        );

        // (case, the scope the token is replayed under)
        let rows = [
            (
                "another criterion",
                page_scope("events", &["mem-1", "actor-1", "session-1", "topic=clay"]),
            ),
            (
                "no criterion at all",
                page_scope("events", &["mem-1", "actor-1", "session-1"]),
            ),
            (
                "another session",
                page_scope("events", &["mem-1", "actor-1", "session-2", "topic=glaze"]),
            ),
            (
                "the same parts in another order",
                page_scope("events", &["actor-1", "mem-1", "session-1", "topic=glaze"]),
            ),
            (
                "another operation's listing",
                page_scope("sessions", &["mem-1", "actor-1", "session-1", "topic=glaze"]),
            ),
        ];
        for (case, replayed) in rows {
            let resumed = decode_next_token(&replayed, &token);
            assert_eq!(
                resumed, None,
                "case {case:?}: expected the token not to decode, got {resumed:?}"
            );
        }
    }

    /// RULE: a token this listing issued for other criteria is told apart from a token it
    /// never issued, so a listing whose refusals differ can word each one.
    #[test]
    fn a_token_of_other_criteria_is_told_from_one_never_issued() {
        let kind = page_scope("events", &["mem-1", "actor-1", "session-1"]);
        let token = encode_next_token(&criteria_page_kind(&kind, &["topic=glaze"]), 7);

        // (case, the criteria the request now states, what the token is to it)
        let rows = [
            (
                "the criteria that issued it",
                vec!["topic=glaze"],
                PresentedPageToken::Resumes(7),
            ),
            (
                "another criterion",
                vec!["topic=clay"],
                PresentedPageToken::OtherCriteria,
            ),
            ("no criteria at all", vec![], PresentedPageToken::OtherCriteria),
        ];
        for (case, criteria, expected) in rows {
            let presented = presented_page_token(&kind, &criteria, &token);
            assert_eq!(
                presented, expected,
                "case {case:?}: expected {expected:?}, got {presented:?}"
            );
        }

        // (case, a token this listing never issued)
        let foreign = [
            ("a token that is not base64", "not a token".to_string()),
            ("base64 that is no cursor", ::aws_smithy_types::base64::encode("hello")),
            (
                "a token of another listing",
                encode_next_token(
                    &criteria_page_kind(
                        &page_scope("sessions", &["mem-1", "actor-1"]),
                        &["topic=glaze"],
                    ),
                    7,
                ),
            ),
            (
                "a token of another session's events",
                encode_next_token(
                    &criteria_page_kind(
                        &page_scope("events", &["mem-1", "actor-1", "session-2"]),
                        &["topic=glaze"],
                    ),
                    7,
                ),
            ),
        ];
        for (case, token) in foreign {
            let presented = presented_page_token(&kind, &["topic=glaze"], &token);
            assert_eq!(
                presented,
                PresentedPageToken::Unissued,
                "case {case:?}: expected Unissued, got {presented:?}"
            );
        }
    }

    /// RULE: the refusal sentences are distinct, so a client can tell which surface refused
    /// its token.
    #[test]
    fn each_surface_publishes_its_own_sentence() {
        let sentences = [
            MEMORY_INDEX_PAGE_TOKEN_MESSAGE,
            EVENT_PAGE_TOKEN_MESSAGE,
            MEMORY_RECORD_PAGE_TOKEN_MESSAGE,
            EVALUATION_PAGE_TOKEN_MESSAGE,
            PAYMENT_PAGE_TOKEN_MESSAGE,
        ];
        for (at, sentence) in sentences.iter().enumerate() {
            assert!(
                !sentence.is_empty(),
                "case the sentence at {at}: expected a sentence, got an empty one"
            );
            let same = sentences
                .iter()
                .filter(|other| *other == sentence)
                .count();
            assert_eq!(
                same, 1,
                "case {sentence:?}: expected it to be published by one surface, got {same}"
            );
        }
    }
}
