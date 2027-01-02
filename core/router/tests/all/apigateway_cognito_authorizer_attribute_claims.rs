// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — both halves of the rule this suite read are pinned by the crates that OWN
//! them, each over a table at least as wide, so its rows live there and this module holds
//! none.
//!
//! What it held: an identity token's claim set projected from the authenticating USER's own
//! stored attribute set — every standard and every developer-defined `custom:` attribute a
//! claim of the same name, an attribute the user does not hold no claim at all, each value
//! rendered as the text its schema's data type is carried as — and a `COGNITO_USER_POOLS`
//! authorizer publishing the verified token's claims verbatim, so the gated method's
//! integration reads each one as `$context.authorizer.claims.<name>`.
//!
//! Who holds those rules now:
//!
//! * the PROJECTION, which belongs to the service that mints the token, is
//!   `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/`
//!   `id_token_user_attribute_claims.rs` and `identity_token_attribute_claims.rs`, beside
//!   `access_token_claim_overrides.rs` and `id_token_authentication_claims.rs` for the claims
//!   an authentication itself puts in a token;
//! * the PUBLICATION to the integration, which belongs to the service that gates the request,
//!   is
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`
//!   `stage_cognito_claims_iss_is_the_served_issuer.rs` and
//!   `test_invoke_authorizer_cognito_claims.rs`, both with the user-pool service mounted beside
//!   API Gateway on one engine and both presenting only tokens a pool minted.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A driving that JOINS two rules the owning crates each pin over
//! wider tables, through the heaviest harness in this workspace (every service mounted), is the
//! coverage that costs that binary the most and buys the least. `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the
//! next change that can delete a path should remove it.
