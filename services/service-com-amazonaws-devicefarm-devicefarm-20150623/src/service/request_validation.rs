// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands
//! [`Refusal::Invalid`] to `service.rs` STRUCTURALLY — one [`Violation`] per offending
//! member, carrying the dotted path it sits at, what it failed and what it held — because
//! no model records the sentence a service says. This module is the three choices Device
//! Farm makes about that sentence, and each is made for a CLASS of member or constraint
//! rather than for one operation:
//!
//! * a value that the ARN parse of one of this service's ARN members refused is refused as a
//!   BAD ARN and not as a member outside a bound: Device Farm parses an ARN before it
//!   reports anything about its length or its expression, so the whole refusal is this
//!   service's own ARN sentence ([`crate::state::invalid_arn_message`], the one the handlers
//!   that judge an ARN themselves already state), naming the value the request sent and
//!   nothing of the constraint it broke. ONE sentence however many constraints that one
//!   value breaks, and whatever else the request carried. A value LONGER than that member's
//!   `@length` maximum is the one exception: the boundary holds a value to that maximum
//!   before the service reads it as an ARN, so that one keeps the generic clause;
//! * an enumerated type's value SET is listed lexicographically rather than in the order the
//!   model declares its members, and a `@pattern` is quoted as the expression the WHOLE
//!   value has to match rather than as the model's FIND. Both renderings are derived from the
//!   value set and the expression themselves, so each belongs to the TYPE: one type is stated
//!   alike wherever it is carried, at whatever depth and in whatever operation, and a shape
//!   the model gains needs nothing added here;
//! * a clause about a COLLECTION names the collection the request submitted rather than a
//!   count of its items: a list with no elements is `[]` and a map with no entries `{}`
//!   ([`quoting_an_empty_submitted_collection`]). A collection the request DID carry
//!   elements of is quoted by the pass that still holds the request
//!   ([`super::submitted_collections`]) — this seam is handed the violations alone — which
//!   words its clauses and its refusal through the functions below, so the two paths cannot
//!   state one violation differently.
//!
//! The envelope, the clause and every constraint class's requirement belong to
//! [`service_common::validation_message`] — the shared home for this wording — and to the
//! framework behind it. None of them is spelled here, so this service cannot word a
//! constraint differently from the services that state the same sentence.

use service_common::validation::whole_value_expression_keeping_anchors;
use service_common::validation_message::{
    envelope_over, in_sorted_enum_order, quoting_an_empty_submitted_collection,
};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code a boundary constraint refusal of this service carries.
///
/// It is the code the framework's own refusal channel picks for the class on this
/// `awsJson1_1` service, and the one this service's recorded boundary refusals carry —
/// including the ones stating the ARN sentence below, which is why that sentence does not
/// travel with the modelled `ArgumentException` its HANDLERS answer. Restated here because a
/// chosen message travels with the code a client branches on.
pub(crate) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // An EMPTY collection is the one a clause can state with no request in hand: the walk's
    // own summary determines it completely. Anything it carried elements of was already
    // quoted by the pass that holds the request, which answers before this seam is reached.
    let stated: Vec<Violation> = violations
        .iter()
        .map(|violation| quoting_an_empty_submitted_collection(violation.clone()))
        .collect();
    let clauses: Vec<String> = stated.iter().map(clause).collect();
    stated_over(&stated, &clauses)
}

/// The refusal the violations of one request travel in: this service's ARN sentence where
/// the request's ARN was the thing refused, and the validation envelope over `clauses`
/// otherwise.
///
/// The `RefusalWording` of [`super::submitted_collections`] as well as the body of
/// [`refused`], so a request whose clauses that pass restated and one it left alone are
/// refused by the one rule.
pub(crate) fn stated_over(violations: &[Violation], clauses: &[String]) -> Option<Refused> {
    // The ARN parse runs FIRST, so it decides the answer even when the same request also
    // breaks another member's rule — and the value it names is the one the request sent.
    if let Some(value) = refused_arn(violations) {
        return Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: malformed_arn_message(value),
        });
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope_over(clauses)?,
    })
}

