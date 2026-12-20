// SPDX-License-Identifier: CC0-1.0

//! The modelled bounds X-Ray does NOT apply on the wire: the `@length` MAXIMUM of
//! a sampling rule's MATCHER members.
//!
//! A sampling rule matches on properties of the service and of the request, and
//! each of those matchers is a string member of `SamplingRule` /
//! `SamplingRuleUpdate` declared with a `@length` maximum —
//! `ResourceARN` 0..500, `ServiceName` 0..64, `ServiceType` 0..64, `Host` 0..64,
//! `HTTPMethod` 0..10 and `URLPath` 0..128
//! (`smithy_query(query="shape",shape="SamplingRule,SamplingRuleUpdate")`).
//! Recorded behaviour shows those maxima are documentation bounds rather than
//! server-side checks: a `CreateSamplingRule` whose matcher is longer than its
//! declared maximum answers 200 and the stored rule echoes the over-long value
//! verbatim, and the rule can then be updated and deleted like any other. So a
//! request whose ONLY fault is one of those maxima must be SERVED, not refused.
//!
//! Nothing else is relaxed. A matcher's `@length` MINIMUM still refuses, as does
//! every bound on a member that is not a matcher — the `RuleName` a rule is
//! addressed by, the numeric `@range`s, and everything the rule's `Attributes`
//! map declares, which recorded behaviour shows X-Ray DOES enforce (an attribute
//! value past its own maximum is refused in the validation envelope).
//!
//! WHY a judgement in front of the walk rather than a check in the handlers: the
//! walk that refuses the request is model-driven and runs inside the framework's
//! own deserialize -> validate -> handle -> serialize sequence
//! (`vendor/smithy-server-runtime/src/operation.rs`), before any handler is
//! reached, so no handler can admit a value that walk rejects. The only layer
//! that can is one in FRONT of the sequence — this one, reached from
//! [`crate::service::Gated`], the same door this service already takes IAM's
//! decision at. The two steps it takes there are the shared ones
//! ([`service_common::past_the_walk`]): a request whose only violations are of
//! these maxima is read, handled and serialized by the same three steps that
//! sequence runs; everything else is left to it untouched. What this module
//! states is only WHICH requirements go unapplied.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The documents a sampling rule is submitted in, as a violation path spells
/// them: the created rule and the update document
/// (`aws_smithy_schema_server::constraints::path` lowercases a member's first
/// character).
const SAMPLING_RULE_DOCUMENTS: &[&str] = &["samplingRule", "samplingRuleUpdate"];

/// The MATCHER members of those documents, as a violation path spells them.
///
/// Source: the members of `SamplingRule` documented as matching a property of
/// the service or of the request
/// (`smithy_query(query="shape",shape="SamplingRule")`) — "matches the ARN of
/// the Amazon Web Services resource on which the service runs", "matches the
/// name that the service uses to identify itself in segments", "matches the
/// origin …", "matches the hostname from a request URL", "matches the HTTP
/// method of a request", "matches the path from a request URL". The rule's
/// `RuleName`, its numeric members and its `Attributes` are not matchers and are
/// not listed.
const MATCHERS: &[&str] = &[
    "resourceARN",
    "serviceName",
    "serviceType",
    "host",
    "hTTPMethod",
    "uRLPath",
];

/// Whether `violation` is one of the requirements this service does not apply: a
/// `@length` MAXIMUM broken by a sampling rule's matcher.
///
/// Keyed on the member path and the CLASS of violation alone, so it holds for
/// every operation that carries such a document and for nothing else: the same
/// member's minimum keeps its refusal, and so does every other member of either
/// document — including a constraint of the rule's `Attributes`, which is
/// reported one step deeper (`<document>.attributes.<key>`).
pub(super) fn is_unenforced(violation: &Violation) -> bool {
    if !matches!(violation.kind, ViolationKind::MaxLength(_)) {
        return false;
    }
    let Some((document, member)) = violation.path.split_once('.') else {
        return false;
    };
    SAMPLING_RULE_DOCUMENTS.contains(&document) && MATCHERS.contains(&member)
}

/// The violations of one request this service APPLIES: `violations` without the
/// ones [`is_unenforced`] names, in the order they were collected.
///
/// A walk that filled its collecting bound may have stopped before a violation
/// this service DOES apply, so a set at that bound is left WHOLE: the fail-safe
/// direction is to refuse, exactly as the framework would have.
pub(crate) fn applied(violations: &[Violation]) -> Vec<Violation> {
    let unenforced = violations.iter().filter(|v| is_unenforced(v)).count();
    if unenforced >= service_common::validation::MAX_VIOLATIONS {
        return violations.to_vec();
    }
    violations
        .iter()
        .filter(|violation| !is_unenforced(violation))
        .cloned()
        .collect()
}

