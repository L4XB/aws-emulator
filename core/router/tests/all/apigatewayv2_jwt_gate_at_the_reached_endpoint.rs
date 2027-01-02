// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: a Cognito-backed JWT authorizer in front of an HTTP api's route, driven at
//! each ADDRESS a client reaches this emulator at — a loopback literal with a port, a named
//! local endpoint with a port, and each service's own published regional host — with tokens
//! the user pools service really minted: the pool's documents served under the base its
//! tokens name, the gate admitting a token whose `iss` names the authorizer's `Issuer`
//! (compared as a base URI, so a trailing `/` names the same provider) and whose `client_id`
//! matches its `Audience`, `401` `{"message":"Unauthorized"}` for anything else, and `403`
//! `{"message":"Forbidden"}` for an accepted token claiming none of the route's
//! `AuthorizationScopes`.
//!
//! Who holds those rules now, all with Amazon Cognito user pools mounted beside the data
//! plane on one engine, which is the only other service these rows reached:
//! * the ADDRESSING of the provider both sides name — the documented AWS form, that form
//!   with and without the trailing separator, and the emulator address the pool was created
//!   through, over a second pool of the same emulator and an issuer nothing here publishes —
//!   is the owning crate's
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/http_api_jwt_issuer_addressing.rs`,
//!   which drives it with a function that really ran;
//! * which presented value earns which refusal, and that a refused request never reaches the
//!   route's integration, are that crate's `.../http_api_jwt_data_plane.rs`,
//!   `.../http_api_jwt_signature_verification.rs` and
//!   `.../http_api_jwt_refusal_is_per_request.rs`;
//! * the scope intersection behind the `403` is that crate's `.../http_api_jwt_scope_gate.rs`
//!   and `.../http_api_jwt_signature_precedes_scope.rs`, and what an admitted token hands the
//!   integration is `.../http_api_jwt_claims_reach_the_integration.rs`;
//! * the same gate at the PUBLISHED addressing, varying the token's own form, is that crate's
//!   `.../published_endpoint_jwt_authorizer.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A duplicate of a rule the
//! OWNING crate pins over a wider table, with the services these rows needed mounted beside it
//! there, is the coverage that costs that binary the most and buys the least. `automod`
//! declares one module per `.rs` file beside it and the tooling that emptied this one cannot
//! remove a file; the next change that can delete a path should remove it.
