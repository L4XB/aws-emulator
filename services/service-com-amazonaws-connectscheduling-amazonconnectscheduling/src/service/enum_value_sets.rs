// SPDX-License-Identifier: CC0-1.0

//! The order this service states an enum's value set in when it refuses a value outside it.
//!
//! A refusal of a value outside an enumerated type states WHICH values that type admits
//! (`<Field> must satisfy enum value set: [<values>]`). The values are the model's, but the
//! ORDER they are listed in is the service's own: it is neither the order the model declares
//! them in nor a sort of them, so it cannot be derived from the model and is carried here,
//! one row per enum this service publishes an order for.
//!
//! An enum is recognised by its value SET rather than by the member that carried the rejected
//! value, so every member targeting one enum — of any operation, at any depth — states that
//! enum's set in the one order. An enum this service publishes no order for is stated in the
//! order it was presented in, which is the only order the emulator has a source for.

use std::collections::BTreeSet;

/// The order this service states `ApprovalType`'s value set in.
///
/// Holds exactly the values `crate::ops::types::APPROVAL_TYPE_VALUES` holds — the model's
/// `ApprovalType` enum — in the order this service's own refusal of a value outside the set
/// lists them, which is not the order the model declares them in.
const APPROVAL_TYPE_VALUE_SET: [&str; 2] = ["AUTOMATIC", "AWAIT_APPROVAL"];

/// The order this service states `RuleFailureAction`'s value set in, on the same footing as
/// [`APPROVAL_TYPE_VALUE_SET`]: the values of the model's `RuleFailureAction` enum
/// (`crate::ops::types::RULE_FAILURE_ACTION_VALUES`), in the order its refusal lists them.
const RULE_FAILURE_ACTION_VALUE_SET: [&str; 2] = ["OVERRIDE", "REJECT"];

/// The order this service states `DurationUnit`'s value set in, on the same footing as the two
/// above: the values of the model's `DurationUnit` enum
/// (`crate::ops::types::DURATION_UNIT_VALUES`), reached through the `Duration` a balance
/// carries, in the order its refusal lists them — neither the model's declaration order nor a
/// sort of it.
const DURATION_UNIT_VALUE_SET: [&str; 3] = ["HOURS", "DAYS", "MINUTES"];

/// Every enum value set this service publishes an order for: the three enumerated types a
/// REQUEST member of this service targets (`smithy_query(query="operation",…)` —
/// `ApprovalType` and `RuleFailureAction` directly, `DurationUnit` through `Balance`).
const PUBLISHED_ENUM_VALUE_SETS: &[&[&str]] = &[
    &APPROVAL_TYPE_VALUE_SET,
    &RULE_FAILURE_ACTION_VALUE_SET,
    &DURATION_UNIT_VALUE_SET,
];

/// The order this service states `presented` in, when `presented` is the value set of an enum
/// whose order it publishes ([`PUBLISHED_ENUM_VALUE_SETS`]); `None` for any other value set.
///
/// Matched on the SET of values, so the member, the operation and the depth the value sat at
/// do not enter into it: one enum, one stated order.
#[must_use]
pub(super) fn published_order(presented: &[&str]) -> Option<&'static [&'static str]> {
    let presented: BTreeSet<&str> = presented.iter().copied().collect();
    PUBLISHED_ENUM_VALUE_SETS
        .iter()
        .copied()
        .find(|published| {
            published.len() == presented.len()
                && published.iter().all(|value| presented.contains(value))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every published order holds exactly the values the model declares for that enum,
    /// so a refusal states the model's value set and only its order is this service's.
    #[test]
    fn every_published_order_holds_the_models_own_values() {
        // (case, the published order, the enum's values as the model declares them)
        let rows: &[(&str, &[&str], &[&str])] = &[
            (
                "ApprovalType",
                &APPROVAL_TYPE_VALUE_SET,
                crate::ops::types::APPROVAL_TYPE_VALUES,
            ),
            (
                "RuleFailureAction",
                &RULE_FAILURE_ACTION_VALUE_SET,
                crate::ops::types::RULE_FAILURE_ACTION_VALUES,
            ),
            (
                "DurationUnit",
                &DURATION_UNIT_VALUE_SET,
                crate::ops::types::DURATION_UNIT_VALUES,
            ),
        ];
        for (case, published, declared) in rows {
            let stated: BTreeSet<&str> = published.iter().copied().collect();
            let modelled: BTreeSet<&str> = declared.iter().copied().collect();
            assert_eq!(
                stated, modelled,
                "case {case:?}: expected the published order to hold the model's values \
                 {modelled:?}, got {stated:?}"
            );
            // And the order is found from the set however it is presented, so a value set
            // reaching a refusal in any order is stated in the published one.
            let mut presented: Vec<&str> = declared.to_vec();
            presented.reverse();
            assert_eq!(
                published_order(&presented),
                Some(*published),
                "case {case:?}: expected the published order to be found from the set"
            );
        }
        assert_eq!(
            published_order(&["SOMETHING_ELSE"]),
            None,
            "case \"a set this service publishes no order for\": expected no published order"
        );
    }
}
