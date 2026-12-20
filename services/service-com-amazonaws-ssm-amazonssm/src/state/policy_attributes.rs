// SPDX-License-Identifier: CC0-1.0

//! What a `Policies` document's own attributes have to STATE for a policy to configure
//! anything, and the sentences a policy that states less is refused with.
//!
//! One concern — what makes a policy READABLE — beside the policy types and the clock that
//! performs them ([`super::parameter_policies`]), so the attribute rules a write is held to
//! live in one place. Every name stays reachable as `crate::state::<name>` through [`super`]'s
//! re-export.

use super::*;

/// The generation of the policy document Parameter Store reads: every policy the service's own
/// examples carry states `"Version": "1.0"` (`PutParameter`'s `Policies` doc), and no other
/// generation is published.
pub const POLICY_VERSION: &str = "1.0";

/// What a policy stating a generation other than [`POLICY_VERSION`] is refused with.
///
/// RECORDED BEHAVIOUR: wholly fixed text — the sentence states that the version is not one the
/// service reads and carries nothing of the request, not the version the policy stated.
pub const UNSUPPORTED_POLICY_VERSION: &str = "Unsupported policy version.";

/// What a policy that states no attribute map at all is refused with.
///
/// RECORDED BEHAVIOUR: wholly fixed text naming the member a policy cannot be read without —
/// `Attributes` — and nothing of the request: what such a caller has to add is the map, not a
/// particular attribute of it (which is [`missing_policy_attribute_message`], the sentence a
/// policy whose map lacks the attribute its TYPE needs is refused with).
pub const MISSING_POLICY_ATTRIBUTES: &str = "Mandatory policy attribute Attributes is missing.";

/// The attributes a policy of `policy_type` has to STATE for it to configure anything, in the
/// order a refusal names them.
///
/// Each policy type states the one thing it configures in its own attributes: an `Expiration`
/// states WHEN the parameter expires, so it carries the instant
/// ([`POLICY_ATTRIBUTE_TIMESTAMP`]); a notification states how long before that instant, or
/// after the last change, it is raised, so it carries the count and the unit that count is
/// measured in ("notification before or after the expiration time is reached, in units of days
/// or hours", `PutParameter`'s `Policies` doc). A policy missing one of them configures nothing
/// that could ever act, so the put is refused rather than stored
/// ([`missing_policy_attribute_message`]).
pub fn required_policy_attributes(policy_type: &str) -> &'static [&'static str] {
    match policy_type {
        POLICY_TYPE_EXPIRATION => &[POLICY_ATTRIBUTE_TIMESTAMP],
        POLICY_TYPE_EXPIRATION_NOTIFICATION => &[
            parameter_policies::POLICY_ATTRIBUTE_BEFORE,
            POLICY_ATTRIBUTE_UNIT,
        ],
        POLICY_TYPE_NO_CHANGE_NOTIFICATION => &[
            parameter_policies::POLICY_ATTRIBUTE_AFTER,
            POLICY_ATTRIBUTE_UNIT,
        ],
        _ => &[],
    }
}

/// What a policy that states none of the attributes its type needs is refused with
/// ([`required_policy_attributes`]).
///
/// RECORDED BEHAVIOUR: which sentence it is turns on WHICH attribute is missing, and both are
/// fixed text around one variable part read off the submitted policy document. The attribute an
/// `Expiration` policy is nothing without — the instant it comes due — is stated as the POLICY
/// that cannot be read without it (`A valid Expiration policy must have an attribute of
/// Timestamp.`); every other mandatory attribute is stated as the attribute that is missing
/// (`Mandatory policy attribute Before is missing.`), the same sentence the attribute map
/// itself is stated by ([`MISSING_POLICY_ATTRIBUTES`]).
pub fn missing_policy_attribute_message(policy_type: &str, attribute: &str) -> String {
    if policy_type == POLICY_TYPE_EXPIRATION && attribute == POLICY_ATTRIBUTE_TIMESTAMP {
        return format!("A valid {policy_type} policy must have an attribute of {attribute}.");
    }
    format!("Mandatory policy attribute {attribute} is missing.")
}

/// Whether `value` is the COUNT a notification's lead or lag is stated as.
///
/// A notification is raised a period before or after an instant, and a period is a number of
/// whole units of time that has to be at least one: "0 days before" names no instant to be
/// notified at, and neither does a fraction of a unit or a count with a sign. So the value is
/// read as a run of decimal digits standing for a number above zero — the form a document
/// writes one in, whether it spells the count as a JSON string or as a JSON number.
pub fn is_policy_period(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|digit| digit.is_ascii_digit())
        && value.bytes().any(|digit| digit != b'0')
}

/// What a policy attribute stating a period that is no such count is refused with
/// ([`is_policy_period`]).
///
/// RECORDED BEHAVIOUR: the sentence names the ATTRIBUTE the value arrived under and the form
/// that attribute has to be in; the value itself is not echoed back, so the only variable part
/// is the attribute name, taken from the submitted policy document.
pub fn invalid_policy_period_message(attribute: &str) -> String {
    format!("Attribute {attribute} must be a positive integer.")
}
