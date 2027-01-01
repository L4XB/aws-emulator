// SPDX-License-Identifier: CC0-1.0

//! How this service states the framework's boundary refusal of a request whose values
//! break the constraints its model declares.
//!
//! The framework hands a service that refusal STRUCTURALLY — one
//! [`Violation`] per constraint the request broke — and lets the service choose the words,
//! because no model records them. Timestream for InfluxDB answers such a request
//! `400 ValidationException` (every operation that takes input declares it,
//! `smithy_query(query="operation", operation="CreateDbInstance")`) with a message built
//! from several parts, and every one of them differs from what the framework renders by
//! default:
//!
//! 1. the ENVELOPE is `<N> validation error(s) detected: `, where the parenthesised `(s)`
//!    is fixed text this service emits whatever `N` is — the framework instead inflects the
//!    word itself (`1 validation error detected`, `2 validation errors detected`);
//! 2. a `@pattern` requirement quotes the expression WITHOUT the anchors a whole-value
//!    pattern is written with ([`::service_common::validation::unanchored`]). The check
//!    itself still uses the model's pattern as written: only the rendering drops them;
//! 3. a clause names the member and the requirement and states NO value — neither the
//!    value the request submitted nor the `null` the framework writes for a member that was
//!    absent. `Value at '<member path>' failed to satisfy constraint: <requirement>` is the
//!    whole clause, for every constraint class and every member shape BUT one;
//! 4. that one is a value outside an ENUMERATED type's value set, which is stated by NAMING
//!    the member instead of quoting its path behind the constraint marker
//!    ([`::service_common::validation_message::member_named_clause`]), with the admissible
//!    values listed in the order the layer in front of this service walks the table it
//!    holds them in ([`::service_common::validation_message::in_tabled_enum_order`]) rather
//!    than in the order the model declares them;
//! 5. two clauses of one message are JOINED by a bare comma with no space after it
//!    ([`CLAUSE_SEPARATOR`]), where the framework separates them with `; `.
//!
//! One finding of that walk is not stated in the envelope at all: a `tags` entry outside
//! the bounds the modelled `RequestTagMap` declares is a refusal of that PARAMETER, named
//! by the layer that checks it ([`crate::scaffolded::INVALID_PARAMETER_VALUE_CODE`]) over
//! one fixed sentence, so it is answered ahead of the envelope and in the same words the
//! handler-side check of the same map states ([`crate::state::check_request_tags`], which
//! is where the KEYS are checked, the boundary walk covering only the values).
//!
//! And one is not stated in that envelope either, because the layer that reports it is not
//! the member walk: a constraint broken by one of a LIST member's ELEMENTS. That one is
//! answered ahead of the envelope too ([`element_refusal`]), stated at the COLLECTION
//! member — no element position and no `member` step in the path — with the element shape's
//! WHOLE declared constraint set aggregated inside one bracketed requirement, and counted in
//! the framework's own inflected envelope (`1 validation error detected`) rather than in the
//! parenthesised one above. The set is read off the MODEL, because a refusal carries only
//! the constraint that FAILED: a request breaking two of an element's constraints, or
//! carrying two offending elements, is ONE validation error about one member. A constraint
//! broken by the collection ITSELF (its `@length`) is a constraint on the MEMBER and stays
//! in the envelope with its own clause and its own path. A request that breaks a scalar
//! member's constraint as well is answered as that element refusal alone, the same way a
//! refused tag entry is: the count a caller reads is the count the layer that answered
//! found, not the whole walk's.
//!
//! Nothing else is reworded: the member path and the requirement sentences are the
//! framework's and
//! [`::service_common::validation_message`]'s, so this service cannot drift from the rest
//! of the tree on any of them. The clause's own value half is dropped through that module's
//! [`::service_common::validation_message::valueless_clause`], the one spelling of that
//! drop in the tree.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::{Refusal, Refused};

use crate::scaffolded::{INVALID_PARAMETER_VALUE_CODE, INVALID_TAG_VALUE_MESSAGE};

