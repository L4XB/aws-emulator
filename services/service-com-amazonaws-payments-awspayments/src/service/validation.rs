// SPDX-License-Identifier: CC0-1.0

//! How this service states a request whose own members failed validation.
//!
//! The model gives this service a STRUCTURED refusal: `ValidationException` carries a
//! `reason` and a `fieldList` beside its `message` — "the request isn't valid. Check
//! `reason` and `fieldList` for the cause" — and
//! `ValidationExceptionReason$FIELD_VALIDATION_FAILED` is documented as "one or more members
//! failed validation. `fieldList` names them". So the message states only HOW MANY members
//! failed ([`crate::state::refusals::validation_errors_detected`]) and each member's own
//! requirement travels in its `fieldList` entry, where a client reads which member to correct;
//! no submitted value is quoted anywhere in it.
//!
//! The framework's centralized walk validates a request AFTER the handler-facing gate and
//! words its refusal as a bare code and message, which cannot carry `reason` or `fieldList` —
//! so the refusal is produced HERE, in front of the operation, from the same violations that
//! walk would find: [`::service_common::validation::refusing_violations`] runs the framework's
//! own deserializer and `constraints::validate` over the built input, so this layer cannot
//! find a different set of violations from the walk behind it. A request it finds nothing
//! wrong with is handed on unchanged, and a body the codec cannot build an input from at all
//! leaves no member to name, so it is left to the framework's own rendering.
//!
//! Nothing about the SENTENCE each entry states is this module's: the requirement is taken out
//! of the framework's own clause
//! ([`::service_common::validation_message::requirement`]), so a refusal this gate words and
//! one a handler words cannot read differently. The one thing this service chooses is the
//! ORDER an enumerated type's admissible values are listed in, which its recorded refusals
//! show is the walk of a 32-bucket table of those values
//! ([`::service_common::validation_message::in_hashed_enum_order`], the tree's one home for
//! that derivation) rather than the order the model declares them in; it is computed from the
//! values, so it is wired in for EVERY enum of this model rather than for a table of them.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::validation::refusing_violations;
use ::service_common::validation_message::{in_hashed_enum_order, requirement};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

use crate::ops::types::ValidationException;
use crate::state::refusals;

/// The status the model binds `ValidationException` to (`@httpError(400)`), and its wire name.
pub const VALIDATION_STATUS: u16 = 400;
pub const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled refusal of `req`'s own members, or `None` when nothing about them refuses it.
///
/// Every violation the framework's walk would find, stated as this service states them (see
/// the module docs). Only the collecting half is per operation — the input TYPE is what the
/// request is read into — so the wording below is one body for all of them.
#[must_use]
pub fn refusal_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<ValidationException> {
    stated(&refusing_violations::<Op>(protocol, req))
}

/// How this service words the members `violations` refuses, or `None` for none of them.
#[must_use]
fn stated(violations: &[Violation]) -> Option<ValidationException> {
    if violations.is_empty() {
        return None;
    }
    let fields: Vec<(String, String)> = violations
        .iter()
        .map(|violation| (violation.path.clone(), stated_requirement(violation)))
        .collect();
    Some(refusals::field_validation_failed(&fields))
}

