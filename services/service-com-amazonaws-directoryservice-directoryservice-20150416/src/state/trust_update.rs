// SPDX-License-Identifier: CC0-1.0

//! WHICH TRUST RELATIONSHIPS AN UPDATE CAN BE ASKED FOR, and which refusal one asked for
//! from any other state is answered with.
//!
//! `UpdateTrust` "updates the trust that has been set up between your Managed Microsoft AD
//! directory and an self-managed Active Directory"
//! (`smithy_query(query="doc",shape="UpdateTrust")`), and the one member of the relationship
//! it changes is the selective authentication its request names. What it does NOT change is
//! the relationship's `TrustState`: that state describes the establishment and verification
//! of the trust, and Directory Service reports the relationship in the state it already held
//! once the setting has been updated — so the update owes the clock no transition, and
//! whatever transition the relationship ALREADY owes (a create still being established, a
//! verification still running) falls due exactly as it would have.
//!
//! The states it CANNOT be asked for are the ones in which the relationship EXISTS but its
//! establishment or last act failed (`Failed`, `VerifyFailed`, `UpdateFailed`): such a
//! relationship is there to be read, and has nothing to update — so the update is refused by
//! naming the state it was asked for from, the way a verification asked for from such a state
//! is ([`super::cannot_verify_trust`]). A relationship the account no longer holds is not one
//! of them: a delete takes the record away with the call that ordered it, so the handler's
//! own lookup refuses the id as an entity that is not there, exactly as an id this service
//! never minted is refused.
//!
//! Kept beside the state struct rather than inside the handler because the set below is the
//! same fact about a stored relationship that the refused verification turns on
//! ([`super::VERIFIABLE_TRUST_STATES`]), and one fact cannot be worded in two places.

/// The `TrustState` values a trust relationship can be UPDATED from: the states in which the
/// relationship EXISTS and nothing has failed or torn it down.
///
/// The same set a verification is accepted from ([`super::VERIFIABLE_TRUST_STATES`]), and for
/// the same reason: an update changes the Amazon Web Services side a create established, so
/// it needs a relationship there is something to change about.
pub const UPDATABLE_TRUST_STATES: [&str; 5] = super::VERIFIABLE_TRUST_STATES;

/// Why an update of a stored relationship cannot be served: the class the module header sets
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateRefusal {
    /// The relationship is there, in a state it cannot be updated from.
    NotInThatState,
}

/// Which refusal an update of a relationship in `trust_state` is answered with, or `None`
/// when the update is served.
///
/// Decided from the stored record's own state, so it holds for every relationship this
/// service ever puts in one of those states rather than for the ones a caller happens to
/// name.
#[must_use]
pub fn update_refusal(trust_state: &str) -> Option<UpdateRefusal> {
    (!UPDATABLE_TRUST_STATES.contains(&trust_state)).then_some(UpdateRefusal::NotInThatState)
}

/// The `InvalidParameterException` message for an update asked for from a `TrustState` a
/// trust that EXISTS cannot be updated from ([`UpdateRefusal::NotInThatState`]).
///
/// Directory Service words it as the state it refused from — the sentence shape a refused
/// verification of a trust carries ([`super::cannot_verify_trust`]), with the act this call
/// performs — so the variable part is the state the stored relationship is in.
/// [`super::refusal`] appends the request id, once.
pub fn cannot_update_trust(trust_state: &str) -> String {
    format!("Cannot update trust in state: {trust_state}")
}