/// The error code this service answers a constraint refusal with: the `ValidationException`
/// every operation that takes input declares (HTTP 400). Supplied with the message, so a
/// client branches on the code that matches the words it is shown.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The path segment that separates the `tags` member from the key of one entry of it: what
/// the validating walk reports a finding about a map ENTRY at, which for this service's
/// `RequestTagMap` is the entry's own key (`tags.<key>`).
///
/// Every operation of this service carries its tag map at the member `tags`, so a finding
/// at a path opening this way is a finding about one tag rather than about the map itself —
/// the map's own `@length` is reported at the bare member name and stays in the envelope.
const TAG_ENTRY_PATH_PREFIX: &str = "tags.";

/// The fixed text of the envelope, after the count: the literal parenthesised `(s)` is part
/// of it and is emitted for one violation as well as for many.
const ENVELOPE_SUFFIX: &str = " validation error(s) detected: ";

/// What separates two clauses of one message: a bare comma, with no space after it —
/// fixed text of this service's envelope, emitted between every pair of clauses.
const CLAUSE_SEPARATOR: &str = ",";

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording.
///
/// This is the whole [`::smithy_server_runtime::Service::override_refusal`] body for this
/// service. `None` for anything that is not a constraint refusal — an unauthenticated
/// caller keeps the framework's 403 code and wording — and `None` for a refusal carrying no
/// violation to state.
#[must_use]
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // A finding about one TAG is a refusal of that parameter rather than a clause of the
    // constraint envelope, so it is answered first and on its own: a request whose tags the
    // model does not admit is told about its tags whatever else it carried.
    if violations.iter().any(states_a_tag_entry) {
        return Some(Refused {
            code: INVALID_PARAMETER_VALUE_CODE.to_owned(),
            message: INVALID_TAG_VALUE_MESSAGE.to_owned(),
        });
    }
    // A finding about one ELEMENT of a list is reported by another layer than the member
    // walk, in its own envelope and at the collection member, so it too is answered first
    // and on its own.
    if let Some(refused) = element_refusal(violations) {
        return Some(refused);
    }
    let clauses: Vec<String> = violations
        .iter()
        // Bounded by the same ceiling the framework's own walk collects violations under,
        // so the length of the message is a constant of this crate rather than something
        // one request chooses.
        .take(::service_common::validation::MAX_VIOLATIONS)
        .map(requoted)
        .map(|violation| clause(&violation))
        .collect();
    if clauses.is_empty() {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: format!(
            "{}{ENVELOPE_SUFFIX}{}",
            clauses.len(),
            clauses.join(CLAUSE_SEPARATOR)
        ),
    })
}

/// Whether `violation` is a finding about one ENTRY of a request's tag map rather than
/// about any other member — see [`TAG_ENTRY_PATH_PREFIX`].
fn states_a_tag_entry(violation: &Violation) -> bool {
    violation.path.starts_with(TAG_ENTRY_PATH_PREFIX)
}

/// Every INPUT shape of this service, as the generated schema statics.
///
/// ALL of them, not the ones one refusal happened to be about: a collection member's
/// element constraint set is a property of an input shape, and a refusal does not say which
/// operation it came from, so leaving an operation out would state its collection clauses
/// with only the constraint that failed. Regenerate with
/// `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`, which names exactly these statics;
/// [`tests::every_constrained_list_member_resolves_its_element_set`] fails when a list
/// member of this model resolves no set through them, so an input left out is loud rather
/// than silent.
const INPUT_SCHEMAS: &[&Schema] = {
    use crate::ops::types as t;
    &[
        t::CREATE_DB_BACKUP_INPUT_SCHEMA,
        t::CREATE_DB_CLUSTER_INPUT_SCHEMA,
        t::CREATE_DB_INSTANCE_INPUT_SCHEMA,
        t::CREATE_DB_PARAMETER_GROUP_INPUT_SCHEMA,
        t::DELETE_DB_BACKUP_INPUT_SCHEMA,
        t::DELETE_DB_CLUSTER_INPUT_SCHEMA,
        t::DELETE_DB_INSTANCE_INPUT_SCHEMA,
        t::GET_DB_BACKUP_INPUT_SCHEMA,
        t::GET_DB_CLUSTER_INPUT_SCHEMA,
        t::GET_DB_INSTANCE_INPUT_SCHEMA,
        t::GET_DB_PARAMETER_GROUP_INPUT_SCHEMA,
        t::LIST_DB_BACKUPS_INPUT_SCHEMA,
        t::LIST_DB_CLUSTERS_INPUT_SCHEMA,
        t::LIST_DB_INSTANCES_FOR_CLUSTER_INPUT_SCHEMA,
        t::LIST_DB_INSTANCES_INPUT_SCHEMA,
        t::LIST_DB_PARAMETER_GROUPS_INPUT_SCHEMA,
        t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        t::REBOOT_DB_CLUSTER_INPUT_SCHEMA,
        t::REBOOT_DB_INSTANCE_INPUT_SCHEMA,
        t::RESTORE_FROM_DB_BACKUP_INPUT_SCHEMA,
        t::TAG_RESOURCE_INPUT_SCHEMA,
        t::UNTAG_RESOURCE_INPUT_SCHEMA,
        t::UPDATE_DB_CLUSTER_INPUT_SCHEMA,
        t::UPDATE_DB_INSTANCE_INPUT_SCHEMA,
    ]
};

