// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites of the crate that OWNS the
//! HTTP api and its data plane, each over a table at least as wide and each with the Amazon
//! Cognito user-pool service mounted beside API Gateway v2 on one engine, so its rows live
//! there and this module holds none.
//!
//! What it held: `CreateAuthorizer` with `AuthorizerType` `JWT` persisting the authorizer its
//! `JWTConfiguration` describes and reporting it with a minted `AuthorizerId`, which a later
//! read reports unchanged; and a deployed route whose `AuthorizationType` is `JWT` admitting a
//! request only for a signed token whose `iss` is the authorizer's `Issuer`, whose `aud` (or an
//! access token's `client_id`) matches one entry of its `Audience`, inside the token's validity
//! window — everything else `401` `{"message":"Unauthorized"}`, a token whose claimed scopes
//! meet none of the route's `AuthorizationScopes` `403` `{"message":"Forbidden"}`, and a refused
//! request never reaching the route's integration.
//!
//! Who holds those rules now, in
//! `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`:
//!
//! * the gate itself, over the tokens a pool minted and the ways one can fail — `http_api_jwt_data_plane.rs`
//!   (the verdict and its envelopes), `http_api_jwt_signature_verification.rs` (a token the
//!   authorizer's issuer signs and one it does not), `http_api_jwt_issuer_addressing.rs` (which
//!   issuer an `AdminInitiateAuth` token names), `http_api_jwt_scope_gate.rs` (the route's
//!   `AuthorizationScopes` and the `403` a token claiming none earns),
//!   `http_api_jwt_signature_precedes_scope.rs` (the order the two are taken in) and
//!   `http_api_jwt_refusal_is_per_request.rs` (a refusal decided for each request rather than
//!   cached);
//! * the claims an admitted token carries into the route's integration are that crate's
//!   `http_api_jwt_claims_reach_the_integration.rs`;
//! * the control-plane half — what `CreateAuthorizer` persists for a `JWT` authorizer and what a
//!   later read reports — is that crate's `authorizer_lifecycle.rs`, `authorizer_update.rs` and
//!   `route_authorizer_pairing.rs`, with `published_endpoint_jwt_authorizer.rs` driving the same
//!   gate at the address the api publishes.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of rules the owning crate pins over wider
//! tables, through the heaviest harness in this workspace (every service mounted), is the
//! coverage that costs that binary the most and buys the least. `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the
//! next change that can delete a path should remove it.
