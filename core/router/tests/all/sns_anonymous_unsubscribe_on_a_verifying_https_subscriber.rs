// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules the OWNING
//! crate's own suites pin, retired so this crate's one integration-test target stays inside the
//! link budget the x86-64 release is measured against: the merge gate refuses every fix while
//! that budget is exceeded, and a suite's compiled code is what exceeds it.
//!
//! What it held: the self-service unsubscribe link of an `https` subscriber that verifies what it
//! is POSTed — that `AuthenticateOnUnsubscribe` is a standing property of the subscription,
//! reported as `ConfirmationWasAuthenticated`, that a credential-less visit to the
//! `UnsubscribeURL` of a subscription carrying it is refused `AuthorizationError` and deletes
//! nothing while the unflagged twin's visit performs the `Unsubscribe`, and that the twin's
//! endpoint is then POSTed exactly one `UnsubscribeConfirmation` whose `Token` restores the
//! subscription.
//!
//! Where those rules are read now, in the crate that owns them:
//! `services/service-com-amazonaws-sns-amazonsimplenotificationservice/tests/all/authenticated_unsubscribe_protection.rs`
//! drives the flagged and unflagged subscriptions, the refusal with its fixed sentence, the single
//! final cancellation and the token that restores the subscription;
//! `…/tests/all/confirmation_token_identity.rs` and `…/tests/all/confirm_subscription.rs` span what
//! `ConfirmationWasAuthenticated` reports for every way a confirmation spells the flag; and
//! `…/tests/all/announced_link_address.rs` and
//! `…/tests/all/pushed_link_address_a_client_is_reached_on.rs` read the addresses the links carry.
//! What this file added over them was the CONFIGURATION — the started binary, one TLS connection
//! per call, request authentication on and the link followed with no credential — which
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`] still drives over the same harness, so
//! the started binary itself stays covered in this crate.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
