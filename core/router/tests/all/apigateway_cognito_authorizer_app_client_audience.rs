// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites of the crate that OWNS the
//! `execute-api` data plane, each over a table at least as wide and each with the Amazon
//! Cognito user-pool service mounted beside API Gateway on one engine, so its rows live there
//! and this module holds none.
//!
//! What it held: WHICH app client's token a `COGNITO_USER_POOLS` authorizer admits — the issuer
//! rule and the audience rule applied independently, so neither how many pools the authorizer
//! lists nor which app client of a trusted pool minted the token changes either verdict; the
//! `aud` of an identity token and the `client_id` of an access token read as that token's
//! audience; and a token whose audience the authorizer's `identityValidationExpression` does
//! not match refused `401` `{"message":"Unauthorized"}` rather than through the `500` of an
//! authorizer whose decision could not be obtained.
//!
//! Who holds those rules now, in
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`:
//!
//! * the AUDIENCE rule itself — which audience an authorizer's `identityValidationExpression`
//!   admits, over the audiences a token can carry and over an authorizer declaring none — is
//!   `test_invoke_authorizer_user_pool_audience.rs`;
//! * the refusal an unmatched audience belongs to, beside every other class a presented token
//!   can fail as, is `stage_cognito_token_refusal_class.rs`, whose rows include an authorizer
//!   pinning another app client's id as its expression;
//! * the gate's other half — the issuer a token's `iss` has to name and the key set its
//!   signature is checked against, whatever pool of the list minted it — is that crate's
//!   `stage_cognito_refusal_is_the_deployed_unauthorized_response.rs` and
//!   `stage_cognito_gate_holds_no_result_for_another_value.rs`, with the claims an admitted
//!   request carries in `stage_cognito_claims_iss_is_the_served_issuer.rs` and
//!   `test_invoke_authorizer_cognito_claims.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of rules the owning crate pins over wider
//! tables, through the heaviest harness in this workspace (every service mounted), is the
//! coverage that costs that binary the most and buys the least. `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the
//! next change that can delete a path should remove it.
