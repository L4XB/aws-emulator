// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran.
//!
//! A modelled constraint is checked at the request boundary, so a value outside one never
//! reaches a handler: the framework's own walk collects the violations and asks this
//! service for the words (`Service::override_refusal`). The
//! envelope, the clause and every requirement sentence are the shared AWS rendering
//! (`service_common::validation_message`), so nothing about them is spelled twice; this
//! module decides only the four things that are this service's own:
//!
//! * the member is named as the REQUEST names it — the model's own member name
//!   ([`modelled_member_path`]), not the lowerCamel spelling the framework's walk builds
//!   its paths in. `ValidationExceptionField$Name` documents exactly that ("The member of
//!   the request that failed, as the request names it: FieldValues for a template field
//!   value, Layout, EmailTarget, Identifier, and so on",
//!   `smithy_query(query="shape",shape="ValidationExceptionField")`), and a message names
//!   the member the same way a field entry does;
//! * a clause states NO VALUE: the member and what it had to satisfy are the whole
//!   message, so a caller's own input is never echoed back into an error body. Only an
//!   ABSENT member keeps the `null` the framework writes for it, which is a fact of the
//!   request's shape rather than a value the caller sent;
//! * a `@pattern` requirement quotes the expression WITHOUT the `^`…`$` pair the model
//!   writes around it (`service_common::validation::unanchored`): what the service
//!   advertises is the expression, and the anchoring is how the model makes the match
//!   total;
//! * the clauses of ONE member are stated with that member's `@pattern` ahead of every
//!   bound on the same value ([`stated_order`]), rather than in the order the walk happens
//!   to run its checks in.
//!
//! # The body such a refusal is carried in
//!
//! `ValidationException` carries three members, not one: `Message`, `Reason` (a
//! `ValidationExceptionReason`) and `FieldList` (a list of `ValidationExceptionField`,
//! documented as "Every field that failed, not just the first"), and the shape's docs say a
//! caller "branches on Reason, and where the rejection is attributable to particular fields
//! it reads FieldList rather than parsing Message"
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionField")`). So
//! a boundary refusal carries the same three members a refusal a handler raises carries
//! ([`crate::state::field_validation_failed`]).
//!
//! The framework's own pre-dispatch envelope can carry an error code and ONE message and
//! nothing else ([`smithy_server_runtime::Refused`]), so the seam that answers in the
//! modelled shape is an operation wrapper handed back from `Service::override_operation`:
//! [`ModelledValidation`] collects the violations with the framework's OWN deserializer and
//! constraint walk (`service_common::validation::refusing_violations`), so it cannot refuse
//! a different set of requests than the walk behind it, and serializes the model's
//! `ValidationException` through this service's own protocol. A request it does not refuse
//! is handed to the generated walk, which owns deserialize -> validate -> handle ->
//! serialize and every modelled error. `override_refusal` states the same message for
//! whatever still reaches it — a request whose routing key names no modelled operation —
//! so the wording is single-homed either way.

use std::marker::PhantomData;

use ::service_common::validation::{refusing_violations, unanchored};
use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations_with, in_pattern_first_order, requirement,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, Refusal, Refused, Service, Violation, ViolationKind,
};

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The HTTP status the modelled `ValidationException` declares — `@httpError 400`, which
/// every one of this service's operations declares it with
/// (`smithy_query(query="operation",operation="GetCampaignAssetExportTask")`: `errorKind`
/// `client`). Restated here because this module serializes that error itself rather than
/// returning it through an operation's error channel.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The member path as the REQUEST names it, from the path a violation carries.
///
/// The framework's walk spells every member in lowerCamel (`campaignAssetExportTaskIdentifier`)
/// while this model declares every one of them in UpperCamel
/// (`CampaignAssetExportTaskIdentifier`), so each segment's first letter is raised and the
/// rest of it left exactly as the walk wrote it. A nested member and a list element keep
/// the traversal the walk reported — the enclosing members, the element's position and the
/// step into the collection, each spelled the same way
/// (`Entries.1.Member.SourceAssetTemplateIdentifier`).
///
/// Raising the first letter is this model's own spelling of a member and not a guess: the
/// model declares no member whose name begins with a lowercase letter and no `@jsonName`
/// that would re-spell one, so the lowerCamel path is the declared name with exactly that
/// one letter lowered. It declares no MAP shape either, so no segment of a path is a key
/// the caller chose, which is the one segment that must never be re-cased.
pub fn modelled_member_path(path: &str) -> String {
    path.split('.').map(raised).collect::<Vec<_>>().join(".")
}

/// One path segment with its first letter raised to the case this model spells a member
/// in. A segment that does not start with a lowercase letter — an element's position, a
/// member already spelled that way — is left exactly as the walk wrote it.
fn raised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) if first.is_ascii_lowercase() => {
            first.to_ascii_uppercase().to_string() + characters.as_str()
        }
        _ => segment.to_string(),
    }
}

