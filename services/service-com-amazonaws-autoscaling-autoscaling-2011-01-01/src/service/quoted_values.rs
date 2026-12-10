// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a constraint refusal's clause: the bytes the caller submitted, however
//! long they were, and the collection a collection-valued member held.
//!
//! # The gap this closes
//!
//! An AWS constraint-validation message is built from the REQUEST — `1 validation error
//! detected: Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`
//! — and the value between the quotes is the caller's own: it is the only place the server
//! reports the offending input back, so a caller comparing the echo against what it sent has
//! to find its own value there. The framework's own constraint walk writes something else at
//! two positions:
//!
//! * a value longer than its own ceiling is rendered as a byte-bounded prefix followed by
//!   `... [<n> bytes]`, which is wire text AWS never emits — so every refusal of a member
//!   value longer than that ceiling quoted something the caller never submitted. A tag value
//!   one character past its `@length` maximum is exactly such a value.
//! * a COLLECTION has no text rendering at all, so a list over its own `@length` is
//!   summarised as `<n> items` — a value no caller sent, and one that hides WHICH elements
//!   were submitted. AWS states the list itself, `[<element>, …]`.
//!
//! Neither rule is this service's own: both renderings live in `service_common`
//! ([`quoting_the_whole_submitted_value`], [`quoting_the_submitted_collection`]), shared
//! with every other emulated service whose recordings show them, so what one clause quotes
//! cannot drift per crate. This module is the ONE place this service asks for them, so the
//! value half of a clause is decided once however many layers state a clause.
//!
//! # Why it cannot be decided in the refusal seam
//!
//! `Service::override_refusal` is handed the violations ALONE — by then the value the
//! framework elided is gone, and the collection a clause should quote was never on a
//! violation at all. Restoring either takes the request, so it happens where the request
//! still is: in the per-operation wrapper that words this service's clauses
//! ([`crate::service::constraint_clauses`]), which pairs each violation with how a clause
//! can state the value it is about ([`SubmittedEcho`], collected by the walk that owns every
//! bound on what one clause may quote).
//!
//! # Which clauses are touched
//!
//! Exactly the two above, and only their value halves. A clause the framework wrote from
//! anything else — a value with no text rendering, a collection the echo bounds declined to
//! render, the `null` an absent member is stated with — keeps the framework's own text,
//! which is the fail-safe direction: the clause still names the member, the requirement and
//! the bound that was broken.

use service_common::validation::SubmittedEcho;
use service_common::validation_message::{
    quoting_the_submitted_collection, quoting_the_whole_submitted_value,
};
use smithy_server_runtime::Violation;

/// `violation` with the value half of its clause as AWS states one: the whole value the
/// caller submitted where the framework elided it, and the collection the caller submitted
/// where the framework summarised one.
///
/// The two restorings are about DIFFERENT clauses — one about a value the walk elided, the
/// other about a collection it summarised — so each leaves the other's alone and the order
/// of the two does not matter. `echo` is how a clause can state the value this violation is
/// about, as the collecting walk recorded it.
pub(crate) fn quoted(violation: Violation, echo: SubmittedEcho) -> Violation {
    let whole = quoting_the_whole_submitted_value(violation, &echo);
    quoting_the_submitted_collection(whole, echo)
}

#[cfg(test)]
mod tests {
    use super::quoted;
    use service_common::validation::SubmittedEcho;
    use smithy_server_runtime::{Violation, ViolationKind};

    /// One violation of `kind` whose clause the walk stored `stored` as the value half of.
    fn violation(kind: ViolationKind, stored: &str) -> Violation {
        Violation {
            path: "lifecycleHookNames".to_string(),
            kind,
            value: Some(stored.to_string()),
            sensitive: false,
        }
    }

    /// RULE: the value half of a clause is the value the request carried — in full for a
    /// value the walk elided, and as the collection for a collection the walk summarised —
    /// and the framework's own text everywhere else.
    ///
    /// The rows differ in WHAT the walk stored, which is what the rule generalises over: an
    /// elision of a long value, a list's size summary, a value the walk already stored whole,
    /// and a value the walk could not render at all.
    #[test]
    fn a_clause_quotes_the_value_the_request_carried() {
        let long = "n".repeat(300);
        let elided = format!("{}... [{} bytes]", &long[..256], long.len());
        // (case, the violation, how a clause can state the value, the value half it states)
        let rows: [(&str, Violation, SubmittedEcho, String); 4] = [
            (
                "a value the walk elided",
                violation(ViolationKind::MaxLength(255), &elided),
                SubmittedEcho::Rendered(long.clone()),
                long.clone(),
            ),
            (
                "a list the walk summarised",
                violation(ViolationKind::MaxLength(50), "3 items"),
                SubmittedEcho::Rendered("[a, b, c]".to_string()),
                "[a, b, c]".to_string(),
            ),
            (
                "a value the walk already stored whole",
                violation(ViolationKind::Pattern("[a-z]+".to_string()), "launch.wait"),
                SubmittedEcho::Rendered("launch.wait".to_string()),
                "launch.wait".to_string(),
            ),
            (
                "a value the walk could not render",
                violation(ViolationKind::MaxLength(50), "4 items"),
                SubmittedEcho::Unrendered,
                "4 items".to_string(),
            ),
        ];
        for (case, violation, echo, expected) in rows {
            let stated = quoted(violation, echo);
            assert_eq!(
                stated.value.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: unexpected value half, got {:?}",
                stated.value
            );
        }
    }
}