/// The clause ONE violation of this service earns: the framework's own sentence, with an
/// enumerated type's value set listed lexicographically and a `@pattern` quoted as the
/// expression the WHOLE value has to match.
///
/// The `ClauseWording` of [`super::submitted_collections`] as well as the clause [`refused`]
/// states, for the same reason: one violation cannot read two ways depending on which of the
/// two paths worded it.
pub(crate) fn clause(violation: &Violation) -> String {
    let stated = in_sorted_enum_order(violation);
    match &stated.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(whole_value_pattern(pattern)),
            ..stated.clone()
        },
        _ => stated,
    }
    .message()
}

/// The expression a `@pattern` requirement of this service quotes: the one the WHOLE value
/// has to match ([`whole_value_expression_keeping_anchors`], the tree's home for that
/// dialect).
///
/// A Smithy `@pattern` is a FIND rather than a whole-value match, so an expression that
/// anchors neither end admits the match anywhere in the value; the expression a caller would
/// have to satisfy as a whole match is that one opened at each end the model left open. The
/// CHECK still uses the model's pattern as written: only the quoting differs.
///
/// The `PatternRendering` of [`super::submitted_collections`] as well as [`clause`]'s own, so
/// the expression inside a constraint SET that layer states and the one a clause about the
/// member itself states are the same expression.
pub(crate) fn whole_value_pattern(pattern: &str) -> String {
    whole_value_expression_keeping_anchors(pattern)
}

/// The message this service's boundary states for a value its ARN members cannot hold: its
/// own ARN sentence ([`crate::state::invalid_arn_message`]), opened by the space the
/// recorded refusals of that boundary carry in front of it.
fn malformed_arn_message(value: &str) -> String {
    format!(" {}", crate::state::invalid_arn_message(value))
}

/// The value the first ARN member of `violations` carried, or `None` when the refusal is
/// about no ARN member at all.
fn refused_arn(violations: &[Violation]) -> Option<&str> {
    violations
        .iter()
        .find_map(|violation| refuses_an_arn(violation).then_some(violation.value.as_deref())?)
}

/// Whether `violation` reports a value the ARN parse of one of this service's ARN members
/// refused.
///
/// A value LONGER than the member's `@length` maximum is not one of them: the boundary holds
/// a value to that maximum before the service reads it as an ARN, so such a value is refused
/// by the generic constraint clause and never reaches the parse, while every other defect of
/// an ARN — too short for one, or outside the expression an ARN has to match — is the
/// parse's and earns its one sentence.
///
/// Two facts of the model decide which members those are. The SHAPES: every ARN this service
/// takes targets `AmazonResourceName`, `DeviceFarmArn` or `AmazonRoleResourceName`
/// (`smithy_query(query="operation", operation="GetDevicePoolCompatibility,TagResource,\
/// CreateProject")`), each a string under a `@length` bound and an `^arn:…$` `@pattern` and
/// nothing else — so only a length or an expression can be broken on one, and a member
/// ABSENT from the request is a fact about the request's shape rather than about an ARN.
/// The MEMBERS: the model names each of them `arn`, `<thing>Arn`/`<thing>Arns` or
/// `Resource<ARN>`, and names no other member that way ([`names_an_arn`]), so the member a
/// clause sits at says whether the value had to be an ARN. Any segment of the path may carry
/// it: an ARN member nested in a structure (`test.testPackageArn`) and an element of a list
/// of ARNs (`<member>.1.member`) are both one value that had to be an ARN.
fn refuses_an_arn(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::Pattern(_)
    ) && violation.path.split('.').any(names_an_arn)
}

