// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about ONE member are stated in, which this service states PER
//! MEMBER rather than per constraint class.
//!
//! One value can break two requirements of the member that carries it at once — a `@length`
//! bound and the `@pattern` beside it — and the refusal then carries a clause about each,
//! joined in one counted envelope ([`super`] owns the words, this module owns only their
//! order). Which of the two comes FIRST is not derivable from the constraint classes: this
//! service's recorded refusals state a member's length FLOOR before its EXPRESSION almost
//! everywhere (`workflowId` under `ListExecutions`' `len 19..19`, `executionId` under
//! `DescribeExecution`'s `len 36..36`), and the opposite for every member listed in
//! [`EXPRESSION_BEFORE_BOUND`] — `serverId`, whose refusals are recorded expression-first
//! both for a value UNDER its length minimum and for one OVER its maximum, though its target
//! shape declares the very same two constraint classes, in the same order, with the same
//! bound as `WorkflowId`
//! (`smithy_query(query="shape",shape="com.amazonaws.transfer#ServerId,com.amazonaws.transfer#WorkflowId")`
//! reports `len 19..19` plus a `@pattern` for both). Neither the constraint classes, nor
//! which bound was broken, nor the shape's declaration order separates those, so the member
//! a clause names is the key, held here as data with the shared floor-first order as what
//! every member not listed keeps.
//!
//! What is NOT per member: the clauses themselves, their member paths and their requirements,
//! which stay exactly as the framework's walk collected them; the two orders a member's
//! clauses are stated in, which are the fleet's own
//! (`service_common::validation_message::in_pattern_first_order` and
//! `in_length_floor_first_order`); and the order of the MEMBERS of one message, which stays
//! the order the walk found them. Only WHICH members are stated expression-first is decided
//! here, so a listed member cannot be worded differently from an unlisted one.

use smithy_server_runtime::Violation;

/// The members whose refusals are recorded stating a `@pattern` clause BEFORE the `@length`
/// clause the same value broke, by the member path a clause names the value at.
///
/// Everything else keeps the floor-first order the fleet states, which is what this service's
/// other recorded refusals carry. An entry is added only for a member whose OWN refusals are
/// recorded expression-first — nothing is inferred from a neighbouring member — and a key
/// that explains both orders from the model would replace this table rather than extend it.
const EXPRESSION_BEFORE_BOUND: &[&str] = &["serverId"];

/// Whether the clauses about the member `path` are stated with that member's expression
/// clause first.
fn states_the_expression_first(path: &str) -> bool {
    EXPRESSION_BEFORE_BOUND.contains(&path)
}

/// `violations` in the order one refusal of this service states them: the clauses about a
/// recorded member stated expression-first, those about every other member floor-first, and
/// each member where the walk first reported it.
///
/// Neither order is written here — both are the fleet's own
/// (`service_common::validation_message::in_pattern_first_order`,
/// `in_length_floor_first_order`), each applied to the WHOLE refusal and then read for the
/// member it is to state, which is what makes this a GATE on those orders rather than a
/// second copy of either. A message with no clause about a recorded member is handed back in
/// the shared floor-first order, which is nearly every refusal.
///
/// Each order is computed ONCE over the whole refusal rather than per member, and the walk
/// hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub(super) fn in_recorded_clause_order(violations: &[Violation]) -> Vec<&Violation> {
    use ::service_common::validation_message::{
        in_length_floor_first_order, in_pattern_first_order,
    };

    let floor_first = in_length_floor_first_order(violations);
    if !violations
        .iter()
        .any(|violation| states_the_expression_first(&violation.path))
    {
        return floor_first;
    }
    let expression_first = in_pattern_first_order(violations);
    let mut stated: Vec<&Violation> = Vec::with_capacity(violations.len());
    let mut grouped: Vec<&str> = Vec::new();
    for violation in floor_first {
        if !states_the_expression_first(&violation.path) {
            stated.push(violation);
            continue;
        }
        // The whole member at its FIRST clause, in the order that member is stated in; its
        // later clauses were stated with it.
        if grouped.contains(&violation.path.as_str()) {
            continue;
        }
        grouped.push(violation.path.as_str());
        stated.extend(
            expression_first
                .iter()
                .copied()
                .filter(|clause| clause.path == violation.path),
        );
    }
    stated
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// A violation of the length FLOOR of `path`.
    fn floor(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MinLength(19),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the length CEILING of `path`.
    fn ceiling(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(19),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern("^s-([0-9a-f]{17})$".to_string()),
            value: None,
            sensitive: false,
        }
    }

    /// The member paths and whether each clause is the expression's, as the pairs an order
    /// is compared by.
    fn stated(violations: &[&Violation]) -> Vec<(String, bool)> {
        violations
            .iter()
            .map(|violation| {
                (
                    violation.path.clone(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    /// One row of the table below: the case, the clauses as collected, and the paths and
    /// constraint classes in the order stated.
    type Row = (
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, bool)>,
    );

    /// RULE: a recorded member's expression clause is stated first — whichever length bound
    /// the value also broke — every other member keeps the shared floor-first order, and the
    /// members themselves stay where the walk reported them.
    #[test]
    fn only_a_recorded_member_states_its_expression_clause_first() {
        // (case, the clauses as collected, the paths and classes as stated)
        let rows: Vec<Row> = vec![
            (
                "a recorded member under its length minimum: the expression leads",
                vec![floor("serverId"), expression("serverId")],
                vec![("serverId", true), ("serverId", false)],
            ),
            (
                "the same member over its length maximum: the expression leads too",
                vec![ceiling("serverId"), expression("serverId")],
                vec![("serverId", true), ("serverId", false)],
            ),
            (
                "the clauses already collected expression-first: unchanged",
                vec![expression("serverId"), floor("serverId")],
                vec![("serverId", true), ("serverId", false)],
            ),
            (
                "an unlisted member under its minimum: the floor leads",
                vec![expression("workflowId"), floor("workflowId")],
                vec![("workflowId", false), ("workflowId", true)],
            ),
            (
                "an unlisted member over its maximum: the expression leads, as it always did",
                vec![ceiling("userName"), expression("userName")],
                vec![("userName", true), ("userName", false)],
            ),
            (
                "both kinds of member at once: each in its own order, where it was found",
                vec![
                    floor("workflowId"),
                    expression("workflowId"),
                    floor("serverId"),
                    expression("serverId"),
                ],
                vec![
                    ("workflowId", false),
                    ("workflowId", true),
                    ("serverId", true),
                    ("serverId", false),
                ],
            ),
            (
                "one clause about a recorded member: nothing to order",
                vec![floor("serverId"), floor("userName")],
                vec![("serverId", false), ("userName", false)],
            ),
        ];

        for (case, collected, expected) in rows {
            let actual = stated(&in_recorded_clause_order(&collected));
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(path, pattern)| (path.to_string(), pattern))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
