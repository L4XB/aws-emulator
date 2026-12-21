// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that a call whose input declares `ClientToken` is refused
//! when the request states that member not at all — is NOT this service's rule. The model does not
//! mark the member `@required` and documents the trait on it as a client-side default ("The SDK
//! generates one automatically when the field is omitted"), so a request leaving it out states
//! nothing this service refuses: the call is served, as a non-idempotent one.
//!
//! The rule, and the cases that drive it over every call whose input declares the member — the
//! three creates and the rotation of a webhook credential — live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
