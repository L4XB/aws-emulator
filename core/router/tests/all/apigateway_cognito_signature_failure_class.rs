// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — the rule this suite read is pinned, over the same split and the same tokens, by
//! the crate that owns the gate, so its rows live there and this module holds none.
//!
//! What it held: WHICH refusal a `COGNITO_USER_POOLS`-gated method answers a presented token with
//! across every way that token's signature can fail to check out — a value that is not a signed
//! compact JWS, and a signed token whose `iss` names no pool the authorizer's `providerARNs` list,
//! answered `401` `{"message":"Unauthorized"}`; a value the authorizer read as a token of a pool it
//! TRUSTS whose signature does not check out against that pool's published key set answered `403`
//! through the `ACCESS_DENIED` gateway response, carrying that response type's own default body;
//! the two stages ORDERED, so the same bytes earn `401` at an authorizer that does not list their
//! pool and `403` at one that does; and neither class reaching the integration.
//!
//! Who holds that rule now: the `service-com-amazonaws-apigateway-backplanecontrolservice` crate's
//! `stage_cognito_token_refusal_class`, which mounts the user-pool service beside API Gateway on
//! one engine exactly as this suite did, presents only tokens a pool MINTED (or that pool's own
//! signing key applied to a changed claim set), and states the same split in its own rule — `401`
//! for every value that authorized nobody, the expired-token sentence at that same `401`, and
//! `403` through `ACCESS_DENIED` for a token claiming a pool it trusts whose signature does not
//! check out — with `stage_cognito_gate_on_the_served_wire` reading it over a served socket. The
//! same `401`/`403` boundary, over which pool minted the token, how it is presented and what was
//! changed in it, is that crate's table too: the assembled-router driving of it that stood in this
//! directory went the same way as this file, for the same budget.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A duplicate of a rule the
//! OWNING crate pins, with two services mounted there just as they were here, is the coverage that
//! costs that binary the most and buys the least, so it was the one to go. `automod` declares one
//! module per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the
//! next change that can delete a path should remove it.
