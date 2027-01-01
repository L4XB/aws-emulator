// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` this front door applies itself, stated beside the clauses the
//! boundary walk did write.
//!
//! A member's constraints are rules about the REQUEST, so a value breaking several of them
//! earns a clause for EACH, all inside one counted refusal — the member's expression ahead of
//! the bounds on it, because the expression is the shape of the value and a bound is a measure
//! of it. The framework's boundary walk cannot apply the one expression this model declares (a
//! character-class INTERSECTION is not syntax its engine compiles, and an expression it cannot
//! compile is treated as matching), so that walk reports the member's `@length` alone and the
//! expression is left to this service. A handler applies it to a request nothing else was
//! wrong with (`crate::state::check_scaling_plan_name`); this module applies it to a request
//! the walk ALREADY refused, so the clause the caller is owed is not dropped because another
//! clause was earned at the same member.
//!
//! Nothing of the sentence is spelled here: the violation is the one
//! `crate::state::scaling_plan_name_pattern_violation` derives, the clause and the envelope are
//! the framework's, and the order the clauses are stated in is the shared one
//! ([`in_pattern_first_order`]).
//!
//! The TOP-LEVEL member is the one position reached from here. A constraint broken by an ENTRY
//! of the list of that same shape is stated at the list, in a clause that already nests every
//! requirement the element shape declares — the expression among them
//! ([`super::element_constraint_clauses`]) — so an entry outside the expression is reported by
//! that clause and must not be counted a second time.

use ::service_common::validation::named_byte_count;
use ::service_common::validation_message::in_pattern_first_order;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// `violations` with the clause for a plan name outside the modelled expression added where
/// the request earned one, and every clause in the order this front door states them.
///
/// The value is read from the first clause at that member that still CARRIES one, so a clause
/// whose value half is withheld or elided does not keep the expression clause from being
/// stated. A refusal that earned no clause at the name member, and one whose name the
/// expression admits, is handed back in that same order with nothing added — and for a refusal
/// carrying no expression clause at all the order is the walk's own, since the shared ordering
/// is a stable sort that separates only a member's expression from that member's bounds.
pub(super) fn also_stating_the_unapplied_pattern(violations: &[Violation]) -> Vec<Violation> {
    let member = crate::state::scaling_plan_name_path();
    let mut stated: Vec<Violation> = violations.to_vec();
    let already_stated = stated
        .iter()
        .any(|violation| violation.path == member && is_pattern(violation));
    let outside = match already_stated {
        true => None,
        false => stated
            .iter()
            .filter(|violation| violation.path == member)
            .find_map(outside_the_pattern),
    };
    if let Some(outside) = outside {
        stated.push(outside);
    }
    in_pattern_first_order(&stated)
        .into_iter()
        .cloned()
        .collect()
}

/// Whether `violation` is the one about a member's expression.
fn is_pattern(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::Pattern(_))
}

/// The expression violation the value `violation` was reported for also earns, and `None`
/// where there is none to add.
///
/// The value is read from the clause the walk wrote, which is the value the request carried:
/// the wrapper that holds the request has already restored the whole of it
/// ([`super::submitted_values`]). Two readings are left alone, because neither IS that value —
/// a clause whose value half the walk WITHHELD, and an echo past the ceiling that wrapper
/// restores up to, which carries the framework's own elision marker in place of the tail
/// ([`named_byte_count`]).
fn outside_the_pattern(violation: &Violation) -> Option<Violation> {
    let value = violation.value.as_deref()?;
    if violation.sensitive || named_byte_count(value).is_some() {
        return None;
    }
    crate::state::scaling_plan_name_pattern_violation(&violation.path, value)
}
