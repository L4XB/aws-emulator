// SPDX-License-Identifier: CC0-1.0

//! Where ONE operation names a different value SET for a member this service checks itself
//! than the set recorded beside that member (`super::SERVICE_CHECKED_ENUMS`).
//!
//! The set a refusal publishes follows the OPERATION that was served, exactly as the FORM of
//! its clause does (`super::CHECKED_ENUM_CLAUSE_OVERRIDES`): one member, one trait, and a
//! sentence per operation. Nothing in the model distinguishes them — the difference is the
//! service's own wording — so this is the only place it is recorded, and an operation later
//! observed to publish another set is a row here.

use super::StatedEnumSets;

/// The member that reports what a write returns, as the request validator names it.
const RETURN_VALUES_MEMBER: &str = "returnValues";

/// The set the KEYED UPDATE publishes for that member, which spells the value that reports the
/// updated attributes the way the member's own enum declares it — `UPDATED_NEW`
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ReturnValue")` gives
/// `NONE ALL_OLD UPDATED_OLD ALL_NEW UPDATED_NEW`) — while the single-item PUT publishes the
/// service's own `UPDATE_NEW` for it (`super::SERVICE_CHECKED_ENUMS`). Two operations, one
/// member, two sentences; the order is the one both of them read the set out in, with the value
/// that reports nothing last.
const UPDATE_RETURN_VALUES: &[&str] = &["ALL_OLD", "UPDATED_OLD", "ALL_NEW", "UPDATED_NEW", "NONE"];

/// The rows: the operation, the member, and the sets that operation's clauses about it name.
const CHECKED_ENUM_SET_OVERRIDES: &[(&str, &str, StatedEnumSets)] = &[(
    "UpdateItem",
    RETURN_VALUES_MEMBER,
    StatedEnumSets {
        requirement_alone: UPDATE_RETURN_VALUES,
        // The clause naming the member path and the rejected value states the order this
        // service publishes for the enum, which is the same for every operation that states
        // it: only the requirement-alone sentence differs here.
        path_and_value: super::PUBLISHED_RETURN_VALUE_ORDER,
    },
)];

/// The set overrides `operation` states, as the members-and-sets the refusal of that operation
/// reads them off.
pub(super) fn overrides(operation: &str) -> Vec<(&'static str, StatedEnumSets)> {
    CHECKED_ENUM_SET_OVERRIDES
        .iter()
        .filter(|(named, _, _)| *named == operation)
        .map(|(_, member, sets)| (*member, *sets))
        .collect()
}
