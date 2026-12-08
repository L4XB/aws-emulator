Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: ffe04f13df67a3ad1523a72caa6f8c20bde2ac1a

# The two module listings answer an expired nextToken with the unmodelled InvalidToken code, where their own nextToken documentation names ValidationException

_Filed: 2026-12-08T04:10:19Z_
_Operation: ListAvailableModules | Class: error-response_

> _Note: this issue was identified against the code base at commit `ffe04f13df67a3ad1523a72caa6f8c20bde2ac1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::token_refusal` answers EVERY paginated listing's expired `nextToken` with the unmodelled wire code `InvalidToken` at HTTP 400, and justifies that choice in its own doc by claiming the `nextToken` member's documentation names that error. That claim holds for five of this service's eight paginated listings (ListLinks, ListLinkRoutingRules, ListCertificateAssociations, ListRequesterGateways, ListResponderGateways), whose member docs do say "Using an expired pagination token will return an HTTP 400 InvalidToken error" — and two fixed issues pinned exactly that for those surfaces.

But `ListAvailableModules` and `ListAvailableModuleVersions` carry a DIFFERENT sentence on the very same member: "Each pagination token expires after 24 hours; using an expired token fails with ValidationException." Both handlers nevertheless route expiry through the shared `token_refusal`, so the `ValidationException` closure they pass is reached only for an unrecognised token and an expired token of their own walk is answered with `InvalidToken` — an error neither operation documents and no shape in the model declares — instead of the `ValidationException` (HTTP 400) each of them does declare.

The crate already knows how to honour a per-surface divergence of exactly this kind: `PutLinkFlows` answers its OWN modelled `ValidationException` for an `@idempotencyToken` mismatch because that member's documentation names it, while every sibling answers the unmodelled `IdempotentParameterMismatch`. The expired-token path never got the same treatment, and the crate's own census of the rule is stated too widely in two tests (see evidence), which is why the two module listings were never covered.

## Evidence

Smithy model (the sentence that states the behaviour), `smithy_query(query="doc", shape="ListAvailableModulesRequest", member="nextToken")` — identical for `ListAvailableModuleVersionsRequest`:
  "If nextToken is returned, there are more results available. Make the call again using the returned token to retrieve the next page. Keep all other arguments unchanged. Each pagination token expires after 24 hours; using an expired token fails with ValidationException."
Both operations declare that error: `smithy_query(query="operation", operation="ListAvailableModules")` lists `{"shape": "ValidationException", "errorKind": "client", "httpError": 400}`.

Contrast the five other listings, e.g. `smithy_query(query="doc", shape="ListLinksRequest", member="nextToken")`:
  "... Each pagination token expires after 24 hours. Using an expired pagination token will return an <i>HTTP 400 InvalidToken error</i>."

What the code does — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/page_tokens.rs:109-121:
  "/// The wire error code a listing answers a `nextToken` of its own whose documented span
   /// has elapsed with.
   /// Not one of the error shapes any listing of this service declares: the `nextToken`
   /// member's own documentation states that an expired pagination token is answered with an
   /// HTTP 400 `InvalidToken` error, so that is the code a client matching on the code sees
   /// for that trigger ...
   pub const EXPIRED_TOKEN_CODE: &str = "InvalidToken";"
and page_tokens.rs:138-145:
  "match refusal {
        TokenRefusal::Expired => crate::scaffolded::Scaffolded::unmodeled(
            EXPIRED_TOKEN_CODE, EXPIRED_TOKEN_STATUS, message,
        ),
        TokenRefusal::Unrecognised => crate::scaffolded::Scaffolded::Modeled(modeled(message)),
    }"

The two handlers that take that path although their own member doc names ValidationException — src/ops/list_available_modules.rs:178-191:
  "let resume_after = match input.next_token.as_deref() {
            Some(token) => Some(
                crate::state::decode_next_token(&token_key, &walk, token, now).map_err(
                    |refusal| {
                        crate::state::token_refusal(&refusal, Self::NAME, |message| {
                            ListAvailableModulesErrorModeled::ValidationException(
                                ValidationException { message },
                            )
                        })
                    },
                )?,
            ),"
and the identical block in src/ops/list_available_module_versions.rs:215-228.

The crate's own rule, stated as per-member and then implemented as one code — tests/all/requester_gateway_listing.rs:15-19:
  "//! How a `nextToken` is REFUSED is covered here too, and for every paginated
   //! listing of this service rather than this one alone: a token past the span its
   //! own documentation publishes is answered with the error code that same sentence
   //! names ..."
The census that made the gap invisible — tests/all/pagination_token_refusal.rs:6-11 and 18-20:
  "//! The rule under test is one sentence of the `nextToken` member's own modelled
   //! documentation, which every paginated listing of this service repeats verbatim
   //! (`smithy_query(query=\"doc\", shape=\"ListLinksRequest\", member=\"nextToken\")`, and
   //! the same for `ListLinkRoutingRulesRequest` and
   //! `ListCertificateAssociationsRequest`): \"Each pagination token expires after 24
   //! hours. Using an expired pagination token will return an HTTP 400 InvalidToken error.\""
  "//! The table spans ... every operation the model marks
   //! `@paginated` (... operation=\"ListRequesterGateways,ListResponderGateways,ListLinks,ListLinkRoutingRules,ListCertificateAssociations\")"
— the model marks eight operations `@paginated`; `ListAvailableModules`, `ListAvailableModuleVersions` and `ListUpdates` are absent from that table, and the first two do NOT repeat the InvalidToken sentence.

The pattern the crate already follows for a per-surface divergence — src/ops/put_link_flows.rs:204-210:
  "// THIS surface is the one of this service whose own `clientToken`
   // documentation names the error that retry fails with as
   // `ValidationException` rather than `IdempotentParameterMismatch`, so the
   // refusal is this operation's modelled `ValidationException` (400) and not
   // the unmodelled code the siblings answer"

## Steps to Reproduce

1. Start the emulator with the rtbfabric service mounted (as tests/all/available_modules.rs does).
2. Call `GET /available-modules?maxResults=1`; the catalog holds four modules, so the answer carries a `nextToken`.
3. Age that token past its published span: either wait 24 hours, or mint one with the crate's own codec at an issuing instant 24 hours in the past — `encode_next_token(&store.page_tokens, &Walk::within("ListAvailableModules", &[""]), <cursor>, now - TOKEN_LIFETIME)` — exactly as tests/all/requester_gateway_listing.rs mints aged tokens.
4. Call `GET /available-modules?maxResults=1&nextToken=<the aged token>`.
5. Observed: HTTP 400 carrying the unmodelled code `InvalidToken` (`page_tokens.rs:118`) with the message "nextToken has expired: a ListAvailableModules pagination token expires 24 hours after it is issued".
6. Expected from the member's own documented sentence: the operation's modelled `ValidationException` (HTTP 400), which `ListAvailableModules` declares.
7. Repeat with `GET /available-modules/module-filter/versions?maxResults=1` for `ListAvailableModuleVersions`: same divergence, same cause.
