Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: b9ff771aea950db31d33d4c997ab84681314ecca

# CompleteOAuthSessionBinding binds a session for any caller — the documented SESSION_BINDING_IDENTITY_MISMATCH refusal is unreachable

_Filed: 2026-12-28T03:53:09Z_
_Operation: CompleteOAuthSessionBinding | Class: error-response_

> _Note: this issue was identified against the code base at commit `b9ff771aea950db31d33d4c997ab84681314ecca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The operation is documented to compare the identity completing the binding against the identity that started the consent flow, and to refuse a mismatch with AccessDeniedException / reason SESSION_BINDING_IDENTITY_MISMATCH, keeping no token. The handler performs no such comparison: its only refusals are the unheld handle (400 'Malformed session handle'), the state conflict (409 SESSION_STATE_CONFLICT) and the provider that no longer resolves (404). Everything else is bound unconditionally — the session is flipped to COMPLETED, a token is minted and written onto the session, and the same token is inserted into the provider-level token cache, from where StartOAuthSession hands it back. `AccessDeniedException` is declared in this operation's error enum (and in all four of this crate's) but is never constructed anywhere in `src/`, so the documented 403 cannot be produced by any request.

The gap is not merely an unwritten check: nothing about the caller is recorded at start time for a later call to be compared against. `OAuthSession` stores the provider, the binding URL, the authorization URL, the scopes/resources/audiences, the custom parameters, the custom state, the status, the token and the two timestamps — and no identity, even though both handlers already read the caller's access-key id through the crate's existing helper (`::engine::extract_akid(&ctx.parts().headers)`) and use it for the audit line only. The effect is that whoever presents a session handle — a bearer-grade value this plane's own comments say is relayed from an end user's browser (src/state.rs:725-733) — completes the binding and causes a token to be minted and cached, which is precisely the condition the model says is refused.

## Evidence

Smithy operation doc (smithy_query query="digest"/"doc" shape="CompleteOAuthSessionBinding"), mirrored verbatim into the handler at services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/ops/complete_o_auth_session_binding.rs:43-47:
```
//! Completes a consent session. Call this from the handler at your session-binding URL,
//! over a session carrying the same end-user identity that started the flow. On a match the
//! broker obtains the token and holds it for later retrieval. On a mismatch it fails with
//! AccessDeniedException and reason SESSION_BINDING_IDENTITY_MISMATCH, and no token is
//! kept.
```
The modelled reason value (smithy_query query="shape" shape="AccessDeniedReason", member SESSION_BINDING_IDENTITY_MISMATCH): "The identity that completed the session-binding call is not the identity that started the consent flow. The same identity must do both." `AccessDeniedException (HTTP 403)` is declared for this operation (OPERATIONS.md:31) and in the handler's own error enum (src/ops/complete_o_auth_session_binding.rs:108: `AccessDeniedException(AccessDeniedException),`).

The code under that doc does the opposite — src/ops/complete_o_auth_session_binding.rs:180-188 are the only pre-write refusals:
```
        let Some(session) = store.session(&input.session_uri) else {
            return Err(malformed_session_handle());
        };
        if !session.state.is_bindable() {
            return Err(session_state_conflict(&input.session_uri, session.state));
        }
```
and it then mints and stores unconditionally — src/ops/complete_o_auth_session_binding.rs:229-242:
```
        session.state = SessionState::Completed;
        session.access_token = Some(access_token.clone());
        session.expires_at = Some(expires_at);
        store.cache_token(
            TokenCacheKey::new(&provider_arn, CONSENT_GRANT, &scopes, &audiences, &resources),
```
Nothing identifying the caller is stored at start time: `OAuthSession`'s complete field list is src/state.rs:246-268 (`session_uri`, `credential_provider_arn`, `session_binding_url`, `authorization_url`, `scopes`, `resources`, `audiences`, `custom_parameters`, `custom_state`, `state`, `access_token`, `expires_at`, `created_at`, `bindable_until`) — no identity member — while the caller's identity IS already read by the helper the crate uses at both ends, for logging only: src/ops/start_o_auth_session.rs:269 `akid = ?::engine::extract_akid(&ctx.parts().headers),` and src/ops/complete_o_auth_session_binding.rs:260 `akid = ?::engine::extract_akid(&ctx.parts().headers),`. A grep of `src/` for `AccessDeniedException` matches only the three doc comments and the four enum declarations — no construction site.

Test coverage: no test exercises a binding by a different caller — every request in the fixture is signed with the one credential `Credential=AKIDEMULATORTEST/...` (tests/all/consent_flow.rs:52), and the binding tests (tests/all/session_handle_refusals.rs:132-173, tests/all/consent_flow.rs:1096-1160) only cover the held/unheld/expired handle cases, so nothing pins the current accept-anyone behaviour.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider whose allowedGrantTypes contains AUTHORIZATION_CODE on the control plane; wait for READY.
2. POST /StartOAuthSession for that provider signed with credential A, and keep the returned sessionUri (status IN_PROGRESS).
3. POST /CompleteOAuthSessionBinding with that sessionUri signed with a DIFFERENT credential B (any other access-key id).
4. Observe HTTP 200 echoing the sessionUri: the session is COMPLETED, a token is minted onto it and inserted into the provider-level token cache, and no AccessDeniedException / SESSION_BINDING_IDENTITY_MISMATCH is ever produced — compare with the operation doc quoted above ("On a mismatch it fails with AccessDeniedException and reason SESSION_BINDING_IDENTITY_MISMATCH, and no token is kept").
5. Confirm the refusal is unreachable rather than merely unexercised: grep src/ for AccessDeniedException — it is declared in each operation's error enum and constructed nowhere, and OAuthSession (src/state.rs:246-268) records no identity for a later call to be compared against.
