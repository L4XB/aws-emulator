// SPDX-License-Identifier: CC0-1.0

//! The clause form the POLICY backend of this endpoint states a constraint refusal in, as
//! rule 6 of [`super`] states it, and the `fieldList` it carries beside it (rule 9).
//!
//! [`super`] owns the walk over the violations — which clauses a refusal states and in what
//! order — and this module owns what this backend says differently: the envelope's full
//! stop, the member addressed as a JSON pointer, the LENGTH a `@length` violation counted in
//! place of the value, the window a bounded member states, the `@pattern` published as the
//! model spells it, and the per-field list.
//!
//! WHY A SEPARATE FORM: `bedrock-agentcore-control` is one endpoint in front of several
//! AgentCore services, one per resource family (see [`super::VALUE_LESS_FAMILIES`]), and the
//! policy backend — the engines, their policies and the generations and summaries over them —
//! words a refusal like neither of the other two forms. Its recorded refusals keep rule 1's
//! violation COUNT but follow it with a full stop, address the offending member as the JSON
//! pointer that names it in the request, quote no value of the caller's, state a `@range` or
//! `@length` violation as the whole window the model declares, and carry the modelled
//! `ValidationException.fieldList` with one entry per clause:
//!
//! ```text
//! 1 validation error detected. Value at '/maxResults' failed to satisfy constraint: Member must be between 1 and 100, inclusive
//! 1 validation error detected. Value with length 60 at '/policyId' failed to satisfy constraint: Member must have length between 12 and 59, inclusive
//! ```
//!
//! The LENGTH is the one measurement of its own input a clause here states: `@length` counts
//! a string's characters, a collection's elements and a blob's bytes, none of which a
//! [`Violation`] carries (it holds the BOUND that failed), so it is read off the value
//! ([`stated_length`]) — and it is a measurement rather than the value, so a caller's own
//! bytes still never come back inside a refusal of this family.
//!
//! The WINDOW half of a requirement is read off the MODEL for the same reason, through the
//! reading both window forms share ([`super::windows`]); [`WINDOWS`] is this family's own
//! catalog of it.

use std::sync::LazyLock;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use service_common::validation::SubmittedEcho;

use super::windows::{At, Catalog};
use super::{windows, CLAUSE_MARKER};

/// The first URI segment of every resource family the policy backend serves, and so of every
/// operation whose refusal is stated in this form.
///
/// Read off the operation's own modelled `@http` URI the way [`super::echo_of`] reads the
/// echo policy, so every operation of a listed family is worded alike and an operation added
/// to one later needs no change here. The two segments are the whole of that backend's
/// surface: every modelled policy operation binds a URI under `/policy-engines` (the engines,
/// their policies, policy summaries, policy generations and generation summaries) or under
/// `/policy-engine-summaries` (`smithy_query(query="operation", operation="…")` over the
/// policy operations).
///
/// Attested by the recorded refusals of a `ListPolicyEngines` and a `ListPolicyEngineSummaries`
/// whose `maxResults` was outside `@range(1, 100)`, a `GetPolicySummary` whose `policyId` was
/// past `ResourceId`'s `@length` maximum, and an `UpdatePolicyEngine` whose
/// `description.optionalValue` was empty.
pub(super) const FAMILIES: &[&str] = &["policy-engines", "policy-engine-summaries"];

/// This form's envelope over the clauses of one refusal, or `None` when there are none.
///
/// The count is followed by a PERIOD where the counted envelope follows it with a colon; the
/// count word and the clause separator are the counted envelope's own ([`super::envelope`],
/// which is the framework's), so a refusal of two members is stated the way a refusal of one
/// is rather than in a format invented here.
pub(super) fn envelope(clauses: &[String]) -> Option<String> {
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected. {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected. {}",
            clauses.join("; ")
        )),
    }
}

/// One clause of this form: the length the check counted when it counted one, the offending
/// member as the JSON pointer that names it in the request, and the requirement it failed.
pub(super) fn clause(path: &str, requirement: &str, length: Option<usize>) -> String {
    format!(
        "{}at '{}' {CLAUSE_MARKER}{requirement}",
        subject(length),
        pointer(path)
    )
}

