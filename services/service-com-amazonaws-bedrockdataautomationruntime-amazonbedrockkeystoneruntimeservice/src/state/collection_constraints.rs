// SPDX-License-Identifier: CC0-1.0

//! What this service states when a constraint is broken by one scalar ELEMENT of a list, or
//! one scalar VALUE — or KEY — of a map, that the request carried.
//!
//! THE RULE: such a violation is stated at the COLLECTION MEMBER — no element position and
//! no entry key, neither of which the member's own path has — with the whole constraint set
//! the ELEMENT (or VALUE, or KEY) shape declares, nested inside `Member must satisfy
//! constraint: [ … ]` for a list, `Map value must satisfy constraint: [ … ]` for a map's
//! values and `Map keys must satisfy constraint: [ … ]` for its keys. The set is the element
//! shape's, not only the constraint that happened to fail, because the clause
//! tells a caller what EVERY element of that member has to satisfy; so one request breaking
//! two constraints of one element, and two offending elements of one collection, are each
//! ONE validation error about one member.
//!
//! Nothing here words a sentence: the clause, the nested wrapper and every requirement
//! inside it are `service_common::validation_message`'s
//! ([`validation_message::collection_clause`] over
//! [`validation_message::element_set_requirement`] /
//! [`validation_message::map_value_set_requirement`], and
//! [`validation_message::map_key_requirements_clause`], over
//! [`validation_message::requirement`]), which is where every other service's grouped clause
//! is spelled too, and an expression is quoted by this service's one renderer of one
//! ([`crate::state::pattern_requirement`]). What this module decides is WHICH member a
//! violation is about and WHICH constraints that member's elements declare.
//!
//! WHERE THE SET COMES FROM: the member SCHEMAS this service is generated from
//! ([`validation_message::element_constraint_set`]), where codegen attaches a collection
//! member's element/value constraints. A violation carries only the constraints that
//! FAILED, so a set read off the violations would be missing the ones the value satisfied.
//! A map's KEY constraints are the one class no schema carries and no walk ahead of a
//! handler applies — that walk reads a key as a path segment rather than as a constrained
//! leaf — so they are declared here and applied by the operations that accept such a map
//! ([`encryption_context_key_refusal`]).
//!
//! Nothing here is keyed to an operation, to a value or to a key the request carried: a
//! collection is named by the member it is declared as, so the rule holds for every
//! collection of scalars this service declares, in any operation and at any depth.

use std::sync::LazyLock;

use ::aws_smithy_schema::Schema;
use ::service_common::{validation, validation_message};
use ::smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::{
    EncryptionConfiguration, GetDataAutomationStatusInput, InvokeDataAutomationAsyncInput,
    InvokeDataAutomationInput, ListTagsForResourceInput, TagResourceInput, UntagResourceInput,
};

/// Which side of a collection one violation is about, which is what decides the wrapper the
/// nested set is stated in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// One element of a list.
    Element,
    /// One value of a map entry.
    Value,
}

/// The shapes of this service whose own members a grouped clause is read against: every
/// operation input, and the structures those inputs nest that declare a collection of their
/// own (`EncryptionConfiguration`, which carries `kmsEncryptionContext`).
///
/// A member schema carries its own traits and not the members of the shape it targets, so a
/// nested collection is found through the structure that DECLARES it rather than through the
/// input that reaches it — which is why both are listed.
static DECLARING_SHAPES: &[&Schema] = &[
    &GetDataAutomationStatusInput::SCHEMA,
    &InvokeDataAutomationInput::SCHEMA,
    &InvokeDataAutomationAsyncInput::SCHEMA,
    &ListTagsForResourceInput::SCHEMA,
    &TagResourceInput::SCHEMA,
    &UntagResourceInput::SCHEMA,
    &EncryptionConfiguration::SCHEMA,
];

/// The clause `violation` earns when it is about one scalar element of a list or one scalar
/// value of a map, and `None` for every other violation — which keeps the clause the
/// violation was reported with.
///
/// `None` as well when the set this module read does not COVER the requirement the value
/// broke: a set that left that requirement out would tell a caller less than the refusal
/// knows, so the per-element clause stands instead. That is the fail-safe direction, and it
/// is what an element shape declaring a constraint class the read does not answer for would
/// take.
pub fn collection_set_clause(violation: &Violation) -> Option<String> {
    let (collection, side) = collection_of(&violation.path)?;
    let declared = validation_message::element_constraint_set(DECLARING_SHAPES, declared_as(collection))?;
    if !declared.iter().any(|kind| states(kind, &violation.kind)) {
        return None;
    }
    let requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    let requirement = match side {
        Side::Element => validation_message::element_set_requirement(&requirements),
        Side::Value => validation_message::map_value_set_requirement(&requirements),
    };
    Some(validation_message::collection_clause(
        collection,
        None,
        &requirement,
    ))
}

