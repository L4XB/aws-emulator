// SPDX-License-Identifier: CC0-1.0

//! How this service answers a refusal of a value its request carries OUTSIDE its body — a
//! path label, a query-string parameter — in the `ValidationException` its own model
//! declares.
//!
//! # The rule
//!
//! A value outside a constraint the model declares never reaches a handler: the framework's
//! own walk refuses it, and states that refusal in the sentence most services use
//! ("<n> validation error detected: Value '<value>' at '<member>' …"), carrying an error code
//! and ONE message. This service answers such a request as its model says it does:
//! `com.amazonaws.deadline#ValidationException` (HTTP 400) requires `message` AND `reason`
//! and carries a `fieldList` of `(name, message)` pairs
//! (`smithy_query(query="shape", shape="ValidationException,ValidationExceptionField,ValidationExceptionReason")`),
//! so a refusal of a member that failed a modelled constraint is answered with
//!
//! * `reason` = `FIELD_VALIDATION_FAILED`, the value of that enum naming this class;
//! * `fieldList` = one entry per failing member, naming the member and stating the detail;
//! * `message` = `Total <n> validation error found`, then, for each finding, a newline and a
//!   single space before the member's own path and again before that detail.
//!
//! The variable parts are the number of findings, each member's own path and the bound or
//! expression the model declares for it; the request's value is NOT echoed, which is the
//! other half of the difference from the framework's sentence.
//!
//! The DETAIL of one finding is the constraint's own phrasing ([`detail`]): a `@range`
//! maximum states the ceiling, a `@range` minimum the floor, and a `@pattern` the expression
//! as the model declares it, anchors included.
//!
//! # Where it is reached from
//!
//! This is the layer that checks the values the request carries in its URI, so it is the
//! [`UriAnswer`](::service_common::front_door::UriAnswer) of this service's front door
//! ([`super`]), which tells those values from the ones the BODY carries by reading each
//! operation's own input schema. The body's own validator states its findings differently for
//! the same class, which is why the two halves are answered by two layers
//! ([`super::constraint_refusal`]).
//!
//! Nothing is re-validated: the violations are the framework's own deserializer and
//! constraint walk, collected by the shared walk the door runs, and the shape is serialized
//! through the very codec the request is served in. A finding whose class this layer has no
//! detail for leaves the WHOLE refusal to the layers behind the door, rather than reporting
//! one finding in this service's voice and another in the framework's.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::ServerHttpProtocol;

use crate::ops::types::shared_types::SCHEMA_VALIDATION_EXCEPTION;

/// The error code this service names a refused request with, as the model declares the
/// shape (`com.amazonaws.deadline#ValidationException`, HTTP 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that shape declares (`httpError 400`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// How this service answers the refusal of the values a request carries OUTSIDE its body, or
/// `None` to leave the request to the layers behind the door.
///
/// The [`UriAnswer`](::service_common::front_door::UriAnswer) of this service's front door:
/// it is handed the violations of those values alone, each with the value the caller
/// submitted — which this refusal states nothing of, so the echo is unread — and serializes
/// the modelled error through the codec the request is served in, so the envelope, the media
/// type and the `x-amzn-errortype` header are the ones every other error of this service
/// carries.
pub fn refused(
    refused: &[(Violation, SubmittedEcho)],
    protocol: &dyn ServerHttpProtocol,
) -> Option<RtResponse> {
    let answered = field_validation_failed(refused)?;
    // A shape the codec could not write at all leaves the request to the layers behind the
    // door, which refuse it in the framework's own envelope: a 400 that drops the diagnosis
    // would be worse than one worded by another layer. Nothing reaches here but this one
    // modelled shape, whose members are three strings and a list of pairs, so the arm is
    // unreachable for a well-formed codec rather than a failure this layer swallows.
    protocol
        .serialize_error(
            &answered,
            &SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_STATUS,
        )
        .ok()
}

/// The modelled error `refused` earns: the counted message, the reason naming this class, and
/// one `fieldList` entry per finding.
///
/// `None` when there is nothing to refuse, and when any finding carries a class this layer
/// states no detail for — the whole refusal, because a caller must not read one finding in
/// this service's words and the next in the framework's.
fn field_validation_failed(
    refused: &[(Violation, SubmittedEcho)],
) -> Option<crate::ops::types::ValidationException> {
    if refused.is_empty() {
        return None;
    }
    let mut stated = String::new();
    let mut fields: Vec<(&str, String)> = Vec::with_capacity(refused.len());
    for (violation, _echo) in refused {
        let detail = detail(violation)?;
        // The member is named by its own path, so an id nested inside a value names the whole
        // path to it, exactly as the member the request carried is reached.
        stated.push_str(&format!("\n {}\n {detail}", violation.path));
        fields.push((violation.path.as_str(), detail));
    }
    let message = format!("Total {} validation error found{stated}", refused.len());
    let entries: Vec<(&str, &str)> = fields
        .iter()
        .map(|(member, detail)| (*member, detail.as_str()))
        .collect();
    Some(crate::state::field_validation_failed_fields(
        &message, &entries,
    ))
}