/// What a clause names before the member: for a `@length` violation the LENGTH that check
/// counted, and for every other class nothing of the value at all.
fn subject(length: Option<usize>) -> String {
    match length {
        Some(length) => format!("Value with length {length} "),
        None => "Value ".to_string(),
    }
}

/// The member as this form addresses it: the JSON pointer that names it in the request, which
/// is both the subject of a clause and what a `fieldList` entry names its member by.
///
/// `path` is the dotted path the framework's walk reports the violation at, and the pointer is
/// the tree's one spelling of one ([`service_common::json_pointer`]) rather than a second copy
/// of that rule.
pub(super) fn pointer(path: &str) -> String {
    service_common::json_pointer::json_pointer(path)
}

/// The length a `@length` violation's clause states, or `None` for every other class and for
/// a value nothing at hand measures.
///
/// Read by the tree's one reading of the validating walk's own renderings
/// ([`service_common::validation_message::stated_length`]), so no two services state two
/// different lengths for one value. `echo` is how a clause can state the value that violation
/// is about, as the one read of the request collected it
/// (`service_common::validation::refusing_violations_with_lists_and_echoes`): the value the
/// VIOLATION carries is bounded by what a clause may quote — a `@sensitive` member's is held
/// to the framework's own echo ceiling, and past that it is an elision, which measures the
/// rendering rather than the value — while `@length` counts the characters of the value the
/// caller sent, whatever its size. A value nothing at hand measures states no length rather
/// than a number nothing counted.
pub(super) fn stated_length(violation: &Violation, echo: &SubmittedEcho) -> Option<usize> {
    service_common::validation_message::stated_length(violation, echo)
}

/// The requirement this form states for one violation at `path`, or `None` for a class
/// [`super`] has no wording for — the window this family's model declares at that member,
/// through the reading both window forms share ([`super::windows::requirement`]).
///
/// A `@pattern` is rule 3's one exception: this backend publishes the expression exactly as the
/// model spells it, the `^` and `$` that make the match total included, where every other
/// backend of this endpoint drops them. Attested by the recorded refusals of a
/// `GetPolicySummary` and an `UpdatePolicyEngine` whose `policyEngineId` was outside
/// `ResourceId`'s grammar, both of which quote the anchored expression.
pub(super) fn requirement(path: &str, kind: &ViolationKind) -> Option<String> {
    if let ViolationKind::Pattern(pattern) = kind {
        return Some(super::pattern_requirement_as_written(pattern));
    }
    windows::requirement(path, WINDOWS.at(path), kind)
}

/// Every bounded member of the shapes a [`FAMILIES`] operation's input reaches, under the
/// member path the framework's walk reports it at.
///
/// Built once off the generated schemas, so a bound that changes in the model changes here
/// with it rather than being restated, and
/// [`tests::every_bounded_member_of_the_family_keeps_its_window`] pins that every bounded
/// member of the shapes listed below reaches it.
static WINDOWS: LazyLock<Catalog> = LazyLock::new(|| Catalog::of(&shapes()));

