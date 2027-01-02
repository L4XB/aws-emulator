// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, so its rows live
//! there and this module holds none.
//!
//! What it held: WHEN a `COGNITO_USER_POOLS`-gated method of a deployed REST stage reaches its
//! verdict and what that verdict depends on — a request carrying no token one of the authorizer's
//! `providerARNs` pools signed answered `401` `{"message":"Unauthorized"}` with
//! `UnauthorizedException` in `x-amzn-errortype` on the first request, whatever state the method's
//! integration target is in and with that integration never dispatched; a token such a pool signed
//! served the integration's own envelope; and a pool that is GONE signing nothing, so a token it
//! minted earlier authorizes nobody from then on.
//!
//! Who holds those rules now:
//! * WHICH refusal each class of presented value earns, over a far wider table (which pool minted
//!   the token, which kind of token, how it is presented, what was changed in it, how many pools
//!   the authorizer lists, whether it pins an audience, whether the method declares scopes), is
//!   the `service-com-amazonaws-apigateway-backplanecontrolservice` crate's
//!   `stage_cognito_token_refusal_class` — including the issuer-is-no-pool row
//!   that a deleted pool's token is one instance of, since an authorizer resolves a pool's key set
//!   and finds none either way.
//! * The integration NEVER being dispatched on a refused leg, read through the handler's own SDK
//!   write, is the `service-com-amazonaws-apigateway-backplanecontrolservice` crate's
//!   `stage_cognito_gate_spares_its_backend`; the same observation through a narrowed
//!   `FilterLogEvents` selection is its `stage_cognito_gate_watched_by_a_filtered_log_read`, and
//!   through the function's own `AWS/Lambda` `Invocations` series its
//!   `stage_cognito_gate_metered_refusals` — the three suites the sibling husk
//!   [`crate::apigateway_cognito_gate_backend_run_log`] already names for exactly this rule.
//! * That the gate decides on the first request and never answers `5xx` is that crate's
//!   `stage_cognito_gate_on_the_served_wire` and `stage_cognito_token_refusal_class`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A duplicate of a rule another
//! suite pins more strongly, or over a wider table, is the coverage that costs that binary the
//! most and buys the least, so it was the one to go. `automod` declares one module per `.rs` file
//! beside it and the tooling that emptied this one cannot remove a file; the next change that can
//! delete a path should remove it.