/// `violation` restated about the member as the REQUEST names it
/// ([`modelled_member_path`]).
///
/// The only thing changed is the path: the clause, its requirement and the envelope around
/// it stay the shared rendering's, so a member named this way cannot drift into a second
/// wording of the same constraint.
fn as_named(violation: &Violation) -> Violation {
    Violation {
        path: modelled_member_path(&violation.path),
        ..violation.clone()
    }
}

/// Whether the clause for `violation` states no value at all.
///
/// Every value the caller submitted is withheld: the message is the member and the
/// requirement. An ABSENT member is the one exception — there is no submitted value to
/// withhold, and the `null` the framework states in its place reports the shape of the
/// request rather than anything the caller sent.
fn withholds_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// What this service answers a boundary constraint refusal with: the modelled
/// `ValidationException` code, and the AWS envelope over one clause per violation.
///
/// `None` for anything that is not a constraint refusal — an unauthenticated caller keeps
/// the framework's own 403 — and for a refusal carrying no violation at all.
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    constraint_message(&stated_order(violations)).map(|message| Refused {
        code: ValidationException::shape_name().to_string(),
        message,
    })
}

/// The violations of one refusal in the order this service states them: the members in the
/// order the validating walk found them, and within ONE member the `@pattern` it must match
/// ahead of every bound on that same value
/// ([`service_common::validation_message::in_pattern_first_order`]).
///
/// The expression is the SHAPE of the value and a `@length` bound is a measure of it, so a
/// value failing both is stated as outside the expression first and as outside the bound
/// behind it — for either bound, since a value past its ceiling and a value under its floor
/// are both measured against an expression that already does not admit them. The walk
/// itself reports a member's bounds before its expression, which is the order of the checks
/// rather than the order of the statement.
///
/// Only the ORDER changes: the clause, the member path and the requirement stay the shared
/// rendering's, and both halves of the answer — the `Message` envelope and the `FieldList`
/// entries — are built from THIS one list, so the index a code sits at and the clause at
/// that position in the sentence cannot disagree.
fn stated_order(violations: &[Violation]) -> Vec<&Violation> {
    in_pattern_first_order(violations)
}

/// The `Message` a refusal of `violations` carries: the AWS envelope
/// (`<N> validation error(s) detected: `) over one clause per violation, each naming the
/// member as the request names it and stating what it had to satisfy.
///
/// `None` for a refusal carrying no violation at all.
fn constraint_message(violations: &[&Violation]) -> Option<String> {
    let named = Refusal::Invalid(violations.iter().copied().map(as_named).collect());
    aws_validation_refusal_withholding_violations_with(&named, unanchored, withholds_value)
        .map(|refused| refused.message)
}

/// The modelled `ValidationException` for the constraints the framework found a request
/// violated: the envelope as `Message`, the class of failure as `Reason`, and one
/// `FieldList` entry per violation.
///
/// Every violation contributes an entry, because `FieldList` carries "every field that
/// failed, not just the first": the member as the request names it, the requirement it
/// broke, and the `ValidationExceptionFieldCode` naming that constraint class
/// ([`field_code`]). The entries and the clauses of `Message` are both taken from ONE
/// ordered list ([`stated_order`]), so the code at an index and the clause at that position
/// in the sentence always report the same violation. `Reason` is [`crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED`]
/// — every violation the boundary walk reports is attributable to a member of the request,
/// which is what that reason states.
///
/// `None` when there is nothing to state, so the generated walk answers instead.
pub fn boundary_exception(violations: &[Violation]) -> Option<ValidationException> {
    let ordered = stated_order(violations);
    let message = constraint_message(&ordered)?;
    Some(ValidationException {
        message,
        reason: Some(crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(ordered.into_iter().map(field).collect()),
    })
}

/// One failing member of the request, as `ValidationExceptionField` reports it.
fn field(violation: &Violation) -> ValidationExceptionField {
    ValidationExceptionField {
        name: modelled_member_path(&violation.path),
        // No `FieldId`: that member names a template FIELD inside `FieldValues`
        // (`ValidationExceptionField$FieldId` targets `TemplateFieldId`), and a modelled
        // constraint is broken by a member of the request itself.
        field_id: None,
        message: stated_requirement(violation),
        code: field_code(&violation.kind).map(str::to_string),
    }
}

/// The requirement half of a violation's clause — the `Member must …` sentence — with a
/// `@pattern` quoted the way this service quotes one ([`unanchored`]).
///
/// The sentence is the shared rendering's ([`requirement`]), so the words a `FieldList`
/// entry states and the words the `Message` states for one constraint are the same words.
fn stated_requirement(violation: &Violation) -> String {
    requirement(match &violation.kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(pattern)),
        kind => kind.clone(),
    })
}