/// Every shape a [`FAMILIES`] operation's input reaches that declares a bounded member, as
/// the generated schema statics: the operations' own input shapes, and the one structure a
/// bounded member of theirs is nested in.
///
/// All of them rather than the ones a report happened to cite — a window is a property of the
/// model, not of the request that tripped it. A shape missing from this list is not a wrong
/// clause, only a clause that states the bound that failed rather than the whole window,
/// which is why the wrappers reached THROUGH A MAP (a policy information provider's
/// configuration and its url) are left out: a map entry's path carries the caller's own key,
/// so no path can be stated for them here, and a member NAME one of them shares with a listed
/// shape would otherwise take that shape's window.
///
/// Source: `smithy_query(query="operation", operation="…")` over the policy operations, whose
/// input shapes these are, and `smithy_query(query="shape", shape="UpdatedDescription")` for
/// the nested wrapper.
fn shapes() -> Vec<(At, &'static Schema)> {
    use crate::ops::types as t;
    let mut shapes: Vec<(At, &'static Schema)> = [
        t::CREATE_POLICY_ENGINE_INPUT_SCHEMA,
        t::UPDATE_POLICY_ENGINE_INPUT_SCHEMA,
        t::GET_POLICY_ENGINE_INPUT_SCHEMA,
        t::DELETE_POLICY_ENGINE_INPUT_SCHEMA,
        t::LIST_POLICY_ENGINES_INPUT_SCHEMA,
        t::GET_POLICY_ENGINE_SUMMARY_INPUT_SCHEMA,
        t::LIST_POLICY_ENGINE_SUMMARIES_INPUT_SCHEMA,
        t::CREATE_POLICY_INPUT_SCHEMA,
        t::UPDATE_POLICY_INPUT_SCHEMA,
        t::GET_POLICY_INPUT_SCHEMA,
        t::DELETE_POLICY_INPUT_SCHEMA,
        t::LIST_POLICIES_INPUT_SCHEMA,
        t::GET_POLICY_SUMMARY_INPUT_SCHEMA,
        t::LIST_POLICY_SUMMARIES_INPUT_SCHEMA,
        t::START_POLICY_GENERATION_INPUT_SCHEMA,
        t::GET_POLICY_GENERATION_INPUT_SCHEMA,
        t::GET_POLICY_GENERATION_SUMMARY_INPUT_SCHEMA,
        t::LIST_POLICY_GENERATIONS_INPUT_SCHEMA,
        t::LIST_POLICY_GENERATION_SUMMARIES_INPUT_SCHEMA,
        t::LIST_POLICY_GENERATION_ASSETS_INPUT_SCHEMA,
    ]
    .into_iter()
    .map(|schema| (At::Member, schema))
    .collect();
    // The wrapper an engine's description travels in on an update: its own bounded member is
    // reported under the `description` member that targets it, and under that path alone —
    // another wrapper of the same model declares the same member name with other bounds.
    shapes.push((At::Nested("description"), t::UPDATED_DESCRIPTION_SCHEMA));
    shapes
}

/// One row of [`tests::a_clause_states_the_pointer_and_the_counted_length`]: what the row is
/// a case of, the dotted member path, the violation's class, the value the violation was left
/// holding, the value the request carried, and the subject the clause states.
#[cfg(test)]
type LengthCase<'v> = (
    &'static str,
    &'static str,
    ViolationKind,
    Option<&'v str>,
    Option<&'v str>,
    String,
);

#[cfg(test)]
mod tests {
    //! The parts of this form that need no request: the window catalog this model declares,
    //! the clause and the envelope. The end-to-end half — which operation is worded this way,
    //! and the `fieldList` the body carries — is `tests/all/policy_refusal_wording.rs`.

    use super::*;

