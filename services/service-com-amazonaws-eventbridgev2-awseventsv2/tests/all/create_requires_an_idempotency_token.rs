// SPDX-License-Identifier: CC0-1.0

//! Moved: what this service's creates do with `ClientToken` is pinned by
//! `crate::a_call_omitting_the_idempotency_token_is_served`, which is where the rule lives,
//! beside `crate::idempotency_token_value_boundary` for the values that member may carry.
//!
//! The member is OPTIONAL on every call that takes it — the model tags it `@idempotencyToken`
//! rather than `@required` and its own documentation says "The SDK generates one automatically
//! when the field is omitted" — so a request that omits it is SERVED as a call idempotent on
//! nothing, and only a value the member cannot carry is refused, in the constraint envelope
//! the member's own `@length` and `@pattern` put it in. The suite that pins both readings
//! spans every call that takes the token: the three creates and the rotation of a webhook
//! credential.
