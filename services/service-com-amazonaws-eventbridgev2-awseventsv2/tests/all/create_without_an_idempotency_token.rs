// SPDX-License-Identifier: CC0-1.0

//! Retired: this suite's cases live in `crate::a_call_states_its_idempotency_token` and
//! `crate::idempotency_token_value_boundary`, which pin the whole rule about this service's
//! `ClientToken` member.
//!
//! A call whose input declares the member is refused `400` `InvalidInputException` /
//! "ClientToken is required" when the request states it not at all, and refused in AWS's
//! constraint envelope when it states a value the member cannot carry — a value of zero length
//! among them, which the member's own `@length` 1..64 and `@pattern` exclude. Those suites
//! drive the rule over every call that takes the member, and carry on the one case of this
//! suite that was never about the token: the operations that take none at all, served without
//! one. `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