/// The `ValidationExceptionFieldCode` that names the constraint class `kind` broke, and
/// `None` for a class the model names no code for.
///
/// The codes are the model's own
/// (`smithy_query(query="shape",shape="ValidationExceptionFieldCode")`, restated as
/// [`crate::ops::types::VALIDATION_EXCEPTION_FIELD_CODE_VALUES`]): a value the declared
/// expression does not admit is a pattern mismatch, a value under or over a declared
/// `@length` is too short or too long, and a value the member will not take for any other
/// reason — outside an enumerated set, outside a `@range`, a repeated element — is an
/// invalid value. A member the request never carried is reported by `Reason` and by the
/// clause naming it, and the model has no code for absence, so none is invented for it.
fn field_code(kind: &ViolationKind) -> Option<&'static str> {
    Some(match kind {
        ViolationKind::Pattern(_) => "PATTERN_MISMATCH",
        ViolationKind::MinLength(_) => "VALUE_TOO_SHORT",
        ViolationKind::MaxLength(_) => "VALUE_TOO_LONG",
        ViolationKind::EnumValue(_)
        | ViolationKind::MinValue(_)
        | ViolationKind::MaxValue(_)
        | ViolationKind::UniqueItems => "INVALID_VALUE",
        _ => return None,
    })
}

