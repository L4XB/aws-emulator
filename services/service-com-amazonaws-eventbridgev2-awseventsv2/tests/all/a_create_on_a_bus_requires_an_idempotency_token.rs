// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in
//! `crate::a_call_states_its_idempotency_token`, which is where the rule about `ClientToken`
//! lives, beside `crate::idempotency_token_value_boundary` for the values that member may
//! carry.
//!
//! A create of a resource ON a bus that states no `ClientToken` is refused for the MEMBER —
//! `400` `InvalidInputException` / "ClientToken is required" — rather than answered about the
//! bus it names, because the member is read from the request alone and so stands ahead of
//! resolving that bus; the same create stating a token is answered about the bus, which is the
//! not-found refusal when it does not exist
//! (`crate::request_parameters_decide_before_resolution` keeps the ordering over this
//! service's other parameters). `crate::modelled_input_refusal` keeps the refusals the model's
//! own constraints declare.