    /// One violation of `kind` at `path`, holding the value the caller submitted — which is
    /// how this service's seam hands a violation on.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// A bounded member states the WINDOW the model declares, both bounds of it, whether the
    /// value fell below the minimum or above the maximum — at a top-level member, at a
    /// nested one, and on either constraint class.
    #[test]
    fn a_bounded_member_states_the_window_the_model_declares() {
        // (case, member path, the violation the walk found, the requirement stated).
        // Sources: `smithy_query(query="operation", operation="ListPolicyEngines,
        // GetPolicySummary,CreatePolicy,ListPolicies,StartPolicyGeneration")` and
        // `smithy_query(query="shape", shape="UpdatedDescription")`.
        let rows: [(&str, &str, ViolationKind, &str); 8] = [
            (
                "a page size below its minimum",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                "Member must be between 1 and 100, inclusive",
            ),
            (
                "the same member past its maximum: the same window",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
                "Member must be between 1 and 100, inclusive",
            ),
            (
                "an identifier past its length maximum",
                "policyId",
                ViolationKind::MaxLength(59),
                "Member must have length between 12 and 59, inclusive",
            ),
            (
                "another identifier of the same type",
                "policyGenerationId",
                ViolationKind::MinLength(12),
                "Member must have length between 12 and 59, inclusive",
            ),
            (
                "a nested member of the description wrapper",
                "description.optionalValue",
                ViolationKind::MinLength(1),
                "Member must have length between 1 and 4096, inclusive",
            ),
            (
                "a resource name",
                "name",
                ViolationKind::MaxLength(48),
                "Member must have length between 1 and 48, inclusive",
            ),
            (
                "an idempotency token",
                "clientToken",
                ViolationKind::MinLength(33),
                "Member must have length between 33 and 256, inclusive",
            ),
            (
                "a continuation token",
                "nextToken",
                ViolationKind::MaxLength(2048),
                "Member must have length between 1 and 2048, inclusive",
            ),
        ];

        for (case, path, kind, expected) in rows {
            let actual = requirement(path, &kind);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every other class but a `@pattern` states the sentence every backend of this endpoint
    /// states: a bounded member's window and the anchored expression are this form's own.
    #[test]
    fn every_other_class_states_the_shared_requirement() {
        let rows: [(&str, ViolationKind); 2] = [
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
            ),
            ("a repeated element", ViolationKind::UniqueItems),
        ];

        for (case, kind) in rows {
            let actual = requirement("name", &kind);
            let shared = super::super::requirement_of(&kind);
            assert_eq!(
                actual, shared,
                "case {case:?}: expected the shared requirement {shared:?}, got {actual:?}"
            );
        }
    }

    /// A `@pattern` is published as the model spells it — the anchors included — where every
    /// other backend of this endpoint drops them, at whatever member and whatever the
    /// expression.
    #[test]
    fn a_pattern_is_published_as_the_model_spells_it() {
        // (case, the member the walk reported, the pattern the model declares). Sources:
        // `smithy_query(query="operation", operation="GetPolicySummary,CreatePolicyEngine")`
        // for `ResourceId`, `PolicyEngineName` and `KmsKeyArn`.
        let rows: [(&str, &str, &str); 4] = [
            (
                "an identifier outside its grammar",
                "policyEngineId",
                "^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$",
            ),
            (
                "another identifier of the same type",
                "policyId",
                "^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$",
            ),
            (
                "a resource name",
                "name",
                "^[A-Za-z][A-Za-z0-9_]*$",
            ),
            (
                "a key ARN, whose expression carries no trailing anchor of its own",
                "encryptionKeyArn",
                "^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$",
            ),
        ];

        for (case, path, pattern) in rows {
            let actual = requirement(path, &ViolationKind::Pattern(pattern.to_string()));
            let expected =
                format!("Member must satisfy regular expression pattern: {pattern}");
            assert_eq!(
                actual.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A clause names the member as the pointer into the request, states the LENGTH a
    /// `@length` check counted and nothing of the value for any other class, and never
    /// quotes the value itself.
    ///
    /// The length is the one the check counted on the value the REQUEST carried, whatever
    /// its size and however much of it the violation itself was left holding: the rows below
    /// span a value the violation carries whole, one the framework elided past its own echo
    /// ceiling, a `@sensitive` member's (dropped as the violation was recorded and restored
    /// only as far as a clause may quote), and a value whose characters outnumber neither
    /// its bytes nor the other way round.
    #[test]
    fn a_clause_states_the_pointer_and_the_counted_length() {
        // (case, the dotted path the walk reports, the violation's class, the value the
        // violation was left holding, the value the request carried, the subject stated)
        let long = "d".repeat(4097);
        let elided = service_common::validation::quoted_echo_up_to(&long, 256).into_owned();
        // Two bytes per character, so a clause reading the elision's byte count would state
        // twice the length the check counted.
        let wide = "é".repeat(4097);
        let rows: [LengthCase<'_>; 8] = [
            (
                "a length maximum on a top-level member",
                "policyId",
                ViolationKind::MaxLength(59),
                Some("Engine_abcdefghij_and_then_some_more_characters_here_padding"),
                Some("Engine_abcdefghij_and_then_some_more_characters_here_padding"),
                "Value with length 60 at '/policyId'".to_string(),
            ),
            (
                "a length minimum on a nested member",
                "description.optionalValue",
                ViolationKind::MinLength(1),
                Some(""),
                Some(""),
                "Value with length 0 at '/description/optionalValue'".to_string(),
            ),
            (
                "a value the framework elided past its own echo ceiling",
                "description.optionalValue",
                ViolationKind::MaxLength(4096),
                Some(elided.as_str()),
                Some(long.as_str()),
                "Value with length 4097 at '/description/optionalValue'".to_string(),
            ),
            (
                "a `@sensitive` member, whose value the walk dropped altogether",
                "description.optionalValue",
                ViolationKind::MaxLength(4096),
                None,
                Some(long.as_str()),
                "Value with length 4097 at '/description/optionalValue'".to_string(),
            ),
            (
                "a value whose characters are not its bytes",
                "description.optionalValue",
                ViolationKind::MaxLength(4096),
                Some(elided.as_str()),
                Some(wide.as_str()),
                "Value with length 4097 at '/description/optionalValue'".to_string(),
            ),
            (
                "a range violation states no length",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                Some("0"),
                Some("0"),
                "Value at '/maxResults'".to_string(),
            ),
            (
                "a pattern violation states no length",
                "name",
                ViolationKind::Pattern("^[A-Za-z][A-Za-z0-9_]*$".to_string()),
                Some("9engine"),
                Some("9engine"),
                "Value at '/name'".to_string(),
            ),
            (
                "an absent member states no length",
                "name",
                ViolationKind::MissingRequiredMember,
                None,
                None,
                "Value at '/name'".to_string(),
            ),
        ];

        for (case, path, kind, stored, submitted, subject) in rows {
            let violation = violation(path, kind, stored);
            let echo = match submitted {
                Some(submitted) => SubmittedEcho::Rendered(submitted.to_string()),
                None => SubmittedEcho::Absent,
            };
            let requirement =
                requirement(path, &violation.kind).expect("this form words the class");
            let actual = clause(path, &requirement, stated_length(&violation, &echo));
            let expected = format!("{subject} failed to satisfy constraint: {requirement}");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains("Value '"),
                "case {case:?}: this form quotes no value, got {actual:?}"
            );
        }
    }

    /// The envelope keeps the count and follows it with a full stop, however many clauses it
    /// closes over.
    #[test]
    fn the_envelope_counts_the_clauses_and_ends_the_count_with_a_full_stop() {
        assert_eq!(envelope(&[]), None, "case \"no clause\": nothing to word");
        let one = envelope(&["first".to_string()]).expect("one clause words a refusal");
        assert_eq!(
            one, "1 validation error detected. first",
            "case \"one clause\": got {one:?}"
        );
        let two = envelope(&["first".to_string(), "second".to_string()])
            .expect("two clauses word a refusal");
        assert_eq!(
            two, "2 validation errors detected. first; second",
            "case \"two clauses\": got {two:?}"
        );
        for (case, message) in [("one clause", &one), ("two clauses", &two)] {
            assert!(
                !message.contains("validation error detected:")
                    && !message.contains("validation errors detected:"),
                "case {case:?}: this form ends the count with a full stop, got {message:?}"
            );
        }
    }

    /// Every bounded member of the family's input shapes keeps its window: no two of them
    /// declare one member name with DIFFERENT bounds, which [`WINDOWS`] would drop as
    /// ambiguous.
    ///
    /// The check itself is [`windows::unlisted`], shared with the other form that states a
    /// window, so neither form holds its own copy of the walk over its shape list.
    #[test]
    fn every_bounded_member_of_the_family_keeps_its_window() {
        let shapes = shapes();
        let unlisted = windows::unlisted(&shapes, &WINDOWS);
        assert!(
            unlisted.is_empty(),
            "case \"an ambiguous member name\": every bounded member of the family's shapes \
             keeps its window, yet {unlisted:?} declare one name with different bounds"
        );
    }
}
