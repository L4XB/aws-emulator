// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in `crate::a_call_states_its_idempotency_token`,
//! which is where the rule about this service's idempotency token lives — a call whose input
//! declares `ClientToken` is refused `400` `InvalidInputException` / "ClientToken is required"
//! when the request states that member not at all, decided from the request alone and so ahead
//! of any resource the request names, and a create refused for it writes nothing.
//!
//! The payload table this suite drove — a create carrying nothing but the required member, a
//! description, tags, a storage configuration at each published retention bound, and the
//! published bounds of the name grammar — is there too;
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and what a
//! create refused for one leaves behind; and `crate::a_refused_create_joins_no_enumeration`
//! keeps what a create refused in any of this service's modelled classes leaves for a later
//! read of the collection it would have joined.
