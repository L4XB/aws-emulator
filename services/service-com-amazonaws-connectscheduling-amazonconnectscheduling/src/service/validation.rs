// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the model's own constraints refuse, before any handler
//! runs.
//!
//! This service's `ValidationException` declares THREE members — `Message` (required),
//! `Reason` (the `ValidationExceptionReason` a client is documented to branch on rather than
//! on the prose) and `FieldList` (one `ValidationExceptionField{Name, Message}` per input
//! field that failed) — so a refusal of a modelled constraint carries all three, exactly as
//! this service's own handlers carry them ([`crate::state::invalid_member`]). The framework's
//! pre-dispatch renderer gets the status and the error code right but can carry only a code
//! and a message ([`::smithy_server_runtime::Refused`]), so a refusal rendered there reaches
//! the caller with none of the three.
//!
//! [`boundary_exception`] closes that gap. The violations come from the framework's OWN
//! collector ([`::service_common::validation::refusing_violations`], which drives the
//! protocol's deserializer and `constraints::validate` over the built input), so this front
//! refuses exactly the requests the walk behind it refuses — it only states them in the
//! modelled shape.
//!
//! # What each member says
//!
//! * `Name` is the field's path "using JSON pointer-style dotted notation for nested
//!   members", as `ValidationExceptionField$Name` documents it: the member spelled as the
//!   MODEL spells it, so a member of the `Duration` a balance carries reads `Balance.Unit`.
//!   The framework's boundary path spells each member in lowerCamel
//!   (`aws_smithy_schema_server::constraints::path`), and every request member of this model
//!   is that same name in PascalCase, so capitalising each step recovers the model's
//!   spelling. This model's request shapes declare no list and no map member, so a path has
//!   member steps and nothing else.
//! * `Message` states the ONE rule the field broke, built from the member's name and the
//!   member's own constraint as the model declares it ([`field_message`]) — the bound, the
//!   expression or the value set, never a value from the request. The ORDER a value set is
//!   stated in is the service's own ([`super::enum_value_sets`]).
//! * The top-level `Message` is what the fields state, which for the one-field refusal every
//!   modelled constraint produces is that field's own sentence.
//! * `Reason` is [`crate::state::REASON_FIELD_VALIDATION_FAILED`]: a modelled constraint is a
//!   rule about an input field, whichever constraint it is.

use ::service_common::validation::refusing_violations;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation, ViolationKind};

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The status this service's `ValidationException` carries (`@httpError(400)`), restated here
/// because this front serializes the error itself rather than returning it through an
/// operation's error channel.
pub(super) const VALIDATION_STATUS: u16 = 400;

/// The shape name a restJson1 client resolves the refusal's class from.
pub(super) const VALIDATION_CODE: &str = "ValidationException";

/// The step a boundary path writes for the move from a collection into one of its children.
/// It names no member, so it is no part of a field path.
const COLLECTION_STEP: &str = "member";

/// Every modelled constraint `operation`'s request breaks, as the framework's own collector
/// finds them — the set the walk behind this front would refuse.
#[must_use]
pub(super) fn violations<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &::aws_smithy_runtime_api::http::Request,
) -> Vec<Violation> {
    refusing_violations::<Op>(protocol, req)
}