/// What one violation's class says about the member that failed it, or `None` for a class
/// this layer states nothing about.
///
/// One sentence per constraint kind, so the detail of a finding cannot differ with which
/// member or which operation raised it.
fn detail(violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::MaxValue(max) => {
            Some(format!("ensure this value is less than or equal to {max}"))
        }
        ViolationKind::MinValue(min) => {
            Some(format!("ensure this value is greater than or equal to {min}"))
        }
        ViolationKind::Pattern(pattern) => {
            Some(format!("string does not match regex \"{pattern}\""))
        }
        // Nothing records this service's words for an absent member, a value outside a
        // `@length` bound or one outside an enum's value set, so such a refusal keeps the
        // framework's wording rather than being given a sentence this API has not been
        // observed to state.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, as the front door hands this layer one.
    fn violation(path: &str, kind: ViolationKind) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some("submitted".to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered("submitted".to_string()),
        )
    }

    /// The `(name, message)` pairs one answer's `fieldList` carries.
    fn field_list(answered: &crate::ops::types::ValidationException) -> Vec<(String, String)> {
        answered
            .field_list
            .iter()
            .flatten()
            .map(|field| (field.name.clone(), field.message.clone()))
            .collect()
    }

    /// One row of the table below: the case, the violations one request broke, the message
    /// the refusal states and the `fieldList` it carries.
    type Row = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        String,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: every finding about a value the request carries outside its body is counted and
    /// named in the one message, and repeated as its own `fieldList` entry under the reason
    /// naming this class.
    ///
    /// The rows differ along what the rule generalises over: the constraint kind (a `@range`
    /// ceiling, a `@range` floor, a `@pattern`), the member's depth, and how many findings one
    /// request carries.
    #[test]
    fn every_finding_is_counted_named_and_repeated_as_a_field() {
        // (case, the violations one request broke, the message, the fieldList)
        let rows: Vec<Row> = vec![
            (
                "a page size above its modelled ceiling",
                vec![violation("maxResults", ViolationKind::MaxValue("100".into()))],
                "Total 1 validation error found\n maxResults\n ensure this value is less than \
                 or equal to 100"
                    .to_string(),
                vec![(
                    "maxResults",
                    "ensure this value is less than or equal to 100",
                )],
            ),
            (
                "a page size below its modelled floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()))],
                "Total 1 validation error found\n maxResults\n ensure this value is greater \
                 than or equal to 1"
                    .to_string(),
                vec![(
                    "maxResults",
                    "ensure this value is greater than or equal to 1",
                )],
            ),
            (
                "an id outside its modelled expression",
                vec![violation(
                    "queueId",
                    ViolationKind::Pattern("^queue-[0-9a-f]{32}$".into()),
                )],
                "Total 1 validation error found\n queueId\n string does not match regex \
                 \"^queue-[0-9a-f]{32}$\""
                    .to_string(),
                vec![(
                    "queueId",
                    "string does not match regex \"^queue-[0-9a-f]{32}$\"",
                )],
            ),
            (
                "two findings at once, one of each kind",
                vec![
                    violation(
                        "principalId",
                        ViolationKind::Pattern("^[A-Fa-f0-9]{8}$".into()),
                    ),
                    violation("maxResults", ViolationKind::MaxValue("100".into())),
                ],
                "Total 2 validation error found\n principalId\n string does not match regex \
                 \"^[A-Fa-f0-9]{8}$\"\n maxResults\n ensure this value is less than or equal \
                 to 100"
                    .to_string(),
                vec![
                    (
                        "principalId",
                        "string does not match regex \"^[A-Fa-f0-9]{8}$\"",
                    ),
                    (
                        "maxResults",
                        "ensure this value is less than or equal to 100",
                    ),
                ],
            ),
        ];

        for (case, refused, message, fields) in rows {
            let answered = field_validation_failed(&refused)
                .unwrap_or_else(|| panic!("case {case:?}: this layer answers this refusal"));
            let expected: Vec<(String, String)> = fields
                .into_iter()
                .map(|(name, detail)| (name.to_string(), detail.to_string()))
                .collect();
            assert_eq!(
                (
                    answered.message.as_str(),
                    answered.reason.as_str(),
                    field_list(&answered)
                ),
                (message.as_str(), "FIELD_VALIDATION_FAILED", expected),
                "case {case:?}: expected this service's own field-validation refusal, got \
                 {answered:?}"
            );
        }
    }

    /// A class this layer states no detail for keeps the framework's wording — and so does a
    /// request that broke one it words AND one it does not, which is left whole.
    #[test]
    fn every_other_class_is_declined() {
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            ("no violation of this half at all", vec![]),
            (
                "a value under a @length minimum",
                vec![violation("displayName", ViolationKind::MinLength(1))],
            ),
            (
                "a value past a @length maximum",
                vec![violation("nextToken", ViolationKind::MaxLength(4096))],
            ),
            (
                "an absent required member",
                vec![violation(
                    "displayName",
                    ViolationKind::MissingRequiredMember,
                )],
            ),
            (
                "a value outside an enum's value set",
                vec![violation(
                    "status",
                    ViolationKind::EnumValue(vec!["STOPPED".to_string()]),
                )],
            ),
            (
                "one class this layer words beside one it does not",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".into())),
                    violation("nextToken", ViolationKind::MaxLength(4096)),
                ],
            ),
        ];

        for (case, refused) in rows {
            let answered = field_validation_failed(&refused);
            assert!(
                answered.is_none(),
                "case {case:?}: expected this layer to decline the refusal, got {answered:?}"
            );
        }
    }
}
