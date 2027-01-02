// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules siblings and the OWNING crate pin, kept because `automod` declares one module per `.rs`
//! file beside it and the tool set that emptied this one can write a file but not remove it.
//!
//! What it held: a token authorizer's held result deciding each presented token.
//!
//! Who holds those rules now: the siblings that stay —
//! [`crate::apigateway_token_authorizer_gate_over_narrowed_invoke_grants`] over the grants a
//! decision is narrowed by, [`crate::apigateway_token_authorizer_deny_leaves_the_backends_table_untouched`]
//! over what a denial leaves behind, and
//! [`crate::apigateway_ungranted_token_authorizer_is_a_configuration_error`] over an authorizer the
//! stage cannot invoke — and API Gateway's own crate, which drives the per-token decision and the
//! result it holds over the services it mounts itself.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules
//! siblings already pin is the coverage that costs that binary the most and buys the least. The
//! next change able to delete a path should delete this one.
