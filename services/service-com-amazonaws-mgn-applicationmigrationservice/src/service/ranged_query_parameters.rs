// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request PARAMETER whose value falls outside the range the
//! model declares for it.
//!
//! # The rule
//!
//! Application Migration Service refuses a malformed request in two different places, and
//! a client branches on which:
//!
//! * a member carried in the request BODY whose value breaks a modelled constraint is
//!   refused by the REST front end in front of every operation, with the front end's own
//!   `BadRequestException` and its one sentence (see [`crate::service`]);
//! * a member carried in the QUERY STRING whose value falls outside its `@range` never
//!   reaches that front end's body validation: the service itself reads the parameter, so
//!   the refusal is the service's own modelled `ValidationException` (HTTP 400) with
//!   `reason` [`crate::state::VALIDATION_FIELD_FAILED`], and a message naming the request
//!   shape, the member as the service spells it, and the bound the value broke.
//!
//! The recorded answer to a `DescribeVcenterClients` asked for more results than the
//! modelled maximum is the second of those: `400`, `__type`
//! `com.amazon.mgn#ValidationException`, `reason` `FIELD_VALIDATION_FAILED` and the
//! message
//! `Validation Failed for parameter '<ValidationException(message='DescribeVcenterClientsRequest.max_results must be equal or smaller than 1000')>'`
//! — the service's own parameter reader, quoted into the sentence it words such a refusal
//! with.
//!
//! # Why a front is needed for it
//!
//! The framework's centralized walk validates the built input against the model BEFORE
//! any handler runs and renders what it refuses through
//! [`smithy_server_runtime::Service::override_refusal`], which is a code and a message:
//! it cannot carry the `reason` member this refusal is read through, nor the fully
//! qualified `__type` this service's error serializer states. [`crate::service::before_the_walk`]
//! closes that gap, asking [`out_of_range_parameter`] of the violations it has already
//! collected. The operations whose model binds a `@range` member to the query string are
//! served through that front, and a request it finds out of range is answered in the modelled
//! shape; everything else falls through to the generated walk unchanged, so a body
//! constraint is still the front end's `BadRequestException`.
//!
//! The violations come from the tree's shared collector
//! ([`service_common::validation::refusing_violations`], which drives the protocol's own
//! deserializer and `constraints::validate` over the built input), so this decision cannot
//! refuse a different set of requests than the walk behind it — only state them as the
//! service does.

use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::ValidationException;

/// Whether `path` names a member this operation's model binds to the QUERY STRING with a
/// `@range` — the class of value this front refuses.
///
/// The binding is the model's and cannot be read off a runtime member schema (which
/// carries the member's constraints, not its HTTP binding), so it is stated here from the
/// model: `smithy_query(query="operation",operation="DescribeVcenterClients")` reports
/// `maxResults` as `@httpQuery("maxResults")` targeting `MaxResultsType`, `@range` 1..1000.
/// It is the only such member this service's model declares — every other operation that
/// takes a `maxResults` binds it in the body (every one of them is a POST whose input has
/// no `httpQuery` member), and the two other query-string members the model does declare,
/// `nextToken` and `UntagResource`'s `tagKeys`, carry a `@length` rather than a `@range`.
fn is_ranged_query_member(operation: &str, path: &str) -> bool {
    matches!((operation, path), ("DescribeVcenterClients", "maxResults"))
}

/// The requirement a value outside a `@range` broke, as this service states it: which
/// bound, and the bound's own value. `None` for a violation that is not a `@range` one,
/// which this front does not answer.
fn range_requirement(kind: &ViolationKind) -> Option<String> {
    match kind {
        ViolationKind::MaxValue(max) => Some(format!("must be equal or smaller than {max}")),
        ViolationKind::MinValue(min) => Some(format!("must be equal or greater than {min}")),
        _ => None,
    }
}

/// The member as the SERVICE names it in such a refusal: the model's lowerCamel member
/// name in snake_case, which is the spelling the recorded refusal quotes
/// (`maxResults` -> `max_results`).
fn as_the_service_names_it(member: &str) -> String {
    let mut named = String::with_capacity(member.len() + member.len() / 4);
    for character in member.chars() {
        if character.is_ascii_uppercase() {
            named.push('_');
            named.push(character.to_ascii_lowercase());
        } else {
            named.push(character);
        }
    }
    named
}

