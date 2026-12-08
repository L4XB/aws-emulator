Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 8110be4ca9dee51774bf695ed603ff12027d0f05

# Page-token rendering is hand-rolled in state.rs although service_common::page_tokens declares the one rendering of an authenticated cursor

_Filed: 2026-12-08T16:59:40Z_
_Operation: ListOrganizationRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8110be4ca9dee51774bf695ed603ff12027d0f05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::encode_token` / `decode_token` — the single cursor encoding every one of this service's seven paginated reads goes through (`ListOrganizationRecommendations`, `ListRecommendations`, `ListChecks`, `ListRecommendationResources`, `ListOrganizationRecommendationResources`, `ListOrganizationRecommendationAccounts`, `ListRecommendationsForResource`) — spell out the base64-over-authenticated-cursor rendering by hand, although the workspace crate this same module already imports `scope_digest` and `PageTokenKey` from exposes exactly that rendering as `service_common::page_tokens::page_token` / `page_cursor`, and documents itself as "The ONE rendering of an authenticated cursor".

So the crate holds two copies of one rule — how an authenticated cursor becomes the bytes of a `nextToken` and how those bytes become a cursor again — and they can drift: a change to the shared rendering (another encoding than base64, a version prefix, a different short-token rejection) would reach every service that calls the helper and would silently not reach this one, even though this module already depends on the same module for the other two halves of the mechanism (`PageTokenKey`, `scope_digest`).

The fix is a substitution, not a behaviour change: `page_token(key, cursor)` is `base64::encode(key.mint(cursor))` and `page_cursor(key, token)` is `base64::decode(token).ok()? ` + `key.cursor_of(..)`, which is byte-for-byte what the two functions here do. What stays this service's own is the part above it — building the cursor as `scope_digest(scope) + TOKEN_SEPARATOR + last_key`, splitting it back apart, comparing the digest, and wrapping a failure in `MalformedToken` so the handler can word the refusal through `crate::service::validation::page_token_refusal`. Every issued token, every refusal sentence and every response stays identical.

## Evidence

The shared rendering, which declares itself the only one — `services/common/src/page_tokens.rs:199-214`:

    /// The ONE rendering of an authenticated cursor, so every collection whose listings share a
    /// store share a token FORM as well: a listing that mints here and reads with [`page_cursor`]
    /// accepts a token any other listing of that same collection minted.
    pub fn page_token(key: &PageTokenKey, cursor: &str) -> String {
        ::aws_smithy_types::base64::encode(key.mint(cursor))
    }
    ...
    pub fn page_cursor(key: &PageTokenKey, token: &str) -> Option<String> {
        let bytes = ::aws_smithy_types::base64::decode(token).ok()?;
        key.cursor_of(&bytes)
    }

The second copy, in this crate — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1989-1994`:

    pub fn encode_token(token_key: &PageTokenKey, scope: &str, last_key: &str) -> String {
        ::aws_smithy_types::base64::encode(token_key.mint(&format!(
            "{}{TOKEN_SEPARATOR}{last_key}",
            scope_digest(scope)
        )))
    }

and `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2007-2011`:

        let bytes =
            ::aws_smithy_types::base64::decode(token).map_err(|_| MalformedToken::new(token))?;
        let minted = token_key
            .cursor_of(&bytes)
            .ok_or_else(|| MalformedToken::new(token))?;

The crate is already a dependency of this very module — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:150`:

    pub use ::service_common::page_tokens::{scope_digest, PageTokenKey};

Test coverage that pins the behaviour the substitution must not change: `tests/all/page_token_refusal_sentence.rs:170` (`every_paginated_read_words_the_page_token_refusal_the_same_way`) and `:500` (`no_value_but_a_cursor_this_store_issued_resumes_a_paginated_read`, over all seven paginated reads — `paginated_reads()` at `:90`), `tests/all/cursor_scope_encoding.rs`, plus `a_next_token_this_read_did_not_issue_is_refused` in `tests/all/organization_recommendations.rs:588`, `tests/all/organization_recommendation_resources.rs:634` and `tests/all/organization_recommendation_accounts.rs:443`.

## Steps to Reproduce

1. Read `services/common/src/page_tokens.rs:193-214`: `page_token` / `page_cursor` are the module's stated single rendering of an authenticated cursor (base64 over `PageTokenKey::mint` / `cursor_of`).
2. Read `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:150` — this module already imports `scope_digest` and `PageTokenKey` from that same module, so the helper is in reach and in Cargo.lock.
3. Read `state.rs:1989-1994` and `state.rs:2007-2011`: `encode_token` and `decode_token` re-spell `base64::encode(key.mint(..))` and `base64::decode(..)` + `key.cursor_of(..)` instead of calling `page_token` / `page_cursor`.
4. Observe that the two copies of that rendering can diverge: a change to the shared helper's token form reaches every other service that calls it and not this one.
