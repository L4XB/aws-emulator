// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a create stating no `ClientToken`
//! writes nothing because it is refused for that member — is not this service's rule. The
//! member is OPTIONAL: the model tags it `@idempotencyToken` rather than `@required` and its
//! own documentation says "The SDK generates one automatically when the field is omitted", so
//! a create that omits it is SERVED and mints its resource, idempotent on nothing. A value the
//! member CANNOT carry is refused by the member's own `@length` 1..64 and `@pattern`
//! `^[\u0021-\u007E]+$`, in AWS's constraint envelope, and such a create writes nothing.
//!
//! Where this suite's cases live now: the payload table it drove — a create carrying nothing
//! but the required member, a description, tags, a storage configuration at each published
//! retention bound, and the published bounds of the name grammar — is in
//! `crate::a_call_omitting_the_idempotency_token_is_served`, now asserting that each such
//! create is served and reads back through its own Describe;
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and what a
//! create refused for one leaves behind; and `crate::a_refused_create_joins_no_enumeration`
//! keeps what a create refused in any of this service's modelled classes leaves for a later
//! read of the collection it would have joined.