/// The collection member `path` names a scalar element or value of, and which of the two it
/// is; `None` for a path that names neither.
///
/// The spelling alone cannot decide it: the walk gives a scalar list element its 1-based
/// position followed by the step into the collection, and a scalar map value the KEY the
/// caller chose and nothing else (`aws_smithy_schema_server::constraints::path`), so a key
/// may be spelled exactly like a position — and may carry a `.` of its own. WHICH of the two
/// a member is, is a property of the MODEL, so that is what decides here
/// ([`validation_message::declares_map_member`]): the map reading is tried first, over every
/// prefix of the path, so a key that looks like an element step is still read as the key it
/// is.
fn collection_of(path: &str) -> Option<(&str, Side)> {
    for (end, _) in path.match_indices('.') {
        let prefix = &path[..end];
        if validation_message::declares_map_member(DECLARING_SHAPES, declared_as(prefix)) {
            return Some((prefix, Side::Value));
        }
    }
    validation::list_of_element(path).map(|list| (list, Side::Element))
}

/// The member name `path` ends at, which is the name the declaring shape holds it under — a
/// nested member is declared by its own name in the structure that carries it, not by the
/// traversal that reaches it.
fn declared_as(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Whether `declared` is the constraint class `broken` is a violation of — what tells a set
/// that covers the requirement the value broke from one that does not.
fn states(declared: &ViolationKind, broken: &ViolationKind) -> bool {
    std::mem::discriminant(declared) == std::mem::discriminant(broken)
}

/// One constraint of an element or value shape as the clause states it: the framework's own
/// requirement sentence, with an expression quoted the one way this service quotes one
/// ([`crate::state::pattern_requirement`]).
fn stated_requirement(declared: ViolationKind) -> String {
    match declared {
        ViolationKind::Pattern(expression) => crate::state::pattern_requirement(&expression),
        other => validation_message::requirement(other),
    }
}

/// The declared `EncryptionContextKey` length floor
/// (`smithy_query(query="shape",shape="EncryptionContextKey")`: `@length(min: 1, max: 2000)`).
///
/// The key side of a map is the one constraint class this service has to apply itself: the
/// schema codegen attaches a collection member's ELEMENT and VALUE constraints and captures
/// no key's, and the validating walk reads a key as a path segment rather than as a
/// constrained leaf — so a key outside its shape would otherwise reach a handler as if the
/// model said nothing about it.
const CONTEXT_KEY_MIN_LENGTH: i64 = 1;

/// The declared `EncryptionContextKey` length ceiling — see [`CONTEXT_KEY_MIN_LENGTH`].
const CONTEXT_KEY_MAX_LENGTH: i64 = 2000;

/// The declared `EncryptionContextKey` expression, verbatim
/// (`smithy_query(query="shape",shape="EncryptionContextKey")`) — see
/// [`CONTEXT_KEY_MIN_LENGTH`]. It admits exactly the values carrying at least one character
/// that is not whitespace.
const CONTEXT_KEY_PATTERN: &str = r"^.*\S.*$";

/// [`CONTEXT_KEY_PATTERN`] compiled once.
///
/// The engine is the same linear-time one the framework's boundary walk compiles a
/// `@pattern` with, so a match is bounded by the length of the value. Compilation is
/// fallible and its input is a compile-time constant, never request text, but a pattern that
/// failed to compile is dropped rather than unwrapped: a value is never refused because of a
/// model pattern nothing could evaluate, which is what the boundary walk does with one it
/// cannot compile.
static CONTEXT_KEY_REGEX: LazyLock<Option<::regex::Regex>> =
    LazyLock::new(|| ::regex::Regex::new(CONTEXT_KEY_PATTERN).ok());

/// The Smithy member names the encryption-context map is reached through
/// (`smithy_query` operation `InvokeDataAutomation` / `InvokeDataAutomationAsync`, whose
/// `encryptionConfiguration` targets `EncryptionConfiguration`, whose `kmsEncryptionContext`
/// targets `EncryptionContextMap`).
const CONTEXT_MEMBERS: [&str; 2] = ["encryptionConfiguration", "kmsEncryptionContext"];

/// Whether `key` satisfies every constraint the modelled `EncryptionContextKey` shape
/// declares: both `@length` bounds, counted in characters as a Smithy `@length` on a string
/// counts them, and the declared expression.
fn context_key_is_well_formed(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    (CONTEXT_KEY_MIN_LENGTH..=CONTEXT_KEY_MAX_LENGTH).contains(&length)
        && CONTEXT_KEY_REGEX
            .as_ref()
            .is_none_or(|compiled| compiled.is_match(key))
}

/// The refusal the KEYS of a submission's encryption context earn, or `None` when every one
/// of them satisfies the modelled key shape.
///
/// Stated at the MAP member, with the whole set a key has to satisfy and no entry key in it,
/// exactly as a constraint one of the map's VALUES broke is stated
/// ([`collection_set_clause`]) — one offending key, or several, is ONE validation error about
/// one member. Single-homed here because both operations that accept an encryption
/// configuration apply it identically, and because the clause has to read like the one the
/// walk states for the other side of the same member.
pub fn encryption_context_key_refusal(
    encryption_configuration: Option<&EncryptionConfiguration>,
) -> Option<String> {
    let context = encryption_configuration?.kms_encryption_context.as_ref()?;
    if context.keys().all(|key| context_key_is_well_formed(key)) {
        return None;
    }
    let requirements = [
        validation_message::requirement(ViolationKind::MaxLength(CONTEXT_KEY_MAX_LENGTH)),
        validation_message::requirement(ViolationKind::MinLength(CONTEXT_KEY_MIN_LENGTH)),
        crate::state::pattern_requirement(CONTEXT_KEY_PATTERN),
    ];
    let member = ::aws_smithy_schema_server::constraints::path::join(
        &CONTEXT_MEMBERS
            .map(::aws_smithy_schema_server::constraints::path::member),
    );
    let clause = validation_message::map_key_requirements_clause(&member, None, &requirements);
    Some(crate::state::validation_envelope(&[clause]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, as the validating walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    /// The whole set the modelled `TagKey` shape declares, as a clause nests it
    /// (`smithy_query(query="shape",shape="TagKey")`: `@length(min: 1, max: 128)` and the
    /// reserved-prefix pattern).
    fn tag_key_set() -> String {
        format!(
            "Member must satisfy constraint: [Member must have length less than or equal to \
             128, Member must have length greater than or equal to 1, {}]",
            crate::state::pattern_requirement(crate::state::TAG_KEY_PATTERN)
        )
    }

    /// The whole set the modelled `EncryptionContextValue` shape declares
    /// (`smithy_query(query="shape",shape="EncryptionContextValue")`: `@length(min: 1, max:
    /// 2000)` and `^.*\S.*$`), as a clause about a MAP's values nests it.
    fn encryption_context_value_set() -> String {
        format!(
            "Map value must satisfy constraint: [Member must have length less than or equal \
             to 2000, Member must have length greater than or equal to 1, {}]",
            crate::state::pattern_requirement(r"^.*\S.*$")
        )
    }

    /// RULE: a constraint one scalar ELEMENT of a list or one scalar VALUE of a map broke is
    /// stated at the collection member with that shape's WHOLE declared set, and a violation
    /// that is about neither keeps the clause it was reported with.
    ///
    /// The rows span a top-level list of constrained strings (`tagKeys`) at several
    /// positions and on both of its constraint classes, a map nested inside a structure
    /// (`encryptionConfiguration.kmsEncryptionContext`) with keys of several forms — a key
    /// spelled like an element step among them — a member inside a structure element
    /// (`tags.1.member.key`), a collection's own `@length`, and a plain member: the last
    /// three earn no grouped clause at all.
    #[test]
    fn a_collections_constraint_is_stated_at_the_collection_member() {
        let context = "encryptionConfiguration.kmsEncryptionContext";
        // (case, the violation, the clause it earns)
        let rows: [(&str, Violation, Option<String>); 9] = [
            (
                "a tag key past its element shape's length ceiling",
                violation("tagKeys.1.member", ViolationKind::MaxLength(128)),
                Some(format!(
                    "Value at 'tagKeys' failed to satisfy constraint: {}",
                    tag_key_set()
                )),
            ),
            (
                "another element of the same list earns the same clause",
                violation("tagKeys.7.member", ViolationKind::MinLength(1)),
                Some(format!(
                    "Value at 'tagKeys' failed to satisfy constraint: {}",
                    tag_key_set()
                )),
            ),
            (
                "a tag key outside its element shape's expression",
                violation(
                    "tagKeys.200.member",
                    ViolationKind::Pattern(crate::state::TAG_KEY_PATTERN.to_string()),
                ),
                Some(format!(
                    "Value at 'tagKeys' failed to satisfy constraint: {}",
                    tag_key_set()
                )),
            ),
            (
                "a map value outside its value shape's expression",
                violation(
                    &format!("{context}.purpose"),
                    ViolationKind::Pattern(r"^.*\S.*$".to_string()),
                ),
                Some(format!(
                    "Value at '{context}' failed to satisfy constraint: {}",
                    encryption_context_value_set()
                )),
            ),
            (
                "a map value under its value shape's length floor, at a key carrying a dot",
                violation(&format!("{context}.a.b"), ViolationKind::MinLength(1)),
                Some(format!(
                    "Value at '{context}' failed to satisfy constraint: {}",
                    encryption_context_value_set()
                )),
            ),
            (
                "a map value at a key spelled like an element step",
                violation(&format!("{context}.1.member"), ViolationKind::MaxLength(2000)),
                Some(format!(
                    "Value at '{context}' failed to satisfy constraint: {}",
                    encryption_context_value_set()
                )),
            ),
            (
                "a member inside a structure element keeps its own clause",
                violation("tags.1.member.key", ViolationKind::MaxLength(128)),
                None,
            ),
            (
                "a collection's own length keeps its own clause",
                violation("tagKeys", ViolationKind::MaxLength(200)),
                None,
            ),
            (
                "a plain member keeps its own clause",
                violation("resourceARN", ViolationKind::MaxLength(1011)),
                None,
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = collection_set_clause(&reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One encryption configuration carrying `context` as its encryption context.
    fn configured(context: &[(&str, &str)]) -> EncryptionConfiguration {
        EncryptionConfiguration {
            kms_key_id: "1234abcd-12ab-34cd-56ef-1234567890ab".to_string(),
            kms_encryption_context: Some(
                context
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            ),
        }
    }

    /// One row of the key table: what makes the context interesting, the entries it holds,
    /// and the refusal those keys earn.
    type KeyRow<'case> = (
        &'case str,
        Vec<(&'case str, &'case str)>,
        Option<String>,
    );

    /// RULE: a KEY outside the modelled key shape is refused at the MAP member, with the
    /// whole set a key has to satisfy and nothing of the key itself, and a map whose every
    /// key satisfies that shape is not refused at all.
    ///
    /// The rows span every constraint class the key shape declares (its length floor, its
    /// ceiling, the expression), keys of several forms on each side of it, how many keys
    /// offend, and the two ways a request carries no context at all.
    #[test]
    fn a_constraint_one_map_key_broke_is_stated_at_the_map_member() {
        let refused = Some(format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: Map keys \
             must satisfy constraint: [Member must have length less than or equal to {}, Member \
             must have length greater than or equal to {}, {}]",
            "encryptionConfiguration.kmsEncryptionContext",
            CONTEXT_KEY_MAX_LENGTH,
            CONTEXT_KEY_MIN_LENGTH,
            crate::state::pattern_requirement(CONTEXT_KEY_PATTERN),
        ));
        let too_long = "k".repeat(usize::try_from(CONTEXT_KEY_MAX_LENGTH).unwrap_or_default() + 1);
        let at_ceiling = "k".repeat(usize::try_from(CONTEXT_KEY_MAX_LENGTH).unwrap_or_default());
        // (case, the context the configuration carries, the refusal it earns)
        let rows: [KeyRow<'_>; 9] = [
            ("a key of ordinary text", vec![("purpose", "audit")], None),
            (
                "a key at the declared length ceiling",
                vec![(at_ceiling.as_str(), "audit")],
                None,
            ),
            (
                "a key carrying whitespace beside other characters",
                vec![("cost center", "audit")],
                None,
            ),
            (
                "an empty key, under the declared floor",
                vec![("", "audit")],
                refused.clone(),
            ),
            (
                "a whitespace-only key, outside the declared expression",
                vec![(" ", "audit")],
                refused.clone(),
            ),
            (
                "a tab-only key, outside the declared expression",
                vec![("\t", "audit")],
                refused.clone(),
            ),
            (
                "a key one character past the declared ceiling",
                vec![(too_long.as_str(), "audit")],
                refused.clone(),
            ),
            (
                "one well-formed key and one offending key",
                vec![("purpose", "audit"), ("  ", "audit")],
                refused.clone(),
            ),
            (
                "two offending keys earn one validation error",
                vec![(" ", "audit"), ("", "audit")],
                refused,
            ),
        ];
        for (case, context, expected) in rows {
            let configuration = configured(&context);
            let actual = encryption_context_key_refusal(Some(&configuration));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // A submission carrying no encryption configuration, and one carrying a
        // configuration with no context, have no key to refuse.
        let without_context = EncryptionConfiguration {
            kms_key_id: "1234abcd-12ab-34cd-56ef-1234567890ab".to_string(),
            kms_encryption_context: None,
        };
        for (case, configuration) in [
            ("no encryption configuration at all", None),
            (
                "an encryption configuration with no context",
                Some(&without_context),
            ),
        ] {
            let actual = encryption_context_key_refusal(configuration);
            assert_eq!(
                actual, None,
                "case {case:?}: there is no key to refuse, got {actual:?}"
            );
        }
    }
}