/// Whether one member-path segment names an ARN member of this service's model: the member
/// `arn` itself, or one whose name ends in the `Arn`/`ARN` word — in the singular or, for a
/// list of them, the plural.
///
/// The word BOUNDARY is what is matched, never a bare three-letter ending: the capital
/// opening the word is how the model spells a suffixed member (`testPackageArn`,
/// `ResourceARN`), so a member whose name merely ends in those letters is not read as one.
fn names_an_arn(segment: &str) -> bool {
    /// The two spellings of the ARN word the model suffixes a member name with.
    const ARN_WORD: [&str; 2] = ["Arn", "ARN"];

    let singular = segment.strip_suffix('s').unwrap_or(segment);
    singular.eq_ignore_ascii_case("arn") || ARN_WORD.iter().any(|word| singular.ends_with(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path` over the value `value`, as the validating walk
    /// reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The refusal this service states for `violations`.
    fn stated(violations: Vec<Violation>) -> Refused {
        refused(&Refusal::Invalid(violations)).expect("an input-constraint refusal is stated")
    }

    /// RULE: a value the ARN parse refused is refused as a bad ARN — this service's ARN
    /// sentence naming the submitted value — whatever member carried it, at whatever depth,
    /// and whichever defect the parse found.
    ///
    /// The rows span the member forms the model spells an ARN with, the two ARN shapes'
    /// length minima (32 and 20) and both defects the parse reports.
    #[test]
    fn a_value_the_arn_parse_refused_is_refused_as_a_bad_arn() {
        let rows: [(&str, &str, ViolationKind, &str); 6] = [
            (
                "an ARN nested in a structure, under the length minimum",
                "test.testPackageArn",
                ViolationKind::MinLength(32),
                "arn:aws:devicefarm:short",
            ),
            (
                "the role ARN member, under its own length minimum",
                "executionRoleArn",
                ViolationKind::MinLength(20),
                "arn:aws:iam::0",
            ),
            (
                "the role ARN member, outside its expression",
                "executionRoleArn",
                ViolationKind::Pattern("^arn:aws:iam::[0-9]{12}:role/.+$".to_string()),
                "arn:aws:iam::000000000000:user/not-a-role",
            ),
            (
                "the bare arn member, outside its expression",
                "arn",
                ViolationKind::Pattern("^arn:aws:devicefarm:.+$".to_string()),
                "arn:aws:s3:::a-bucket",
            ),
            (
                "the tagging member the model spells in capitals",
                "resourceARN",
                ViolationKind::Pattern("^arn:aws:devicefarm:.+$".to_string()),
                "not-an-arn",
            ),
            (
                "an element of a list of ARNs",
                "vpceConfigurationArns.1.member",
                ViolationKind::MinLength(32),
                "arn:aws:devicefarm:x",
            ),
        ];

        for (case, path, kind, value) in rows {
            let stated = stated(vec![violation(path, kind.clone(), Some(value))]);
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message,
                malformed_arn_message(value),
                "case {case:?}: expected the ARN sentence naming {value:?}, got {:?}",
                stated.message
            );
            assert!(
                stated
                    .message
                    .ends_with(&crate::state::invalid_arn_message(value)),
                "case {case:?}: expected this service's own ARN sentence, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: one bad ARN is ONE sentence, however many of its shape's constraints that one
    /// value breaks, and the ARN decides the answer even when another member is refused in
    /// the same request.
    #[test]
    fn a_bad_arn_is_one_sentence_whatever_else_the_request_broke() {
        let value = "arn:aws:iam::000000";
        let long_name = "p".repeat(257);
        let rows: [(&str, Vec<Violation>); 3] = [
            (
                "both of the role shape's constraints broken at once",
                vec![
                    violation("executionRoleArn", ViolationKind::MinLength(20), Some(value)),
                    violation(
                        "executionRoleArn",
                        ViolationKind::Pattern("^arn:aws:iam::[0-9]{12}:role/.+$".to_string()),
                        Some(value),
                    ),
                ],
            ),
            (
                "another member refused ahead of the ARN",
                vec![
                    violation("name", ViolationKind::MaxLength(256), Some(&long_name)),
                    violation("executionRoleArn", ViolationKind::MinLength(20), Some(value)),
                ],
            ),
            (
                "another member refused behind the ARN",
                vec![
                    violation("executionRoleArn", ViolationKind::MinLength(20), Some(value)),
                    violation("name", ViolationKind::MaxLength(256), Some(&long_name)),
                ],
            ),
        ];

        for (case, violations) in rows {
            let stated = stated(violations);
            assert_eq!(
                stated.message,
                malformed_arn_message(value),
                "case {case:?}: expected the one ARN sentence, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member that the ARN parse did not refuse keeps the validation envelope, with
    /// the constraint it broke stated and no ARN sentence — an ARN LONGER than its member's
    /// maximum included, a member whose name merely ends in the letters of the ARN word, and
    /// an ARN member that was ABSENT rather than malformed.
    #[test]
    fn a_member_the_arn_parse_did_not_refuse_keeps_the_validation_envelope() {
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a name past its maximum",
                violation("name", ViolationKind::MaxLength(256), Some("p")),
                "Member must have length less than or equal to 256",
            ),
            (
                "an ARN past its member's maximum",
                violation(
                    "test.testPackageArn",
                    ViolationKind::MaxLength(1011),
                    Some("arn:aws:devicefarm:us-west-2:123456789012:project:very-long"),
                ),
                "Member must have length less than or equal to 1011",
            ),
            (
                "a member whose name merely ends in those letters",
                violation("barn", ViolationKind::MinLength(32), Some("x")),
                "Member must have length greater than or equal to 32",
            ),
            (
                "an absent required ARN member",
                violation("arn", ViolationKind::MissingRequiredMember, None),
                "Member must not be null",
            ),
        ];

        for (case, violated, requirement) in rows {
            let stated = stated(vec![violated]);
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
            assert!(
                stated
                    .message
                    .ends_with(&format!("failed to satisfy constraint: {requirement}")),
                "case {case:?}: expected the clause to state {requirement:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a `@pattern` requirement quotes the expression the WHOLE value has to match: an
    /// end the model anchors keeps its anchor, and an end it leaves open admits any run of
    /// characters there, because a Smithy `@pattern` is a find rather than a whole-value
    /// match.
    ///
    /// The rows are this service's own expressions
    /// (`smithy_query(query="shape", shape="NonEmptyString,AmazonResourceName")`), one
    /// anchored at neither end and one at both.
    #[test]
    fn a_pattern_requirement_quotes_the_whole_value_expression() {
        let rows: [(&str, &str, &str); 2] = [
            (
                "an expression the model anchors at neither end",
                r"\S",
                r".*\S.*",
            ),
            (
                "an expression the model anchors at both ends",
                "^arn:aws:devicefarm:.+$",
                "^arn:aws:devicefarm:.+$",
            ),
        ];

        for (case, declared, quoted) in rows {
            // A member that is not an ARN, so the clause rather than the ARN sentence is what
            // states the expression.
            let stated = stated(vec![violation(
                "name",
                ViolationKind::Pattern(declared.to_string()),
                Some(" "),
            )]);
            let expected = format!(
                "1 validation error detected: Value ' ' at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {quoted}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: an enumerated type's value set is listed lexicographically, whatever order it
    /// reached the clause in, and nothing else about the clause moves.
    #[test]
    fn an_enum_value_set_is_listed_lexicographically() {
        // `TestGridSessionArtifactCategory` is declared [VIDEO, LOG]
        // (`smithy_query(query="shape", shape="TestGridSessionArtifactCategory")`), so the
        // declaration order and the listed order differ.
        let rows: [(&str, Vec<&str>); 3] = [
            ("as the model declares it", vec!["VIDEO", "LOG"]),
            ("reversed", vec!["LOG", "VIDEO"]),
            (
                "a wider set of the same kind of values",
                vec!["VIDEO", "LOG", "AUDIO"],
            ),
        ];

        for (case, declared) in rows {
            let mut listed = declared.clone();
            listed.sort_unstable();
            let stated = stated(vec![violation(
                "type",
                ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_string()).collect()),
                Some("SCREENSHOT"),
            )]);
            let expected = format!(
                "1 validation error detected: Value 'SCREENSHOT' at 'type' failed to satisfy \
                 constraint: Member must satisfy enum value set: [{}]",
                listed.join(", ")
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a clause about a collection names the collection the request submitted — `[]`
    /// for a list with no elements, `{}` for a map with no entries — and never a count of
    /// items.
    #[test]
    fn a_clause_about_an_empty_collection_names_the_submitted_collection() {
        let rows: [(&str, &str, &str); 2] = [
            ("a list with no elements", "0 items", "[]"),
            ("a map with no entries", "0 entries", "{}"),
        ];

        for (case, summarised, quoted) in rows {
            let stated = stated(vec![violation(
                "vpcConfig.securityGroupIds",
                ViolationKind::MinLength(1),
                Some(summarised),
            )]);
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at 'vpcConfig.securityGroupIds' \
                 failed to satisfy constraint: Member must have length greater than or equal to 1"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: only an input-constraint refusal is this service's to word.
    #[test]
    fn an_authentication_refusal_keeps_the_frameworks_wording() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        assert_eq!(
            refused(&Refusal::Invalid(Vec::new())),
            None,
            "a refusal carrying no violation has nothing to state"
        );
    }
}
