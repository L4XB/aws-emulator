// SPDX-License-Identifier: CC0-1.0

//! The sentence a paginated listing of this service refuses a `nextToken` it never issued
//! with.
//!
//! Every listing here pages with the one cursor [`super::projections`] renders, and every one
//! of them refuses a token that is not such a cursor — a forged one, one issued for another
//! listing, one a caller typed — with the modelled `ValidationException` (HTTP 400) rather
//! than reading it as an empty or a wrong page. WHAT is refused is therefore one rule; the
//! WORDS are not: Amazon Bedrock states this refusal PER API, so the sentence belongs to the
//! operation that answered it and is resolved from the operation's own name here, beside the
//! one sentence the rest of this service's listings state.
//!
//! The refusal is a reading of the request alone: it writes nothing, so a token a page really
//! did hand back is still usable after one.

/// The sentence a listing of this service refuses an unissued `nextToken` with, where its own
/// API states no other.
///
/// RECORDED behaviour, and wholly FIXED text — it carries neither the token the request sent
/// nor the member that carried it: two of this service's listings
/// (`ops/list_guardrails.rs`, `ops/list_automated_reasoning_policies.rs`) are recorded
/// answering exactly this, and it is what a listing whose own wording is not recorded states,
/// rather than a sentence of this emulator's own invention.
pub const INVALID_PAGINATION_TOKEN: &str = "This pagination token is invalid.";

/// The listings whose own API states a DIFFERENT sentence for the same refusal, each keyed by
/// the operation name.
///
/// RECORDED behaviour per API, each as fixed as the sentence above: a paginating client that
/// classifies token errors by message reads the one its own API states, so the wording cannot
/// be normalised across them. Keyed by `Operation::NAME`, which is the operation's own
/// identity, so an entry reaches exactly the listing it was recorded from.
const PER_API_INVALID_PAGINATION_TOKENS: &[(&str, &str)] = &[
    ("ListInferenceProfiles", "The provided next token is invalid"),
    (
        "ListPromptRouters",
        "The request contains an invalid next token",
    ),
];

/// The sentence the listing `operation` refuses an unissued `nextToken` with: the one its own
/// API states, and otherwise this service's own ([`INVALID_PAGINATION_TOKEN`]).
#[must_use]
pub fn invalid_pagination_token_message(operation: &str) -> &'static str {
    PER_API_INVALID_PAGINATION_TOKENS
        .iter()
        .find(|(name, _)| *name == operation)
        .map_or(INVALID_PAGINATION_TOKEN, |(_, sentence)| *sentence)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lookup is by OPERATION: a listing the table names takes its own sentence, and
    /// every other listing of this service — including a name the table does not hold — takes
    /// the service's own.
    ///
    /// What each sentence SAYS is pinned end to end, independently of these constants, by
    /// `tests/all/pagination_token_refusal_wording.rs`; this test is about the resolution
    /// alone.
    #[test]
    fn a_listing_outside_the_table_takes_the_services_own_sentence() {
        for operation in [
            "ListGuardrails",
            "ListAutomatedReasoningPolicies",
            "ListCustomModels",
            "ListProjects",
            "NotAnOperationOfThisService",
        ] {
            let stated = invalid_pagination_token_message(operation);
            assert_eq!(
                stated, INVALID_PAGINATION_TOKEN,
                "case {operation:?}: a listing the table does not name takes the service's own \
                 sentence, got {stated:?}"
            );
        }
        for (operation, _) in PER_API_INVALID_PAGINATION_TOKENS {
            let stated = invalid_pagination_token_message(operation);
            assert_ne!(
                stated, INVALID_PAGINATION_TOKEN,
                "case {operation:?}: a listing the table names takes its own sentence, got \
                 {stated:?}"
            );
        }
    }
}