/// Whether `input_schema` declares a member a sampling rule is submitted in — the
/// only documents any of these bounds belongs to, so an operation whose input
/// declares none can carry no unapplied requirement and is never read for one.
///
/// Read off the MODEL, by the same member-name spelling a violation path uses
/// (`aws_smithy_schema_server::constraints::path::member`), rather than from a
/// list of operation names: an operation that comes to take such a document is
/// covered without this module being edited.
pub(super) fn carries_a_sampling_rule(input_schema: &Schema) -> bool {
    input_schema.members().iter().any(|member| {
        member.member_name().is_some_and(|name| {
            SAMPLING_RULE_DOCUMENTS.contains(&path::member(name).as_str())
        })
    })
}

/// Whether `req` is one to serve past the constraint walk: the walk refuses it,
/// and everything it found is a bound this service does not apply.
///
/// The judgement, the collecting walk it reads and the bound on it are
/// `service_common`'s ([`service_common::past_the_walk`], the one home for the
/// two steps this takes); the one thing stated here is WHICH requirements go
/// unapplied ([`is_unenforced`]).
pub(super) fn served_past_the_walk<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> bool {
    service_common::past_the_walk::only_unapplied_requirements::<Op>(protocol, req, is_unenforced)
}

#[cfg(test)]
mod tests {
    use super::{applied, is_unenforced};
    use aws_smithy_schema_server::{Violation, ViolationKind};

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("submitted".to_string()),
            sensitive: false,
        }
    }

    /// Only a MATCHER's `@length` maximum goes unapplied: not its minimum, not a
    /// bound on the rule's name, its numbers or its attributes, and not a member
    /// of another document that happens to share a matcher's name.
    #[test]
    fn only_a_sampling_rule_matcher_maximum_is_unapplied() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "the created rule's service name past its maximum",
                violation("samplingRule.serviceName", ViolationKind::MaxLength(64)),
                true,
            ),
            (
                "the update document's service name past its maximum",
                violation(
                    "samplingRuleUpdate.serviceName",
                    ViolationKind::MaxLength(64),
                ),
                true,
            ),
            (
                "the created rule's URL path past its maximum",
                violation("samplingRule.uRLPath", ViolationKind::MaxLength(128)),
                true,
            ),
            (
                "the created rule's HTTP method past its maximum",
                violation("samplingRule.hTTPMethod", ViolationKind::MaxLength(10)),
                true,
            ),
            (
                "the created rule's host past its maximum",
                violation("samplingRule.host", ViolationKind::MaxLength(64)),
                true,
            ),
            (
                "the created rule's service type past its maximum",
                violation("samplingRule.serviceType", ViolationKind::MaxLength(64)),
                true,
            ),
            (
                "the created rule's resource ARN past its maximum",
                violation("samplingRule.resourceARN", ViolationKind::MaxLength(500)),
                true,
            ),
            (
                "a matcher under a minimum",
                violation("samplingRule.serviceName", ViolationKind::MinLength(1)),
                false,
            ),
            (
                "the rule name past its maximum",
                violation("samplingRule.ruleName", ViolationKind::MaxLength(32)),
                false,
            ),
            (
                "an attribute value past its maximum",
                violation(
                    "samplingRule.attributes.channel",
                    ViolationKind::MaxLength(32),
                ),
                false,
            ),
            (
                "the attribute map past its own maximum",
                violation("samplingRule.attributes", ViolationKind::MaxLength(5)),
                false,
            ),
            (
                "a matcher name on another document",
                violation("group.host", ViolationKind::MaxLength(64)),
                false,
            ),
            (
                "a top-level member of the same name",
                violation("host", ViolationKind::MaxLength(64)),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = is_unenforced(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unenforced == {expected}, got {actual}"
            );
        }
    }

    /// A request breaking an applied requirement BESIDE an unapplied one is still
    /// refused, and for the applied one alone.
    #[test]
    fn an_applied_requirement_beside_an_unapplied_one_still_refuses() {
        let unapplied = violation("samplingRule.serviceName", ViolationKind::MaxLength(64));
        let enforced = violation("samplingRule.ruleName", ViolationKind::MaxLength(32));

        let cases: Vec<(&str, Vec<Violation>, Vec<Violation>)> = vec![
            ("nothing broken at all", Vec::new(), Vec::new()),
            (
                "the unapplied bound alone",
                vec![unapplied.clone()],
                Vec::new(),
            ),
            (
                "an applied bound beside it",
                vec![unapplied.clone(), enforced.clone()],
                vec![enforced.clone()],
            ),
            (
                "the applied bound alone",
                vec![enforced.clone()],
                vec![enforced.clone()],
            ),
        ];

        for (case, submitted, expected) in &cases {
            let actual = applied(submitted);
            let paths: Vec<&str> = actual.iter().map(|v| v.path.as_str()).collect();
            let wanted: Vec<&str> = expected.iter().map(|v| v.path.as_str()).collect();
            assert_eq!(
                paths, wanted,
                "case {case:?}: expected the applied violations at {wanted:?}, got {paths:?}"
            );
        }
    }
}