/// The modelled `ValidationException` for `violations`, or `None` when there is nothing to
/// state.
#[must_use]
pub(super) fn boundary_exception(violations: &[Violation]) -> Option<ValidationException> {
    if violations.is_empty() {
        return None;
    }
    let field_list: Vec<ValidationExceptionField> = violations
        .iter()
        .map(|violation| ValidationExceptionField {
            name: field_path(&violation.path),
            message: field_message(violation),
        })
        .collect();
    let message = field_list
        .iter()
        .map(|field| field.message.as_str())
        .collect::<Vec<&str>>()
        .join(" ");
    Some(ValidationException {
        message,
        reason: Some(crate::state::REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(field_list),
    })
}

/// The field a boundary path points at, as this service names it: each step of the path
/// spelled the way the model spells that member, joined by `.` (see the module docs).
#[must_use]
fn field_path(path: &str) -> String {
    let named: Vec<String> = path
        .split('.')
        .filter(|step| !step.is_empty() && *step != COLLECTION_STEP)
        .map(as_model_spells_it)
        .collect();
    match named.is_empty() {
        true => path.to_string(),
        false => named.join("."),
    }
}

/// One path step as the model spells that member: its first character in upper case, the rest
/// as the path carries it.
#[must_use]
fn as_model_spells_it(step: &str) -> String {
    let mut characters = step.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The rule the field broke, as this service states it: the field's own name followed by the
/// requirement its constraint states, taken from the member's declared constraint rather than
/// from the value the request carried.
#[must_use]
fn field_message(violation: &Violation) -> String {
    let field = field_path(&violation.path);
    match &violation.kind {
        ViolationKind::MissingRequiredMember => format!("{field} is required."),
        ViolationKind::MinLength(min) => {
            format!("{field} must have length greater than or equal to {min}.")
        }
        ViolationKind::MaxLength(max) => {
            format!("{field} must have length less than or equal to {max}.")
        }
        ViolationKind::MinValue(min) => {
            format!("{field} must have value greater than or equal to {min}.")
        }
        ViolationKind::MaxValue(max) => {
            format!("{field} must have value less than or equal to {max}.")
        }
        ViolationKind::Pattern(pattern) => format!(
            "{field} must satisfy regular expression pattern: {}.",
            expression(pattern)
        ),
        ViolationKind::EnumValue(allowed) => format!(
            "{field} must satisfy enum value set: [{}].",
            value_set(allowed).join(", ")
        ),
        ViolationKind::UniqueItems => format!("{field} must have unique values."),
        // The framework may grow a constraint class this service has no sentence for; the
        // clause it words itself still names the field and the requirement.
        _ => violation.message(),
    }
}

/// A `@pattern` as a refusal names it: the expression the model declares, without the anchors
/// that bind it to the whole value — an expression the member's value is matched against in
/// full either way.
#[must_use]
fn expression(pattern: &str) -> &str {
    let unanchored = pattern.strip_prefix('^').unwrap_or(pattern);
    unanchored.strip_suffix('$').unwrap_or(unanchored)
}

/// An enumerated type's value SET as a refusal names it: in the order this service publishes
/// for that enum ([`super::enum_value_sets`]), and otherwise in the order it was presented.
#[must_use]
fn value_set(allowed: &[String]) -> Vec<&str> {
    let presented: Vec<&str> = allowed.iter().map(String::as_str).collect();
    match super::enum_value_sets::published_order(&presented) {
        Some(published) => published.to_vec(),
        None => presented,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, as the framework's walk records one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// RULE: a refusal names the field by the path the MODEL spells, one step per member, so a
    /// member of a nested structure reads as the dotted path to it.
    #[test]
    fn the_field_is_named_as_the_model_spells_it() {
        // (case, the boundary path the walk recorded, the field a refusal names)
        let rows: &[(&str, &str, &str)] = &[
            ("a top-level label", "instanceId", "InstanceId"),
            ("another top-level label", "timeOffId", "TimeOffId"),
            ("a body member", "approvalType", "ApprovalType"),
            ("a member of a nested structure", "balance.unit", "Balance.Unit"),
        ];
        for (case, path, expected) in rows {
            let named = field_path(path);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected the field to be named {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: each constraint class states its own requirement, built from the member's own
    /// declared constraint — the bound, the expression without its anchors, or the value set —
    /// and the whole refusal carries that sentence as its `Message`, the reason every modelled
    /// constraint is refused under, and one `FieldList` entry per failing field.
    #[test]
    fn each_constraint_class_states_its_own_requirement() {
        // (case, the violation, the sentence it states)
        let rows: &[(&str, Violation, &str)] = &[
            (
                "a required member absent",
                violation("approvalType", ViolationKind::MissingRequiredMember),
                "ApprovalType is required.",
            ),
            (
                "an expression the value does not match",
                violation(
                    "timeOffId",
                    ViolationKind::Pattern("^[a-z0-9-]+$".to_string()),
                ),
                "TimeOffId must satisfy regular expression pattern: [a-z0-9-]+.",
            ),
            (
                "an unanchored expression",
                violation("userId", ViolationKind::Pattern("[A-Za-z]+".to_string())),
                "UserId must satisfy regular expression pattern: [A-Za-z]+.",
            ),
            (
                "a value under the declared minimum length",
                violation("description", ViolationKind::MinLength(1)),
                "Description must have length greater than or equal to 1.",
            ),
            (
                "a value over the declared maximum length",
                violation("timeOffId", ViolationKind::MaxLength(64)),
                "TimeOffId must have length less than or equal to 64.",
            ),
            (
                "a value outside the declared range",
                violation("balance.value", ViolationKind::MinValue("-52560000".to_string())),
                "Balance.Value must have value greater than or equal to -52560000.",
            ),
            (
                "a value over the declared range",
                violation("balance.value", ViolationKind::MaxValue("52560000".to_string())),
                "Balance.Value must have value less than or equal to 52560000.",
            ),
            (
                "a value outside the declared set",
                violation(
                    "balance.unit",
                    ViolationKind::EnumValue(vec![
                        "MINUTES".to_string(),
                        "HOURS".to_string(),
                        "DAYS".to_string(),
                    ]),
                ),
                "Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES].",
            ),
        ];
        for (case, violation, expected) in rows {
            let stated = field_message(violation);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected the refusal to state {expected:?}, got {stated:?}"
            );
            let exception = boundary_exception(::std::slice::from_ref(violation))
                .expect("a violation states a refusal");
            assert_eq!(
                (
                    exception.message.as_str(),
                    exception.reason.as_deref(),
                    exception
                        .field_list
                        .as_ref()
                        .map(|fields| fields.len())
                        .unwrap_or_default(),
                ),
                (
                    *expected,
                    Some(crate::state::REASON_FIELD_VALIDATION_FAILED),
                    1
                ),
                "case {case:?}: expected the refusal to carry the sentence, the reason and one \
                 field, got {exception:?}"
            );
            let field = exception
                .field_list
                .as_ref()
                .and_then(|fields| fields.first())
                .expect("one field");
            assert_eq!(
                (field.name.as_str(), field.message.as_str()),
                (field_path(&violation.path).as_str(), *expected),
                "case {case:?}: expected the field to name itself and its own rule, got {field:?}"
            );
        }
        assert!(
            boundary_exception(&[]).is_none(),
            "case \"a request the model admits\": expected nothing to state, got a refusal"
        );
    }

    /// RULE: a request breaking the rules of SEVERAL fields names every one of them, so a
    /// caller fixing its request is told about each.
    #[test]
    fn every_failing_field_is_named() {
        let violations = vec![
            violation("approvalType", ViolationKind::MissingRequiredMember),
            violation("description", ViolationKind::MinLength(1)),
        ];
        let exception = boundary_exception(&violations).expect("two violations state a refusal");
        let named: Vec<String> = exception
            .field_list
            .as_ref()
            .expect("a field list")
            .iter()
            .map(|field| field.name.clone())
            .collect();
        assert_eq!(
            named,
            vec!["ApprovalType".to_string(), "Description".to_string()],
            "case \"two failing fields\": expected both fields named, got {named:?}"
        );
        assert_eq!(
            exception.message,
            "ApprovalType is required. Description must have length greater than or equal to 1.",
            "case \"two failing fields\": expected the message to state both rules, got {:?}",
            exception.message
        );
    }
}
