// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`, which is where the rule about
//! `ClientToken` lives, beside `crate::idempotency_token_value_boundary` for the values that
//! member may carry.
//!
//! The idempotency token a call of this service can be idempotent ON is an OPTIONAL member:
//! a request that omits it is served as a call idempotent on nothing, so a create of a
//! resource ON a bus that omits it IS answered about the bus it names — the not-found refusal
//! when that bus does not exist — because an omitted token stands nowhere ahead of resolving
//! it. A value the member cannot carry is refused from the request alone, before that
//! resolution (`crate::request_parameters_decide_before_resolution`).
//! `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
