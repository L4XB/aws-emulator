// SPDX-License-Identifier: CC0-1.0

//! Retired: this suite's cases live in
//! `crate::a_call_omitting_the_idempotency_token_is_served` and
//! `crate::idempotency_token_value_boundary`, which pin the whole rule about this service's
//! `ClientToken` member.
//!
//! The member is OPTIONAL on every call that takes it: a request that OMITS it is served as a
//! call idempotent on nothing, which is what the model says ("The SDK generates one
//! automatically when the field is omitted", and no `@required` on the member), and a value
//! the member cannot carry — a value of zero length among them — is refused by the member's
//! own `@length` 1..64 and `@pattern` in AWS's constraint envelope. Those suites drive the
//! rule over every call that takes the member, and carry on the one case of this suite that
//! was never about the token: the operations that take none at all, served without one.
//! `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
