// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a call omitting `ClientToken` is
//! refused for that member — is not this service's rule. The member is OPTIONAL on every call
//! that takes it: the model tags it `@idempotencyToken` rather than `@required` and its own
//! documentation says "The SDK generates one automatically when the field is omitted", so a
//! request that states it not at all asks for a call that is idempotent on nothing, and that
//! call is SERVED. Only a value the member CANNOT carry is refused, by the member's own
//! `@length` 1..64 and `@pattern` `^[\u0021-\u007E]+$`, in AWS's constraint envelope like
//! every other bad value.
//!
//! Where this suite's cases live now: `crate::a_call_omitting_the_idempotency_token_is_served`
//! drives the whole rule over every call that takes the member — the three creates and the
//! rotation of a webhook credential — over the payloads a create can carry, over a bus that is
//! there and one that is not, and over what having no replay key costs the caller;
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and the
//! envelope a value outside them earns; `crate::request_parameters_decide_before_resolution`
//! keeps the ordering (a parameter read from the request alone is answered before the resource
//! the request names is resolved); and `crate::modelled_input_refusal` keeps the refusals the
//! model's own constraints declare.