/// The sentence this service words an out-of-range parameter with: the service's own fixed
/// frame around the parameter report — the request shape, the member and the requirement
/// it broke.
fn parameter_validation_message(request_shape: &str, member: &str, requirement: &str) -> String {
    let reported = format!(
        "{request_shape}.{} {requirement}",
        as_the_service_names_it(member)
    );
    format!("Validation Failed for parameter '<ValidationException(message='{reported}')>'")
}

/// The modelled `ValidationException` for the first query-string parameter of `operation`
/// the request carried outside its declared range, or `None` when it carried none — in
/// which case the generated walk answers, as it does for every other refusal.
///
/// `request_shape` is the operation's input shape name, read off its `INPUT_SCHEMA` rather
/// than spelled out, so the sentence names the shape the model names.
pub(crate) fn out_of_range_parameter(
    operation: &str,
    request_shape: &str,
    violations: &[Violation],
) -> Option<ValidationException> {
    violations.iter().find_map(|violation| {
        if !is_ranged_query_member(operation, &violation.path) {
            return None;
        }
        let requirement = range_requirement(&violation.kind)?;
        Some(ValidationException {
            message: Some(parameter_validation_message(
                request_shape,
                &violation.path,
                &requirement,
            )),
            code: None,
            reason: Some(crate::state::VALIDATION_FIELD_FAILED.to_string()),
            field_list: None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the request shape, the member as the service spells it and
    /// the bound the value broke — for either bound of the range, and for no violation
    /// that is not a range one. The rows differ along which bound broke, which member and
    /// which operation.
    #[test]
    fn an_out_of_range_query_parameter_is_the_modelled_validation_exception() {
        // (case, operation, request shape, the violation, the message expected or None)
        let rows: Vec<(&str, &str, &str, Violation, Option<&str>)> = vec![
            (
                "the recorded case: above the declared maximum",
                "DescribeVcenterClients",
                "DescribeVcenterClientsRequest",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("1000".to_string()),
                    value: Some("2000".to_string()),
                    sensitive: false,
                },
                Some(
                    "Validation Failed for parameter '<ValidationException(message=\
                     'DescribeVcenterClientsRequest.max_results must be equal or smaller \
                     than 1000')>'",
                ),
            ),
            (
                "below the declared minimum",
                "DescribeVcenterClients",
                "DescribeVcenterClientsRequest",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MinValue("1".to_string()),
                    value: Some("0".to_string()),
                    sensitive: false,
                },
                Some(
                    "Validation Failed for parameter '<ValidationException(message=\
                     'DescribeVcenterClientsRequest.max_results must be equal or greater \
                     than 1')>'",
                ),
            ),
            (
                "a length violation on a query member is not this refusal",
                "DescribeVcenterClients",
                "DescribeVcenterClientsRequest",
                Violation {
                    path: "nextToken".to_string(),
                    kind: ViolationKind::MaxLength(2048),
                    value: Some("a token".to_string()),
                    sensitive: false,
                },
                None,
            ),
            (
                "a range violation on a BODY member is not this refusal",
                "ListApplications",
                "ListApplicationsRequest",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("1000".to_string()),
                    value: Some("1001".to_string()),
                    sensitive: false,
                },
                None,
            ),
        ];

        for (case, operation, request_shape, violation, expected) in rows {
            let answered =
                out_of_range_parameter(operation, request_shape, std::slice::from_ref(&violation));
            let message = answered
                .as_ref()
                .and_then(|exception| exception.message.as_deref());
            assert_eq!(
                message, expected,
                "case {case:?}: expected the refusal {expected:?}, got {answered:?}"
            );
            if answered.is_some() {
                assert_eq!(
                    answered.as_ref().and_then(|e| e.reason.as_deref()),
                    Some(crate::state::VALIDATION_FIELD_FAILED),
                    "case {case:?}: the refusal classifies the field validation, got \
                     {answered:?}"
                );
            }
        }
    }
}
