// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a call omitting `ClientToken` is
//! SERVED as a call idempotent on nothing — is not this service's rule. A call whose input
//! declares that member is refused `400` `InvalidInputException` with the whole `Message`
//! "ClientToken is required" when the request states the member not at all: the model leaves
//! the member optional and documents that "The SDK generates one automatically when the field
//! is omitted", so every code-generated client fills it in, and the service enforces it at its
//! input front door. A value the member CANNOT carry is refused by the member's own `@length`
//! 1..64 and `@pattern` `^[\u0021-\u007E]+$`, in AWS's constraint envelope like every other
//! bad value.
//!
//! Where this suite's cases live now: `crate::a_call_states_its_idempotency_token` drives the
//! whole rule over every call whose input declares the member — the three creates and the
//! rotation of a webhook credential — over the payloads a create can carry, over a bus that is
//! there and one that is not, and over the operations the rule does not reach (the listing,
//! the read, the update and the delete this suite drove without a token);
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and the
//! envelope a value outside them earns; and `crate::modelled_input_refusal` keeps the refusals
//! the model's own constraints declare.