/// The refusal the findings about a LIST member's ELEMENTS earn, or `None` when `violations`
/// carries none this service can state that way.
///
/// The grouping, the clause and the envelope are the tree's
/// ([`::service_common::validation_message::aws_validation_refusal_over_elements_quoting`]):
/// the clause is stated at the collection member with the element shape's whole set read off
/// the schemas handed over, nothing of the submitted value is quoted — a collection has no
/// scalar rendering, which is the same half the collection's own `@length` clause drops —
/// and the `@pattern` inside the set is quoted the way this service quotes every other one.
/// A member whose element set the model does not declare is left to the member walk, so a
/// clause can never state a set not known to be true of the request.
fn element_refusal(violations: &[Violation]) -> Option<Refused> {
    let elements: Vec<Violation> = violations
        .iter()
        .filter(|violation| states_a_list_element(violation, INPUT_SCHEMAS))
        .cloned()
        .collect();
    if elements.is_empty() {
        return None;
    }
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting(
        &Refusal::Invalid(elements),
        INPUT_SCHEMAS,
        ::service_common::validation::unanchored,
        |_| None,
    )
}

/// Whether `violation` is a finding about one scalar ELEMENT of a LIST member this model
/// declares an element constraint set for.
///
/// Both halves are read off the MODEL rather than off the path: the validating walk spells a
/// map entry's key exactly where a list element's position goes
/// ([`::service_common::validation_message::declares_map_member`]), and the set a grouped
/// clause aggregates is the element shape's declared one
/// ([`::service_common::validation_message::element_constraint_set`]).
fn states_a_list_element(violation: &Violation, schemas: &[&'static Schema]) -> bool {
    ::service_common::validation::list_of_element(&violation.path).is_some_and(|collection| {
        !::service_common::validation_message::declares_map_member(schemas, collection)
            && ::service_common::validation_message::element_constraint_set(schemas, collection)
                .is_some()
    })
}

/// One violation as this service states it.
///
/// A value outside an enumerated type's value set is stated by NAMING the member, which
/// leaves no place for the constraint marker or for the value the caller sent — over the
/// set in the order this service's front door walks the table it holds those values in.
/// Both are the tree's own readings of those two facts, so neither the clause form nor the
/// order is spelled here. Every other class keeps the clause that quotes the member's path
/// behind the marker, with its value half dropped.
fn clause(violation: &Violation) -> String {
    if matches!(violation.kind, ViolationKind::EnumValue(_)) {
        let listed = ::service_common::validation_message::in_tabled_enum_order(violation);
        return ::service_common::validation_message::member_named_clause(
            &listed.path,
            &::service_common::validation_message::requirement(listed.kind),
        );
    }
    ::service_common::validation_message::valueless_clause(violation)
        .unwrap_or_else(|| violation.message())
}

/// `violation` with its `@pattern` requirement requoted the way this service quotes one:
/// the expression without the anchors the model writes it with. Every other class is
/// handed back untouched, so the requirement sentence stays the framework's.
fn requoted(violation: &Violation) -> Violation {
    match &violation.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(::service_common::validation::unanchored(pattern)),
            ..violation.clone()
        },
        _ => violation.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, carrying the value a request submitted.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// RULE: the envelope counts the clauses and always carries the literal `(s)`.
    #[test]
    fn the_envelope_states_the_clause_count_and_the_fixed_parenthesised_plural() {
        for (case, violations, expected_prefix) in [
            (
                "one violation",
                vec![violation("port", ViolationKind::MinValue("1024".to_owned()), Some("1"))],
                "1 validation error(s) detected: ",
            ),
            (
                "two violations",
                vec![
                    violation("port", ViolationKind::MinValue("1024".to_owned()), Some("1")),
                    violation("name", ViolationKind::MinLength(3), Some("ab")),
                ],
                "2 validation error(s) detected: ",
            ),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled code, got {:?}",
                refused.code
            );
            assert!(
                refused.message.starts_with(expected_prefix),
                "case {case:?}: expected the envelope {expected_prefix:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a clause names the member and the requirement and states no value, and a
    /// `@pattern` requirement is quoted without the model's anchors.
    #[test]
    fn a_clause_states_no_value_and_quotes_a_pattern_unanchored() {
        for (case, broken, expected) in [
            (
                "a @pattern violation",
                violation(
                    "password",
                    ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                    Some("bad-pass!1"),
                ),
                "1 validation error(s) detected: Value at 'password' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+",
            ),
            (
                "a @range minimum violation",
                violation(
                    "allocatedStorage",
                    ViolationKind::MinValue("20".to_owned()),
                    Some("10"),
                ),
                "1 validation error(s) detected: Value at 'allocatedStorage' failed to satisfy \
                 constraint: Member must have value greater than or equal to 20",
            ),
            (
                "an absent required member",
                violation("name", ViolationKind::MissingRequiredMember, None),
                "1 validation error(s) detected: Value at 'name' failed to satisfy constraint: \
                 Member must not be null",
            ),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(vec![broken]))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: two clauses of one message are joined by [`CLAUSE_SEPARATOR`] — a bare comma,
    /// with no space after it — so a client splitting the sentence to enumerate the
    /// failing members reads the same clauses AWS states.
    ///
    /// The rows span what the rule generalises over: how MANY clauses the message carries
    /// (one, which is joined to nothing, and more than one), since the joiner is the only
    /// text between them.
    #[test]
    fn clauses_of_one_message_are_joined_by_a_bare_comma() {
        let broken = |path: &str| violation(path, ViolationKind::MinLength(1), Some(""));
        let clause = |path: &str| {
            format!("Value at '{path}' failed to satisfy constraint: Member must have length greater than or equal to 1")
        };
        for (case, paths) in [
            ("one clause", vec!["resourceArn"]),
            ("two clauses", vec!["resourceArn", "name"]),
            ("three clauses", vec!["resourceArn", "name", "identifier"]),
        ] {
            let violations = paths.iter().map(|path| broken(path)).collect();
            let refused = constraint_refusal(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            let expected = format!(
                "{} validation error(s) detected: {}",
                paths.len(),
                paths
                    .iter()
                    .map(|path| clause(path))
                    .collect::<Vec<String>>()
                    .join(",")
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a value outside an enumerated type's value set is stated by NAMING the member
    /// — with no constraint marker and no quoted path — over the type's values in the order
    /// the layer in front of this service walks the table it holds them in, rather than in
    /// the order the model declares them.
    ///
    /// The rows span what the rule generalises over: WHICH enumerated type the member
    /// targets (three of this model's, at different value counts), so the order is a fact
    /// about the set and not about one member, and the member NAME, which is taken from the
    /// path the walk reports. Every value set is the model's own
    /// (`smithy_query(query="shape", shape="ResourceDeploymentType,NetworkType,DbStorageType")`).
    #[test]
    fn an_enum_value_set_names_the_member_and_is_listed_in_the_services_own_order() {
        for (case, member, declared, expected) in [
            (
                "ResourceDeploymentType, as RestoreFromDbBackup declares it",
                "deploymentType",
                vec!["SINGLE_AZ", "WITH_MULTIAZ_STANDBY", "MULTI_NODE_READ_REPLICAS"],
                "1 validation error(s) detected: Member deploymentType must satisfy enum \
                 value set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]",
            ),
            (
                "NetworkType, a two-value set",
                "networkType",
                vec!["IPV4", "DUAL"],
                "1 validation error(s) detected: Member networkType must satisfy enum value \
                 set: [IPV4, DUAL]",
            ),
            (
                "DbStorageType, a three-value set of one prefix",
                "dbStorageType",
                vec![
                    "InfluxIOIncludedT1",
                    "InfluxIOIncludedT2",
                    "InfluxIOIncludedT3",
                ],
                "1 validation error(s) detected: Member dbStorageType must satisfy enum \
                 value set: [InfluxIOIncludedT3, InfluxIOIncludedT2, InfluxIOIncludedT1]",
            ),
        ] {
            let kind = ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_owned()).collect(),
            );
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation(
                member,
                kind,
                Some("NOT_A_MEMBER"),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
            assert!(
                !refused.message.contains("failed to satisfy constraint"),
                "case {case:?}: an enum clause carries no constraint marker, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a finding about one ENTRY of a request's tag map is refused as that PARAMETER,
    /// under the parameter-value class and the one fixed sentence, rather than as a clause
    /// of the constraint envelope — and a finding about the tag MAP itself stays in the
    /// envelope, the map's own `@length` being a constraint on the member and not on a tag.
    #[test]
    fn a_refused_tag_entry_is_stated_as_the_parameter_it_is() {
        for (case, path) in [
            ("a tag whose value is too long", "tags.env"),
            ("a tag whose key carries a dot", "tags.cost.centre"),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation(
                path,
                ViolationKind::MaxLength(256),
                Some("x"),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.code, INVALID_PARAMETER_VALUE_CODE,
                "case {case:?}: expected the parameter-value class, got {:?}",
                refused.code
            );
            assert_eq!(
                refused.message, INVALID_TAG_VALUE_MESSAGE,
                "case {case:?}: expected the fixed sentence, got {:?}",
                refused.message
            );
        }

        let case = "the tag map's own @length minimum";
        let refused = constraint_refusal(&Refusal::Invalid(vec![violation(
            "tags",
            ViolationKind::MinLength(1),
            Some(""),
        )]))
        .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
        assert_eq!(
            refused.code, VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled code, got {:?}",
            refused.code
        );
        assert_eq!(
            refused.message,
            "1 validation error(s) detected: Value at 'tags' failed to satisfy constraint: \
             Member must have length greater than or equal to 1",
            "case {case:?}: got {:?}",
            refused.message
        );
    }

    /// RULE: a constraint one of a LIST member's ELEMENTS broke is stated at the COLLECTION
    /// member — no element position and no `member` step — with the element shape's WHOLE
    /// declared set aggregated inside one bracketed requirement (the `@length` maximum, then
    /// its minimum, then the `@pattern`), no submitted value, and the count word inflected
    /// rather than parenthesised.
    ///
    /// The rows span what the rule generalises over: WHICH collection member the elements
    /// belong to, across three operations, and which constraints its element shape declares
    /// — a set of three (`DbInstanceIdList`'s member, both `@length` bounds and a
    /// `@pattern`), one whose `@length` declares no minimum (`VpcSubnetIdList`'s member, so
    /// the clause states the smallest length a Smithy `@length` can bound) and one with no
    /// `@pattern` at all (`TagKeys`'s member). Every set is the model's own
    /// (`smithy_query(query="shape",
    /// shape="DbInstanceIdList,VpcSubnetIdList,TagKeys")`), and which constraint the
    /// request happened to break is varied too, because the clause states the whole set
    /// either way.
    #[test]
    fn an_element_of_a_list_is_stated_at_the_collection_member_over_its_whole_set() {
        for (case, path, kind, expected) in [
            (
                "the @pattern of instanceIds' element shape, as RebootDbCluster declares it",
                "instanceIds.1.member",
                ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                "1 validation error detected: Value at 'instanceIds' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 64, Member must have length greater than or equal to 3, \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9]+]",
            ),
            (
                "the @length minimum of the same element shape, which states the same set",
                "instanceIds.2.member",
                ViolationKind::MinLength(3),
                "1 validation error detected: Value at 'instanceIds' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 64, Member must have length greater than or equal to 3, \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9]+]",
            ),
            (
                "an element shape whose @length declares no minimum (vpcSubnetIds)",
                "vpcSubnetIds.1.member",
                ViolationKind::Pattern("^subnet-[a-z0-9]+$".to_owned()),
                "1 validation error detected: Value at 'vpcSubnetIds' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 64, Member must have length greater than or equal to 0, \
                 Member must satisfy regular expression pattern: subnet-[a-z0-9]+]",
            ),
            (
                "an element shape declaring no @pattern at all (tagKeys)",
                "tagKeys.3.member",
                ViolationKind::MaxLength(128),
                "1 validation error detected: Value at 'tagKeys' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 128, Member must have length greater than or equal to 1]",
            ),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation(
                path,
                kind,
                Some("bad-element"),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled code, got {:?}",
                refused.code
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
            assert!(
                !refused.message.contains(".member") && !refused.message.contains("bad-element"),
                "case {case:?}: a grouped clause states neither an element path nor a \
                 submitted value, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: two offending elements of one collection, and two constraints of one element,
    /// are ONE validation error about one member — the clause names the member and its
    /// whole set, so there is nothing to state twice.
    #[test]
    fn two_offending_elements_of_one_collection_are_one_clause() {
        for (case, violations) in [
            (
                "two elements of one list",
                vec![
                    violation(
                        "instanceIds.1.member",
                        ViolationKind::MinLength(3),
                        Some("ab"),
                    ),
                    violation(
                        "instanceIds.3.member",
                        ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                        Some("not-an-id"),
                    ),
                ],
            ),
            (
                "two constraints of one element",
                vec![
                    violation(
                        "instanceIds.1.member",
                        ViolationKind::MinLength(3),
                        Some("a-"),
                    ),
                    violation(
                        "instanceIds.1.member",
                        ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                        Some("a-"),
                    ),
                ],
            ),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.message,
                "1 validation error detected: Value at 'instanceIds' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 64, Member must have length greater than or equal to 3, \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9]+]",
                "case {case:?}: got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a request that breaks BOTH a scalar member's constraint and a list element's is
    /// answered as the element refusal — the layer that reports an element finding answers
    /// ahead of the member envelope, exactly as a refused tag entry does — so the clause the
    /// caller reads names the collection member and its whole set, and carries neither the
    /// other member's clause nor the parenthesised envelope.
    #[test]
    fn a_request_breaking_a_member_and_an_element_is_answered_as_the_element_refusal() {
        for (case, other) in [
            (
                "an absent required member beside a refused element",
                violation("dbClusterId", ViolationKind::MissingRequiredMember, None),
            ),
            (
                "a scalar @pattern beside a refused element",
                violation(
                    "dbClusterId",
                    ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                    Some("not-an-id"),
                ),
            ),
        ] {
            let refused = constraint_refusal(&Refusal::Invalid(vec![
                other,
                violation(
                    "instanceIds.1.member",
                    ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                    Some("not-an-id"),
                ),
            ]))
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.message,
                "1 validation error detected: Value at 'instanceIds' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less \
                 than or equal to 64, Member must have length greater than or equal to 3, \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9]+]",
                "case {case:?}: got {:?}",
                refused.message
            );
            assert!(
                !refused.message.contains("dbClusterId"),
                "case {case:?}: the element refusal states the collection member alone, got \
                 {:?}",
                refused.message
            );
        }
    }

    /// RULE: a constraint the COLLECTION itself broke is a constraint on the member, so it
    /// keeps its own clause, its own path and this service's parenthesised envelope — the
    /// grouping above is about a collection's ELEMENTS and about nothing else.
    #[test]
    fn a_collections_own_length_stays_in_the_services_own_envelope() {
        for (case, path, kind, expected) in [
            (
                "the @length maximum of a list member",
                "vpcSubnetIds",
                ViolationKind::MaxLength(6),
                "1 validation error(s) detected: Value at 'vpcSubnetIds' failed to satisfy \
                 constraint: Member must have length less than or equal to 6",
            ),
            (
                "the @length minimum of a list member",
                "vpcSecurityGroupIds",
                ViolationKind::MinLength(1),
                "1 validation error(s) detected: Value at 'vpcSecurityGroupIds' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
            ),
        ] {
            let refused =
                constraint_refusal(&Refusal::Invalid(vec![violation(path, kind, Some("7 items"))]))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a constraint refusal must be stated")
                    });
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// GUARD on [`INPUT_SCHEMAS`]: every list member an operation INPUT of this model
    /// declares whose ELEMENT shape carries a constraint of its own resolves an element set
    /// through those schemas — unless two inputs declare that member name with DIFFERENT
    /// element shapes, where no one set is true of every request carrying it and the clause
    /// keeps the requirement the walk reported for the operation that was called.
    ///
    /// The members come from the MODEL rather than from a second hand-written list, so an
    /// operation input left out of [`INPUT_SCHEMAS`] fails here instead of silently falling
    /// back to the one constraint a request happened to break — the very defect the grouping
    /// above removes.
    #[test]
    fn every_constrained_list_member_resolves_its_element_set() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let inputs: Vec<&str> = shapes
            .values()
            .filter(|shape| shape["type"] == "operation")
            .filter_map(|operation| operation["input"]["target"].as_str())
            .collect();

        // The member path a clause is stated at -> the element shapes the inputs declaring
        // that member name carry.
        let mut constrained: ::std::collections::BTreeMap<
            String,
            ::std::collections::BTreeSet<String>,
        > = ::std::collections::BTreeMap::new();
        for input in inputs {
            let Some(members) = shapes.get(input).and_then(|shape| shape["members"].as_object())
            else {
                continue;
            };
            for (name, member) in members {
                let Some(list) = shapes.get(member["target"].as_str().unwrap_or_default()) else {
                    continue;
                };
                if list["type"] != "list" {
                    continue;
                }
                let element = list["member"]["target"].as_str().unwrap_or_default();
                if shapes.get(element).is_some_and(declares_a_constraint) {
                    constrained
                        .entry(::aws_smithy_schema_server::constraints::path::member(name))
                        .or_default()
                        .insert(element.to_string());
                }
            }
        }
        assert!(
            constrained.len() >= 3,
            "expected the model's lists of constrained elements, got {constrained:?}"
        );
        for (member, elements) in constrained {
            let resolved = ::service_common::validation_message::element_constraint_set(
                INPUT_SCHEMAS,
                &member,
            );
            if elements.len() == 1 {
                assert!(
                    resolved.is_some(),
                    "case {member:?}: expected its element constraint set to resolve — add the \
                     operation input declaring it to INPUT_SCHEMAS"
                );
                continue;
            }
            assert!(
                resolved.is_none(),
                "case {member:?}: two inputs declare it with the element shapes {elements:?}, so \
                 no one set is true of every request carrying it, got {resolved:?}"
            );
        }
    }

    /// Whether `shape` is one a request's element value is checked against: an enumerated
    /// type, whose admissible values are the constraint, or a shape carrying a constraint
    /// trait of its own.
    fn declares_a_constraint(shape: &::serde_json::Value) -> bool {
        if shape["type"] == "enum" {
            return true;
        }
        let Some(traits) = shape["traits"].as_object() else {
            return false;
        };
        [
            "smithy.api#length",
            "smithy.api#pattern",
            "smithy.api#range",
            "smithy.api#enum",
        ]
        .iter()
        .any(|id| traits.contains_key(*id))
    }

    /// This service's own Smithy model, as the shape map a member's target is read from.
    /// Read at test time rather than embedded: no non-test build needs the JSON.
    fn model() -> ::serde_json::Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "smithy-model/com-amazonaws-timestreaminfluxdb-amazontimestreaminfluxdb.json",
        );
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        ::serde_json::from_str(&text).expect("a Smithy JSON AST model")
    }

    /// RULE: a refusal that is not about the request's values keeps the framework's wording.
    #[test]
    fn an_unauthenticated_caller_is_not_reworded() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording"
        );
    }
}
