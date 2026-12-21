// SPDX-License-Identifier: CC0-1.0

//! The idempotency token every call of this service that is idempotent on one takes it in, and
//! what a request stating that member not at all asks for.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an
//! event bus, of an EventSource and of a subscriber — and of the rotation of a webhook
//! credential. The model does NOT mark it `@required` and documents the trait on it as a
//! CLIENT-side default ("The SDK generates one automatically when the field is omitted"), so a
//! request stating the member not at all states nothing the model requires: the call is a
//! non-idempotent one, served on its own merits, with no replay record to match a later retry
//! against.
//!
//! One reading of the member lives here, so no two handlers can disagree about it:
//! [`idempotency_token_of`] — the token a served call is idempotent ON, which decides replay:
//! a retry carrying the token of an earlier call replays that call's resource, and one
//! carrying it with other parameters is the mismatch the model names.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints
//! at the input-validation front door, in the constraint envelope every other bad value is
//! stated in (`crate::service::validation`).

/// The idempotency token `client_token` carries for the call to be idempotent ON —
/// the member stated, with a value the member can carry.
///
/// The ONE reading of that member for this service, so no two handlers can disagree about
/// which call is idempotent on a token. It decides REPLAY: a stored resource's own token
/// is what a later retry is matched against, and a call that states no token has none, so it
/// replays nothing and nothing replays it.
#[must_use]
pub fn idempotency_token_of(client_token: Option<&str>) -> Option<&str> {
    client_token.filter(|token| !token.trim().is_empty())
}
