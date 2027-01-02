// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites of the crate that OWNS the
//! `execute-api` data plane, each over a table at least as wide and each with the Amazon
//! Cognito user-pool service mounted beside API Gateway on one engine, so its rows live there
//! and this module holds none.
//!
//! What it held: a deployed REST method whose `authorizationType` is `COGNITO_USER_POOLS`
//! admitting a request only when the value at its `Authorizer$identitySource` is a token whose
//! `iss` names a pool the authorizer's `providerARNs` list, whose signature checks out against
//! that pool's published key set, which is inside its own window and — where the authorizer
//! declares an `identityValidationExpression` — whose audience matches it; a method declaring
//! `authorizationScopes` admitting only a token claiming one of them; everything else refused
//! without reaching the integration and never as the `500` of an authorizer whose decision
//! could not be obtained; and an admitted request reaching the integration with the token's
//! claims readable as `$context.authorizer.claims.<name>`.
//!
//! Who holds those rules now, in
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`:
//!
//! * the whole verdict and the CLASS each refusal belongs to — nothing presented, an empty
//!   header, a value that is not a token, another pool's token, a token with a claim or its
//!   signature segment rewritten, one with no issuer, one with no expiry, one with a future
//!   `nbf`, one whose `exp` has passed, an audience the expression does not match and a scope
//!   no token claims, each presented bare and under the RFC 6750 bearer scheme — is
//!   `stage_cognito_token_refusal_class.rs`, which spans every row this suite held and several
//!   it did not, beside `stage_cognito_refusal_is_the_deployed_unauthorized_response.rs`,
//!   `stage_cognito_gate_holds_no_result_for_another_value.rs` and
//!   `stage_cognito_gate_answers_every_leg_of_a_burst.rs`;
//! * the identity source a gate reads the token from, including the
//!   `method.request.querystring.<name>` form, is `stage_authorizer_declared_identity_sources.rs`;
//! * the CLAIMS an admitted request carries into its integration are
//!   `stage_cognito_claims_iss_is_the_served_issuer.rs` and
//!   `test_invoke_authorizer_cognito_claims.rs`, with the user-pool crate's own
//!   `id_token_user_attribute_claims.rs` for the attribute set a token's claims are projected
//!   from;
//! * that the gate decides before any integration runs, and that a refused request reaches no
//!   function, is `stage_cognito_gate_spares_its_backend.rs`,
//!   `stage_cognito_gate_needs_no_servable_integration.rs` and
//!   `stage_cognito_gate_metered_refusals.rs`, with `stage_cognito_gate_on_the_served_wire.rs`
//!   reading the same gate over a served socket.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of rules the owning crate pins over wider
//! tables, through the heaviest harness in this workspace (every service mounted), is the
//! coverage that costs that binary the most and buys the least. `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the
//! next change that can delete a path should remove it.
