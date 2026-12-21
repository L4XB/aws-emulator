// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it asks for.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), as does the rotation of a webhook credential. The model
//! does NOT mark the member `@required` and documents the trait on it as a CLIENT-side default
//! ("The SDK generates one automatically when the field is omitted"), so a request that states
//! the member not at all states nothing this service requires: it asks for a NON-IDEMPOTENT
//! call, which is served on its own merits and leaves no replay record for a later retry to be
//! matched against. The one reading of the member —
//! `crate::state::idempotency_token_of`, the token a served call is idempotent on — lives in
//! `crate::state::idempotency_token`, so no two handlers can disagree about it.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]).
//!
//! The token a request states then decides replay: a retry carrying the token of an earlier call
//! replays that call's resource, and one carrying it with other parameters is the mismatch the
//! model names.
