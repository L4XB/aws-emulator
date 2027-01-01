// SPDX-License-Identifier: CC0-1.0

//! How this service states a value its request carried OUTSIDE the body, and every other
//! refusal the layers in front of its handlers left to it.
//!
//! # The rule
//!
//! A value bound to the REQUEST LINE — an `@httpQuery` parameter, an `@httpLabel` path
//! segment — is in no request body, so the body-schema validator in front of this service
//! never sees it ([`super::body_refusal`]): the SERVICE judges it, and states it in the
//! envelope AWS words a refusal of its own with — `N validation error(s) detected:` over one
//! clause per violated member, naming the member and the requirement it broke.
//!
//! Two renderings inside that envelope are this service's own, and both are stated by the
//! tree's shared statement of them (`service_common::validation_message`) rather than spelled
//! here, so one constraint cannot be worded differently from the other services stating it:
//!
//! * a value outside an enumerated type's set is stated WITHOUT the value, `Value at
//!   '<member>' failed to satisfy constraint: …`, where every other class quotes the value
//!   the request carried;
//! * the value set itself is listed in the order this service's own validator holds those
//!   values in — a hash table keyed on each value's text, enumerated rather than declared —
//!   which is neither the model's declaration order nor lexicographic
//!   ([`in_hashed_enum_order`], where the width, the fold and the chain direction are written
//!   once for the whole tree). The order is computed from the declared values alone, so it
//!   belongs to the enumerated TYPE: every member targeting one type is listed alike, and a
//!   type the model gains needs no row anywhere.
//!
//! Everything else — the count, the clause, the member paths and each requirement — is the
//! framework's, so nothing about them can drift per crate.
//!
//! # What else reaches this seam
//!
//! The refusal seam behind the door is handed whatever the door did not answer, which is this
//! half of a request and one other thing: a BODY violation whose class the schema validator
//! states no finding about (a `@required` member the request left out, a map below its entry
//! minimum). Such a refusal keeps the framework's own envelope here rather than being
//! reported half in the validator's voice and half in this one.

use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations, in_hashed_enum_order,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service words `refusal`, or `None` to keep the framework's own wording.
///
/// The whole `Service::override_refusal` body: every constraint class is stated, not only the
/// two this service renders its own way, because the envelope, the member paths and each
/// requirement are the framework's — so the only things this changes are the two renderings
/// above.
pub(super) fn stated(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // An authentication refusal is the framework's 403 to word, not ours.
        return None;
    };
    let listed: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    aws_validation_refusal_withholding_violations(&Refusal::Invalid(listed), withholds_value)
}

/// Whether the clause about `violation` states NO value: true for a value outside an
/// enumerated type's set, the one class this service's recordings show stating the member and
/// its value set alone.
///
/// Decided from the VIOLATION rather than from its member path, because the same member
/// states its value for one requirement and withholds it for another — a query parameter
/// outside its length is quoted, one outside its value set is not — so no set of member names
/// can express it.
fn withholds_value(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::EnumValue(_))
}

#[cfg(test)]
mod tests {
    //! The two renderings this seam owns, over the violations themselves. Every class a
    //! request CAN reach is driven end to end over the router in
    //! `tests/all/request_line_refusal_wording.rs`.

    use super::*;

    /// A violation of `kind` at `path`, carrying the value the walk stored for it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a value outside an enumerated type's set is stated as the member and the set the
    /// value had to come from, in the validator's own table order, and with the value the
    /// request sent left out.
    #[test]
    fn an_enumerated_set_is_listed_in_the_table_order_without_the_value() {
        // (case, the declared values, the set as the clause lists them)
        let rows: [(&str, &[&str], &str); 3] = [
            (
                "a finding's severity",
                &["LOW", "MEDIUM", "HIGH"],
                "HIGH, LOW, MEDIUM",
            ),
            (
                "an assertion's source",
                &["AI_GENERATED", "USER"],
                "USER, AI_GENERATED",
            ),
            (
                "a dependency discovery setting",
                &["ENABLED", "DISABLED"],
                "ENABLED, DISABLED",
            ),
        ];
        for (case, declared, listed) in rows {
            let declared: Vec<String> = declared.iter().map(|value| (*value).to_string()).collect();
            let stated = stated(&Refusal::Invalid(vec![violation(
                "severity",
                ViolationKind::EnumValue(declared),
                Some("CRITICAL"),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: an invalid request must be stated"));
            let expected = format!(
                "1 validation error detected: Value at 'severity' failed to satisfy \
                 constraint: Member must satisfy enum value set: [{listed}]"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: every other class keeps the framework's own clause, value and all — only the
    /// enumerated set's two renderings are this service's.
    #[test]
    fn every_other_class_keeps_the_frameworks_clause() {
        // (case, the violation, the clause the envelope states it with)
        let rows: [(&str, Violation, &str); 2] = [
            (
                "a query parameter below its length minimum",
                violation("nextToken", ViolationKind::MinLength(1), Some("")),
                "Value '' at 'nextToken' failed to satisfy constraint: Member must have \
                 length greater than or equal to 1",
            ),
            (
                "a query parameter above its range maximum",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                "Value '101' at 'maxResults' failed to satisfy constraint: Member must have \
                 value less than or equal to 100",
            ),
        ];
        for (case, violation, clause) in rows {
            let stated = stated(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: an invalid request must be stated"));
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}