/// The requirement one violated member states: the framework's own sentence for what the
/// model declares of it, with an enumerated type's value set listed in the order this
/// service's front door walks its table of those values.
fn stated_requirement(violation: &Violation) -> String {
    requirement(in_hashed_enum_order(violation).kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, as the framework's walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    /// The members of `BalanceType`, in the order the model declares them
    /// (`smithy_query(query="shape",shape="BalanceType")`).
    fn balance_types() -> Vec<String> {
        ["INVOICES_DUE", "INVOICES_PAST_DUE", "OUTSTANDING_CREDIT_MEMOS"]
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// RULE: the message counts the failed members and states nothing else — no member name,
    /// no submitted value — whatever constraint each one broke.
    #[test]
    fn the_message_counts_the_failed_members_and_quotes_nothing() {
        let rows: &[(&str, Vec<Violation>)] = &[
            (
                "one member",
                vec![violation(
                    "balanceType",
                    ViolationKind::EnumValue(balance_types()),
                )],
            ),
            (
                "two members",
                vec![
                    violation("types", ViolationKind::MissingRequiredMember),
                    violation("nextToken", ViolationKind::MinLength(1)),
                ],
            ),
            (
                "a nested member",
                vec![violation(
                    "keys.1.member.identifier",
                    ViolationKind::MaxLength(64),
                )],
            ),
        ];
        for (case, violations) in rows {
            let refusal = stated(violations).unwrap_or_else(|| {
                panic!("case {case:?}: violations must produce a refusal, got none")
            });
            assert_eq!(
                refusal.message,
                format!("{} validation error(s) detected", violations.len()),
                "case {case:?}: expected the count alone, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason,
                refusals::REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected the modelled reason, got {:?}",
                refusal.reason
            );
            let listed: Vec<String> = refusal
                .field_list
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            let expected: Vec<String> = violations
                .iter()
                .map(|violated| violated.path.clone())
                .collect();
            assert_eq!(
                listed, expected,
                "case {case:?}: expected fieldList to name every failed member, got {listed:?}"
            );
        }
        assert!(
            stated(&[]).is_none(),
            "case \"no violation\": a request nothing refuses must not be refused"
        );
    }

    /// RULE: a `fieldList` entry states the requirement the model declares for that member —
    /// the framework's own sentence for the constraint — and never the value the request
    /// carried.
    #[test]
    fn a_field_entry_states_the_requirement_and_not_the_value() {
        // (case, the violation, the requirement it states)
        let rows: &[(&str, ViolationKind, &str)] = &[
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
                "Member must not be null",
            ),
            (
                "a short value",
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                "a long value",
                ViolationKind::MaxLength(2048),
                "Member must have length less than or equal to 2048",
            ),
            (
                "a small number",
                ViolationKind::MinValue("1".to_string()),
                "Member must have value greater than or equal to 1",
            ),
            (
                "a large number",
                ViolationKind::MaxValue("100".to_string()),
                "Member must have value less than or equal to 100",
            ),
            (
                "a value outside a pattern",
                ViolationKind::Pattern("^[a-z0-9-]{1,64}$".to_string()),
                "Member must satisfy regular expression pattern: ^[a-z0-9-]{1,64}$",
            ),
            (
                "a repeated element",
                ViolationKind::UniqueItems,
                "Member must have unique values",
            ),
        ];
        for (case, kind, expected) in rows {
            let stated = stated_requirement(&violation("member", kind.clone()));
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains("whatever the caller sent"),
                "case {case:?}: the requirement must quote no submitted value, got {stated:?}"
            );
        }
    }

    /// RULE: an enumerated type's admissible values are listed in the order this front door
    /// walks its table of them, which is a function of the values and not of the order the
    /// model declares them in.
    #[test]
    fn an_enum_value_set_is_listed_in_the_front_doors_own_order() {
        let stated = stated_requirement(&violation(
            "balanceType",
            ViolationKind::EnumValue(balance_types()),
        ));
        assert_eq!(
            stated,
            "Member must satisfy enum value set: [INVOICES_PAST_DUE, OUTSTANDING_CREDIT_MEMOS, \
             INVOICES_DUE]",
            "case \"BalanceType\": expected the front door's listing order, got {stated:?}"
        );
        // The order belongs to the VALUES, so the order they reach the clause in does not
        // change it: a set with no two values in one bucket is stated alike either way.
        let mut reversed = balance_types();
        reversed.reverse();
        let from_reversed =
            stated_requirement(&violation("balanceType", ViolationKind::EnumValue(reversed)));
        assert_eq!(
            from_reversed, stated,
            "case \"BalanceType reversed\": expected one listing however the values arrive, got \
             {from_reversed:?}"
        );
    }
}
