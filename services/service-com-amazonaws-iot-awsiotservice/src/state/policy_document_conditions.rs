// SPDX-License-Identifier: CC0-1.0

//! What a policy statement's `Condition` block may name: the condition operators the IAM
//! policy language DEFINES, and how a clause naming anything else is read.
//!
//! An IoT policy document is an IAM-grammar JSON policy
//! ([`super::validate_policy_document`]), and a statement's `Condition` is a map keyed by a
//! condition OPERATOR — the comparison the clause performs — whose own set the language
//! fixes. A clause keyed by a name outside that set states a comparison nothing can
//! perform, so the document describes no authorization decision at all and is refused
//! rather than stored and evaluated.
//!
//! The operator names come from the IAM User Guide's condition-operator reference (*IAM
//! JSON policy elements: Condition operators*): the string, numeric, date, boolean, binary,
//! IP-address, ARN and existence comparisons, each of which may be written under a set
//! qualifier ([`SET_QUALIFIERS`]) and with the suffix that makes it hold for a key the
//! request carries no value for ([`IF_EXISTS_SUFFIX`]) — except the existence operator,
//! which that suffix is not defined for because it already asks about presence.
//!
//! This is the set the LANGUAGE defines, which is a different question from which of them
//! an evaluator can decide: what this emulator's policy evaluation decides is
//! `service_common::iam_authorization`'s own reading, and a document may legitimately name
//! an operator that evaluation leaves undecided.
//!
//! The catalogue and the reading of an operator's spelling are the TREE's one reading of
//! them (`::service_common::iam_policy`), re-exported here under the names this service's
//! grammar reads them by, so no two services can come to differ about which operators the
//! language defines. What stays here is the one clause that is about an operator's VALUES
//! ([`condition_compares_a_non_address`]).

/// The condition operators the IAM policy language defines — the shared catalogue.
pub use ::service_common::iam_policy::CONDITION_OPERATORS;

/// The existence operator, which the `IfExists` suffix is NOT defined for: it already asks
/// whether the key is present, so the two together name no comparison.
pub use ::service_common::iam_policy::CONDITION_NULL_OPERATOR as NULL_OPERATOR;

/// The qualifiers a clause over a MULTI-VALUED key may be written under, ahead of the
/// operator itself (`ForAllValues:StringEquals`).
pub use ::service_common::iam_policy::CONDITION_SET_QUALIFIERS as SET_QUALIFIERS;

/// The suffix that makes a comparison hold for a key the request carries no value for
/// (`StringEqualsIfExists`), defined for every operator but [`NULL_OPERATOR`].
pub use ::service_common::iam_policy::CONDITION_IF_EXISTS_SUFFIX as IF_EXISTS_SUFFIX;

/// Whether `clause` names a condition operator the policy language defines — the operator
/// itself, optionally under one [`SET_QUALIFIERS`] qualifier and optionally carrying
/// [`IF_EXISTS_SUFFIX`].
pub use ::service_common::iam_policy::names_condition_operator;

/// The first clause of a statement's `Condition` block naming no condition operator.
pub use ::service_common::iam_policy::unknown_condition_type;

/// The comparison `clause` performs, and whether it is written to hold for a key the
/// request carries no value for.
use ::service_common::iam_policy::condition_comparison as comparison;

/// The operators whose values are ADDRESSES: "IP address condition operators let you
/// construct `Condition` elements that restrict access based on comparing a key to an IPv4
/// or IPv6 address or range of IP addresses" (the IAM condition-operator reference).
pub const IP_ADDRESS_OPERATORS: &[&str] = &["IpAddress", "NotIpAddress"];

/// Whether a clause of `statement`'s `Condition` block compares a key against something
/// that is no IP ADDRESS at all.
///
/// An address comparison is only a comparison if what it states is an address: "you can use
/// a /32 prefix size to specify a single IP address", so each value is either one address or
/// one network of them, and anything else — text that is no address, a number, a nested
/// object — states a comparison nothing can perform. Both halves of the operator pair are
/// read, since a negated comparison compares the same values.
#[must_use]
pub fn condition_compares_a_non_address(statement: &::serde_json::Value) -> bool {
    let Some(clauses) = statement
        .get("Condition")
        .and_then(::serde_json::Value::as_object)
    else {
        return false;
    };
    clauses.iter().any(|(clause, keys)| {
        let (operator, _) = comparison(clause);
        if !IP_ADDRESS_OPERATORS
            .iter()
            .any(|named| named.eq_ignore_ascii_case(operator))
        {
            return false;
        }
        keys.as_object()
            .into_iter()
            .flatten()
            .any(|(_, stated)| !states_addresses(stated))
    })
}

/// Whether a clause's value states addresses: one address or network, or a list of them.
fn states_addresses(stated: &::serde_json::Value) -> bool {
    match stated {
        ::serde_json::Value::String(one) => is_an_address(one),
        ::serde_json::Value::Array(many) => many
            .iter()
            .all(|value| value.as_str().is_some_and(is_an_address)),
        _ => false,
    }
}

/// Whether `text` names an IP address or a network of them, in either IP version.
///
/// Read by the maintained address parsers rather than by matching the text, so every
/// spelling each form admits is read the way the comparison itself would read it
/// (`service_common::iam_authorization` decides such a clause through the same two).
fn is_an_address(text: &str) -> bool {
    let text = text.trim();
    text.parse::<::std::net::IpAddr>().is_ok() || text.parse::<::ipnet::IpNet>().is_ok()
}
