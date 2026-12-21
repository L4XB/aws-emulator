// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove an `sts:AssumeRole` refused on the policies in force and read the authorization id
//! its message hands out back through the service that SERVES the authorization details of a
//! refused request — three crates on one engine. The token service publishes no authorization id
//! for a refused assume at all, so there is no id of its own to resolve; the resolution of such a
//! record through that service is pinned here by `iam_denial_authorization_details_resolve`, over
//! the one seam every service files such a record through, and this crate's single
//! integration-test target links every service crate, whose compiled code has to stay inside the
//! link budget.
//!
//! What an `AssumeRole` denial says — the one sentence naming the principal, the action and the
//! role, and nothing after it, over the classes of refusal and of signing credential — is read in
//! the token service's own crate, whose test target links that service and the identity service
//! alone, at
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/assume_role_denial_authorization_details.rs`.
