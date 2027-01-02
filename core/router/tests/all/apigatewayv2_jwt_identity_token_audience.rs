// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: the AUDIENCE clause of a JWT-gated route — a deployed route admitting a
//! request only when the token at its authorizer's identity source names that authorizer's
//! `Issuer` in `iss` and one entry of its `Audience` in the claim that carries the token's
//! recipient (`aud` for an identity token, `client_id` for an access token), whatever the
//! position of the matching entry and however many entries the list holds, with the route's
//! `AWS_PROXY` function running for an admitted request and never invoked for a refused one.
//!
//! Who holds those rules now, in the crate that owns the gate, with Amazon Cognito user pools,
//! AWS Lambda and CloudWatch Logs mounted beside the data plane there:
//! * the audience clause itself, over the claim that carries it — a token of the configured
//!   issuer and audience, an access token whose `client_id` is read as its audience, a foreign
//!   audience, and an authorizer naming no audience at all — is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `http_api_jwt_data_plane.rs`;
//! * an `Audience` of SEVERAL entries, presented with the pool's identity token, is that
//!   crate's `http_api_jwt_signature_precedes_scope.rs`, and one authorizer per
//!   `(path, issuer, audience)` with tokens of a second pool is its
//!   `http_api_jwt_issuer_addressing.rs`;
//! * that a token of another app client of the same pool, and one of another pool, are refused
//!   per request with the route's integration never reached is that crate's
//!   `http_api_jwt_refusal_is_per_request.rs` and `http_api_jwt_signature_verification.rs`;
//! * what an ADMITTED token hands the route's function, read from a function that really ran,
//!   is that crate's `http_api_jwt_claims_reach_the_integration.rs`, and the scope clause of an
//!   admitted token is that crate's `http_api_jwt_scope_gate.rs` and
//!   `http_api_jwt_signature_precedes_scope.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of rules the
//! owning crate pins over wider tables is the coverage that costs that binary the most and buys
//! the least. `automod` declares one module per `.rs` file beside it and the tooling that
//! emptied this one cannot remove a file; the next change that can delete a path should remove
//! it.
