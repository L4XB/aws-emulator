// SPDX-License-Identifier: CC0-1.0

//! Moved: the cases this suite drove live in `crate::a_call_states_its_idempotency_token`,
//! which drives the whole rule over every call whose input declares `ClientToken` — the three
//! creates and the rotation of a webhook credential — over the payloads a create can carry,
//! over a bus that is there and one that is not, and over the operations the rule does not
//! reach.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and the
//! envelope a value outside them earns; `crate::request_parameters_decide_before_resolution`
//! keeps the ordering (a parameter read from the request alone is answered before the resource
//! the request names is resolved); and `crate::modelled_input_refusal` keeps the refusals the
//! model's own constraints declare.