/// Serves `O` through the modelled `ValidationException` when the request breaks a modelled
/// constraint, and hands every other request to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read and the
/// schema to validate against are the operation's own, read off its `impl Operation`
/// (`O::INPUT_SCHEMA`, `O::NAME`) rather than spelled out here, so this front validates
/// exactly what the generated walk would and cannot drift from the model. One instance per
/// operation lives in `EmulatedService::validation_front`.
pub(crate) struct ModelledValidation<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for ModelledValidation<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let protocol = svc.definition().wire_protocol(req).protocol();
            // Both refusal classes — a `@required` member absent, found while READING the
            // request, and a value outside a declared constraint, found while walking the
            // one that was read — come from the shared collector, so this front cannot
            // find a different set from the walk behind it. It is empty for a failure that
            // is not a refusal (a body the codec cannot read at all), which that walk
            // answers itself.
            let violations = refusing_violations::<O>(protocol, req);
            if let Some(exception) = boundary_exception(&violations) {
                return protocol
                    .serialize_error(
                        &exception,
                        &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                        ValidationException::shape_name(),
                        VALIDATION_EXCEPTION_STATUS,
                    )
                    .unwrap_or_else(|error| svc.definition().framework_error_response(error, req));
            }
            // Nothing this front states: run the generated deserialize -> validate ->
            // handle -> serialize walk, which also renders a refusal this front declined
            // through `override_refusal`. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here. The walk
            // reads and validates the body again — the price of answering a refusal in the
            // modelled shape, paid once per request on a body the transport has already
            // bounded.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member a refusal names is the member as the request names it, at whatever
    /// depth the walk reported it.
    #[test]
    fn a_member_is_named_as_the_request_names_it() {
        // (case, the path the framework's walk reports, the member as the request names it)
        let rows: [(&str, &str, &str); 6] = [
            (
                "a top-level member",
                "campaignAssetExportTaskIdentifier",
                "CampaignAssetExportTaskIdentifier",
            ),
            ("a one-word member", "catalog", "Catalog"),
            ("a paged read's page size", "maxResults", "MaxResults"),
            (
                "a member of a list element",
                "entries.1.member.sourceAssetTemplateIdentifier",
                "Entries.1.Member.SourceAssetTemplateIdentifier",
            ),
            (
                "a member of a nested structure",
                "layout.selected",
                "Layout.Selected",
            ),
            (
                "a member already spelled as the model declares it",
                "Catalog",
                "Catalog",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = modelled_member_path(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a constraint-failure message states the member and the requirement and
    /// nothing of the value the caller sent, with a `@pattern` quoted unanchored.
    #[test]
    fn a_clause_states_the_requirement_and_no_submitted_value() {
        // (case, the violation, the message the refusal carries)
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a pattern the model anchors",
                Violation {
                    path: "campaignAssetExportTaskIdentifier".to_string(),
                    kind: ViolationKind::Pattern("^etsk-[A-Za-z0-9]{13}$".to_string()),
                    value: Some("etsk-k01e987b7a35!".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'CampaignAssetExportTaskIdentifier' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 etsk-[A-Za-z0-9]{13}",
            ),
            (
                "a value outside an enumerated set",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::EnumValue(vec![
                        "AWS".to_string(),
                        "Sandbox".to_string(),
                    ]),
                    value: Some("sandbox".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: \
                 Member must satisfy enum value set: [AWS, Sandbox]",
            ),
            (
                "a page size above the declared ceiling",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".to_string()),
                    value: Some("101".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: \
                 Member must have value less than or equal to 100",
            ),
            (
                "a member the request never carried",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                "1 validation error detected: Value null at 'Catalog' failed to satisfy \
                 constraint: Member must not be null",
            ),
        ];
        for (case, violation, expected) in rows {
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                ("ValidationException", expected),
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: within one member the `@pattern` clause is stated before every bound on the
    /// same value, with the members left in the order the walk found them.
    #[test]
    fn a_members_pattern_is_stated_before_its_other_requirements() {
        let about = |path: &str, kind: ViolationKind| Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        };
        /// One case: its name, the violations as the walk reports them, and the clause
        /// order they are stated in, each clause as (member, constraint class).
        type Case = (&'static str, Vec<Violation>, Vec<(&'static str, &'static str)>);

        let rows: [Case; 5] = [
            (
                "a length floor broken with the pattern",
                vec![
                    about("searchText", ViolationKind::MinLength(1)),
                    about("searchText", ViolationKind::Pattern("^[^x]+$".to_string())),
                ],
                vec![("SearchText", "pattern"), ("SearchText", "minLength")],
            ),
            (
                "a length ceiling broken with the pattern",
                vec![
                    about("identifier", ViolationKind::MaxLength(18)),
                    about(
                        "identifier",
                        ViolationKind::Pattern("^tmpl-[0-9a-z]{13}$".to_string()),
                    ),
                ],
                vec![("Identifier", "pattern"), ("Identifier", "maxLength")],
            ),
            (
                "both bounds broken with the pattern",
                vec![
                    about("identifier", ViolationKind::MinLength(18)),
                    about("identifier", ViolationKind::MaxLength(18)),
                    about("identifier", ViolationKind::Pattern("^t$".to_string())),
                ],
                vec![
                    ("Identifier", "pattern"),
                    ("Identifier", "minLength"),
                    ("Identifier", "maxLength"),
                ],
            ),
            (
                "two members, one of them broken twice",
                vec![
                    about("maxResults", ViolationKind::MaxValue("100".to_string())),
                    about("nextToken", ViolationKind::MinLength(1)),
                    about("nextToken", ViolationKind::Pattern("^.+$".to_string())),
                ],
                vec![
                    ("MaxResults", "maxValue"),
                    ("NextToken", "pattern"),
                    ("NextToken", "minLength"),
                ],
            ),
            (
                "one member broken once, which nothing moves",
                vec![about(
                    "catalog",
                    ViolationKind::EnumValue(vec!["AWS".to_string()]),
                )],
                vec![("Catalog", "enumValue")],
            ),
        ];
        for (case, violations, expected) in rows {
            let stated: Vec<(String, &str)> = stated_order(&violations)
                .into_iter()
                .map(|violation| {
                    (
                        modelled_member_path(&violation.path),
                        match violation.kind {
                            ViolationKind::Pattern(_) => "pattern",
                            ViolationKind::MinLength(_) => "minLength",
                            ViolationKind::MaxLength(_) => "maxLength",
                            ViolationKind::MaxValue(_) => "maxValue",
                            ViolationKind::EnumValue(_) => "enumValue",
                            _ => "other",
                        },
                    )
                })
                .collect();
            let actual: Vec<(&str, &str)> = stated
                .iter()
                .map(|(member, class)| (member.as_str(), *class))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // And the FieldList entries of the same refusal sit in that same order, so a
            // code's index and the clause at that position in the sentence agree.
            let exception = boundary_exception(&violations)
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated exception"));
            let entries: Vec<(&str, &str)> = exception
                .field_list
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|entry| (entry.name.as_str(), entry.message.as_str()))
                .collect();
            for (position, (member, message)) in entries.iter().enumerate() {
                let clause = format!("Value at '{member}' failed to satisfy constraint: {message}");
                let before = exception.message.find(&clause).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the clause {clause:?} in {:?}",
                        exception.message
                    )
                });
                let later: Vec<usize> = entries[position + 1..]
                    .iter()
                    .filter_map(|(member, message)| {
                        exception.message.find(&format!(
                            "Value at '{member}' failed to satisfy constraint: {message}"
                        ))
                    })
                    .collect();
                assert!(
                    later.iter().all(|at| *at > before),
                    "case {case:?}: the entry at {position} is stated out of order in {:?}",
                    exception.message
                );
            }
        }
    }

    /// RULE: a refusal that is not about the request's own shape keeps the framework's
    /// wording, so an unauthenticated caller is not restated as a validation failure.
    #[test]
    fn a_refusal_that_is_not_a_constraint_failure_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording, got a \
             stated refusal"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case \"no violation at all\": expected the framework's own wording, got a stated \
             refusal"
        );
    }
}
