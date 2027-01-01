// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints of this service's MAP members, and how a request outside them
//! is refused.
//!
//! # The rule
//!
//! Every constraint the model declares for a request member is a rule about the REQUEST: a
//! value outside it is refused before anything this account holds is resolved, in the
//! framework's validation envelope, naming the member path and the requirement. For the
//! ENTRIES of a map that means two things, and both are stated at the MAP MEMBER rather than
//! at an entry — a key is a value the CALLER chose, not a member the model declares, so no
//! path below the map names one:
//!
//! * a constraint one of the map's VALUES broke is stated at the member with the value
//!   shape's WHOLE declared set ([`map_value_clause`]);
//! * a constraint one of its KEYS broke is stated at the member with the key shape's whole
//!   declared set ([`map_key_clause`]).
//!
//! # Which maps the boundary judges the VALUES of
//!
//! The first of those is stated for `context`, whose values the model constrains and whose
//! constraint this service is recorded stating as a boundary clause. The FILTER-VALUE map is
//! not judged there at all — on any operation that takes one, and inside a promotion: every
//! `filterValues` member carries `skip_validation` ([`crate::ops::types`]), because this
//! service refuses an entry whose value is past the filter-value shape's `@length` with a
//! sentence of its own naming the KEY that value arrived under
//! ([`filter_value_length_refusal`]) rather than with a clause about the member. WHERE that
//! sentence is stated is where the map is read: the request's OWN map is a fact about the
//! request, so it is measured ahead of everything the request names, while a promotion's map is
//! measured where that promotion's filter is bound — behind the resource resolution that
//! answers such a request first. What the model says about the map ITSELF is applied to every
//! one of them in the operation that takes it, ahead of anything it resolves: its KEYS against
//! the key shape ([`map_key_clause`]) and its ENTRY COUNT against the map shape
//! ([`filter_values_count_clause`]).
//!
//! # Why either is stated here
//!
//! The centralized constraint walk at the request boundary reports a map VALUE's violation at
//! the entry's KEY and with the one requirement that value broke, and it never measures a KEY
//! at all: it captures the key as a path segment and returns before any leaf check (the walk's
//! own comment in `vendor/smithy-schema-server/src/constraints.rs` says as much). So the
//! clause is restated for the value half — in the refusal seam, through the shared renderer
//! this crate states every clause through — and the key half is measured HERE, by each
//! operation that accepts the map, before anything is resolved.
//!
//! Nothing about constraint checking is re-implemented: a key's `@pattern` is decided by this
//! tree's ONE evaluation of a modelled expression
//! (`service_common::unapplied_patterns::modelled_pattern_admits`, which compiles the model's
//! own text with the engine the boundary validates with), its `@length` is counted in
//! characters the way a `@length` on a string shape counts, and every sentence a clause states
//! is the shared renderer's.

use std::collections::HashMap;

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ViolationKind;

/// The member path a clause about the request's inference context names.
pub const CONTEXT_PATH: &str = "context";

/// The member path a clause about the values bound to a filter's placeholders names.
pub const FILTER_VALUES_PATH: &str = "filterValues";

/// The shapes a violation path of this service can name a member of: every operation input
/// the request boundary validates against, and the structure its `promotions` list holds,
/// whose own members a violation path names below that list.
///
/// A member schema carries its member's name and type rather than its target shape's members,
/// so a shape reached BELOW an input's own members is named here for the same reason
/// `service_common::validation_message`'s declaring shapes are. One member name means one
/// shape across these — `context` is the context map in both inputs that take it, and
/// `filterValues` the same map in all four — so which shape a path came from cannot change
/// what is read off it.
pub const REFUSABLE_SHAPES: &[&Schema] = &[
    &crate::ops::types::GetRecommendationsInput::SCHEMA,
    &crate::ops::types::GetPersonalizedRankingInput::SCHEMA,
    &crate::ops::types::GetActionRecommendationsInput::SCHEMA,
    &crate::ops::types::Promotion::SCHEMA,
];

/// The `@pattern` the model declares on `Arn` — the shape `campaignArn`, `recommenderArn` and
/// `filterArn` all target, on every operation of this service and inside a promotion — as the
/// model writes it (`smithy_query(query="shape",shape="Arn")`).
///
/// Transcribed because what [`quoted_pattern`] decides about an expression is keyed by the
/// EXPRESSION; the CHECK is the model's own trait, as written.
const ARN_PATTERN: &str = r"^arn:([a-z\d-]+):personalize:.*:.*:.+$";

/// The expressions this service publishes with NEITHER of the anchors a whole-value expression
/// is written with, keyed by the expression because what is published belongs to the member's
/// SHAPE and so holds for every member targeting it — in any operation, in whatever binding
/// carried the value.
///
/// `Arn`'s is the one: a clause about a value outside it quotes the expression itself, with no
/// `^` in front of `arn:` and no `$` behind the last `.+`. Every other expression of this
/// model is published with the `^` it opens with and without the `$` that closes it — `Name`'s
/// `^[a-zA-Z0-9][a-zA-Z0-9\-_]*`, stated at `Promotion$name`, is one. Which of the two a shape
/// is published with cannot be read off the text, because both are spelled `^…$` in the model,
/// so it is reference data about the shape; the DROP itself is the shared module's, called
/// rather than restated.
const PUBLISHED_UNANCHORED: [&str; 1] = [ARN_PATTERN];

/// The expression this service quotes back for a modelled `@pattern`: the model's own text as
/// the declaring SHAPE publishes it — less both anchors for a shape this service publishes
/// unanchored ([`PUBLISHED_UNANCHORED`]), and less only the `$` that CLOSES it for every
/// other.
///
/// A Smithy `@pattern` is a find, so an anchor a model writes at an end of the expression is
/// how it makes the match total there rather than part of the grammar a caller has to satisfy,
/// and which of those anchors a clause still carries is a property of the shape rather than of
/// the member, the operation or the value. Both drops are the shared module's renderings,
/// called rather than restated, so the expression quoted in a clause the BOUNDARY states and in
/// one a handler states cannot differ.
///
/// This is the rendering of a requirement stated about a MEMBER's own value. A requirement
/// NESTED inside a bracketed constraint set is quoted without either anchor whatever the shape
/// ([`set_pattern`]), which is a property of the clause FORM: the two are rendered by different
/// halves of the validator and this service is recorded stating each of them.
///
/// The CHECK always uses the model's pattern as written: only the rendering drops an anchor.
#[must_use]
pub fn quoted_pattern(pattern: &str) -> String {
    if PUBLISHED_UNANCHORED.contains(&pattern) {
        return ::service_common::validation::unanchored(pattern);
    }
    ::service_common::validation::unanchored_at_the_close(pattern)
}

/// The expression quoted for a requirement NESTED inside a bracketed constraint set — the
/// `Map keys must satisfy constraint: [ … ]` / `Map value must satisfy constraint: [ … ]` form:
/// the model's text without the `^`/`$` pair a whole-value expression is written with.
///
/// A nested set states what a shape requires of EVERY entry rather than what one value broke,
/// and this service is recorded quoting the expression that way there while a clause about a
/// member's own value keeps the opening anchor ([`quoted_pattern`]). Both drops are the shared
/// module's renderings, called rather than restated here.
fn set_pattern(pattern: &str) -> String {
    ::service_common::validation::unanchored(pattern)
}

/// The constraints a map's KEY shape declares, as the model declares them.
///
/// Held as the model's own numbers and expression text, so the requirement a clause states and
/// the requirement a key is measured against are one declaration.
struct KeyShape {
    /// The `@length` minimum of the key shape.
    min_length: i64,
    /// Its `@length` maximum.
    max_length: i64,
    /// Its `@pattern`, as the model wrote it, or `None` for a key shape that declares none.
    pattern: Option<&'static str>,
}

impl KeyShape {
    /// Whether `key` satisfies every constraint this shape declares.
    ///
    /// The length is counted in CHARACTERS, as a `@length` on a string shape is, and the
    /// expression is evaluated by this tree's one evaluation of a modelled `@pattern` — the
    /// engine the request boundary validates with, over the model's own text — so this answers
    /// exactly what the boundary answers about a value of that shape anywhere else.
    fn admits(&self, key: &str) -> bool {
        let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
        (self.min_length..=self.max_length).contains(&length)
            && self.pattern.is_none_or(|pattern| {
                ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, key)
            })
    }

    /// The clause a map at `member_path` earns when one of its keys is outside this shape:
    /// the member and the whole set a key has to satisfy, and no value — neither the key the
    /// caller chose nor the map it sat in.
    fn clause(&self, member_path: &str) -> String {
        let quoted = self.pattern.map(set_pattern);
        ::service_common::validation_message::map_key_clause_quoting(
            member_path,
            None,
            self.min_length,
            self.max_length,
            quoted.as_deref(),
        )
    }
}

/// What a clause states about the VALUES of one map member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueClause {
    /// The entry's value is a constrained SCALAR, so a constraint one of them broke is the
    /// map member's own fact and is stated there with the value shape's whole set.
    AtTheMapMember,
    /// The entry's value is itself a COLLECTION, whose ELEMENTS carry the constraints: the
    /// walk reports such an element at its own position inside the entry, and no recording of
    /// this service shows that clause restated, so it is left as the walk states it.
    AtTheWalksOwnPath,
}

/// One map member of this service's inputs: the member name as a violation path spells it,
/// the constraints its KEY shape declares, and where a constraint one of its VALUES broke is
/// stated.
struct MapMember {
    /// The member name, lowerCamel, as the framework's path speller writes it.
    name: &'static str,
    /// Its key shape's modelled constraints.
    key: KeyShape,
    /// Where a violation of one of its values is stated.
    values: ValueClause,
}

/// Every map member of this service's inputs, with the facts about its entries the request
/// boundary does not measure.
///
/// The constraints are the model's:
/// `smithy_query(query="shape",shape="Context,FilterValues,MetadataColumns")` reports
/// `Context`'s key as `AttributeName` (`@length` 0..150, `@pattern`
/// `^[A-Za-z\d_]+$`) over an `AttributeValue` value (`@length` 0..1000, `@sensitive`),
/// `FilterValues`'s key as `FilterAttributeName` (`@length` 0..50, `@pattern`
/// `^[A-Za-z0-9_]+$`) over a `FilterAttributeValue` value (`@length` 0..1000, `@sensitive`),
/// and `MetadataColumns`'s key as `DatasetType` (`@length` 0..256, no expression) over a
/// `ColumnNamesList` value — the one map of this model whose value is a collection.
const MAP_MEMBERS: &[MapMember] = &[
    MapMember {
        name: CONTEXT_PATH,
        key: KeyShape {
            min_length: 0,
            max_length: 150,
            pattern: Some(r"^[A-Za-z\d_]+$"),
        },
        values: ValueClause::AtTheMapMember,
    },
    MapMember {
        name: FILTER_VALUES_PATH,
        key: KeyShape {
            min_length: 0,
            max_length: 50,
            pattern: Some(r"^[A-Za-z0-9_]+$"),
        },
        values: ValueClause::AtTheMapMember,
    },
    MapMember {
        name: super::METADATA_COLUMNS_PATH,
        key: KeyShape {
            min_length: 0,
            max_length: 256,
            pattern: None,
        },
        values: ValueClause::AtTheWalksOwnPath,
    },
];

/// The character separating one step of a member path from the next
/// (`aws_smithy_schema_server::constraints::path`).
const PATH_SEPARATOR: char = '.';

/// The map member `segment` names, or `None` for every other segment — another member's name,
/// a list position, the collection step, or an entry key a caller chose.
fn map_member(segment: &str) -> Option<&'static MapMember> {
    MAP_MEMBERS.iter().find(|member| member.name == segment)
}

/// The clause one of `map`'s KEYS earns when it is outside the key shape the model declares
/// for the map member `member_path` names, and `None` when every key of it is admitted —
/// including for a map the request did not carry at all, which holds no key.
///
/// `member_path` is the path a clause names the map by, which for a map inside a list entry is
/// that entry's own path (`service_common::validation::element_member_path`); its LAST segment
/// is the member, which is what decides the shape — so a caller names the map once and cannot
/// hold it to another member's key shape.
///
/// Generic over the entry VALUE, because what is judged here is the key: the same reading
/// answers for a map of strings and for one whose entries hold a list.
///
/// One clause however many keys of one map broke the rule, and however many of its constraints
/// one key broke: the clause names the member and the whole set a key has to satisfy, so two
/// offending keys are one fact about one member and the sentence cannot be grown by the
/// request.
#[must_use]
pub fn map_key_clause<V>(member_path: &str, map: Option<&HashMap<String, V>>) -> Option<String> {
    let member = map_member(member_path.rsplit(PATH_SEPARATOR).next()?)?;
    let map = map?;
    map.keys()
        .any(|key| !member.key.admits(key))
        .then(|| member.key.clause(member_path))
}

/// The greatest number of entries `FilterValues` admits: the `@length` maximum the model
/// declares on the map shape itself (`smithy_query(query="shape",shape="FilterValues")`).
const FILTER_VALUES_MAX_ENTRIES: i64 = 25;

/// The greatest LENGTH `FilterAttributeValue` admits, the `@length` maximum the model declares
/// on the value shape of `FilterValues`
/// (`smithy_query(query="shape",shape="FilterValues,FilterAttributeValue")`).
const FILTER_VALUE_MAX_LENGTH: usize = 1000;

/// The clause a `filterValues` map at `member_path` earns when it carries more entries than its
/// map shape admits, and `None` for a map inside that bound — including for a map the request
/// did not carry.
///
/// A map member the boundary walk still judges (`context`, `metadataColumns`) states this
/// clause itself. This is for the ones the walk no longer sees: every `filterValues` member
/// carries `skip_validation` ([`crate::ops::types`], and the module docs above for why), which
/// drops EVERY constraint trait of the member, so the map's own entry count is measured here
/// for it exactly as its keys are — the member, the requirement the framework words for a count
/// past a `@length` maximum, and no value.
#[must_use]
pub fn filter_values_count_clause(
    member_path: &str,
    map: Option<&HashMap<String, String>>,
) -> Option<String> {
    let entries = i64::try_from(map?.len()).unwrap_or(i64::MAX);
    (entries > FILTER_VALUES_MAX_ENTRIES).then(|| {
        ::service_common::validation_message::collection_clause(
            member_path,
            None,
            &::service_common::validation_message::requirement(ViolationKind::MaxLength(
                FILTER_VALUES_MAX_ENTRIES,
            )),
        )
    })
}

/// The refusal a request earns when one of its `filterValues` entries carries a value longer
/// than the filter-value shape admits, and `None` when every value of the map is inside that
/// bound — including for a map the request did not carry.
///
/// This service does not state that bound as a constraint clause about the map member: it
/// states a sentence of its own naming the KEY the offending value arrived under and the
/// maximum, through the invalid-input channel every documented rule of this plane is refused
/// through ([`super::Denied::invalid`]). So the member is off the boundary walk
/// (`skip_validation`, see the module docs above) and this is the one place the bound is
/// measured — for the request's OWN map, before anything it names is resolved, and for a
/// promotion's map where that promotion's filter is bound, which is behind the resolution that
/// answers such a request first.
///
/// One sentence names one key, and a map carries no order of its own, so the key stated is the
/// LEAST of the offending ones in sort order rather than whichever an in-memory map happened to
/// iterate to first. The value itself is never quoted: `FilterAttributeValue` is `@sensitive`.
/// The key is, and is safe to be: every operation states the key shape's own clause
/// ([`map_key_clause`]) ahead of this, so a key that reaches this sentence is one the shape
/// admits — at most 50 characters of letters, digits and underscores.
///
/// The length is counted in CHARACTERS, the way a `@length` on a string shape counts.
#[must_use]
pub fn filter_value_length_refusal(map: Option<&HashMap<String, String>>) -> Option<super::Denied> {
    let key = map?
        .iter()
        .filter(|(_, value)| value.chars().count() > FILTER_VALUE_MAX_LENGTH)
        .map(|(key, _)| key)
        .min()?;
    Some(super::Denied::invalid(format!(
        "Value for key ({key}) in filterValues exceeds maximum length of \
         {FILTER_VALUE_MAX_LENGTH}"
    )))
}

/// The whole refusal over the clauses a request's maps earned, in AWS's envelope, and `None`
/// when none of them earned one.
///
/// The envelope and its count are the shared renderer's, so a refusal stated here reads
/// exactly as one the boundary itself states: a request breaking the rule on two of its maps
/// is two counted validation errors in one message, in the order the clauses were collected.
#[must_use]
pub fn map_key_refusal(clauses: &[Option<String>]) -> Option<String> {
    let stated: Vec<String> = clauses.iter().flatten().cloned().collect();
    ::service_common::validation_message::envelope_over(&stated)
}

/// The clause a constraint one of a MAP's VALUES broke earns, stated at the MAP MEMBER with
/// the value shape's whole declared set — and `None` for a violation path that names no entry
/// of a map of this service.
///
/// `path` is the violation's own path as the boundary walk spells it, which steps THROUGH the
/// entry's key (`<map member>.<key>`, and the key may itself carry a `.`): the member is found
/// by scanning the path's segments for the first that names a map of this service, so no key
/// can be mistaken for a member name or the other way round. The requirement set is read off
/// the MODEL — the same schemas the walk validated the request against — so a requirement this
/// clause states is one that walk applies.
#[must_use]
pub fn map_value_clause(path: &str) -> Option<String> {
    let (member_path, member) = map_entry_step(path)?;
    let requirements: Vec<String> =
        ::service_common::validation_message::element_constraint_set(REFUSABLE_SHAPES, member.name)?
            .into_iter()
            .map(stated_requirement)
            .collect();
    Some(::service_common::validation_message::collection_clause(
        member_path,
        None,
        &::service_common::validation_message::map_value_set_requirement(&requirements),
    ))
}

/// The map member a violation at `path` names an ENTRY of, as `(the path up to and including
/// that member, that member)`.
///
/// `None` when `path` names nothing inside a map — a violation of the map member itself (its
/// entry count), whose subject already is the member and whose requirement is the map's own —
/// and `None` for a map whose values are not the constrained leaf ([`ValueClause`]).
fn map_entry_step(path: &str) -> Option<(&str, &'static MapMember)> {
    let mut end = 0;
    for segment in path.split(PATH_SEPARATOR) {
        end += segment.len();
        if let Some(member) = map_member(segment) {
            if member.values != ValueClause::AtTheMapMember {
                return None;
            }
            // Everything past the member is the entry: the key the caller chose, and any step
            // from that key into the entry's value. A path that stops AT the member names the
            // map itself rather than an entry of it.
            if end >= path.len() {
                return None;
            }
            return Some((path.get(..end)?, member));
        }
        end += PATH_SEPARATOR.len_utf8();
    }
    None
}

/// One requirement of a declared constraint set, worded as this service words a NESTED one:
/// the framework's own sentence for the class, with a `@pattern` quoted the way this service
/// quotes an expression inside a bracketed set ([`set_pattern`]).
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::Pattern(expression) => ::service_common::validation_message::requirement(
            ViolationKind::Pattern(set_pattern(&expression)),
        ),
        other => ::service_common::validation_message::requirement(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map holding `key`, for a row whose subject is that key.
    fn map_of(key: &str) -> HashMap<String, String> {
        HashMap::from([(key.to_string(), "a value".to_string())])
    }

    /// RULE: a key outside the `@length` or the `@pattern` its map's key shape declares is
    /// refused at the MAP MEMBER with that shape's whole requirement set, and every key the
    /// shape admits is accepted.
    #[test]
    fn a_key_outside_its_shapes_constraints_is_refused_at_the_map_member() {
        // The rows span what the rule generalises over: the two key shapes this model
        // constrains, both ends of each `@length` and one step past the maximum, and keys
        // inside and outside the character class each expression names.
        let rows: [(&str, &str, String, bool); 9] = [
            ("a context key the shape admits", CONTEXT_PATH, "DEVICE".to_string(), true),
            (
                "a context key at the length maximum",
                CONTEXT_PATH,
                "K".repeat(150),
                true,
            ),
            (
                "a context key one character past the maximum",
                CONTEXT_PATH,
                "K".repeat(151),
                false,
            ),
            (
                "a context key outside the character class",
                CONTEXT_PATH,
                "DEVICE-TYPE".to_string(),
                false,
            ),
            (
                "a context key of no characters at all",
                CONTEXT_PATH,
                String::new(),
                false,
            ),
            (
                "a filterValues key the shape admits",
                FILTER_VALUES_PATH,
                "GENRE_1".to_string(),
                true,
            ),
            (
                "a filterValues key at the length maximum",
                FILTER_VALUES_PATH,
                "k".repeat(50),
                true,
            ),
            (
                "a filterValues key one character past the maximum",
                FILTER_VALUES_PATH,
                "k".repeat(51),
                false,
            ),
            (
                "a filterValues key outside the character class",
                FILTER_VALUES_PATH,
                "genre.name".to_string(),
                false,
            ),
        ];

        for (case, member_path, key, admitted) in rows {
            let stated = map_key_clause(member_path, Some(&map_of(&key)));
            assert_eq!(
                stated.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {stated:?}"
            );
            if let Some(clause) = stated {
                assert!(
                    clause.starts_with(&format!(
                        "Value at '{member_path}' failed to satisfy constraint: Map keys must \
                         satisfy constraint: ["
                    )),
                    "case {case:?}: expected the clause at the map member, got {clause:?}"
                );
                assert!(
                    key.is_empty() || !clause.contains(key.as_str()),
                    "case {case:?}: the key the caller chose must never be quoted back, got \
                     {clause:?}"
                );
            }
        }
    }

    /// RULE: a constraint one of a map's VALUES broke is stated at the map member with the
    /// value shape's whole declared set, and no key is appended to the path — for the maps whose
    /// values the request boundary judges, which is every one but the filter-value map.
    #[test]
    fn a_map_value_violation_is_stated_at_the_member_with_the_whole_value_set() {
        // The rows span what the rule generalises over: which key the entry sat under,
        // including one carrying the separator a path is spelled with.
        let rows: [(&str, &str, &str); 3] = [
            ("a context entry", "context.DEVICE", CONTEXT_PATH),
            ("another context key", "context.GENRE", CONTEXT_PATH),
            (
                "a context key carrying the path separator",
                "context.a.b",
                CONTEXT_PATH,
            ),
        ];

        for (case, path, member_path) in rows {
            let stated = map_value_clause(path);
            let expected = Some(format!(
                "Value at '{member_path}' failed to satisfy constraint: Map value must satisfy \
                 constraint: [Member must have length less than or equal to 1000, Member must \
                 have length greater than or equal to 0]"
            ));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a violation path the boundary walk cannot state a grouped clause for keeps the
    /// clause the walk itself states, so nothing is restated at a member the rule is not about:
    /// a path naming no entry of a map, and a path under a map whose values are off that walk.
    #[test]
    fn a_path_naming_no_judged_map_entry_states_no_grouped_clause() {
        let rows: [(&str, &str); 8] = [
            ("the context map's own entry count", "context"),
            ("the filterValues map itself", "filterValues"),
            ("a filterValues entry", "filterValues.GENRE"),
            (
                "the filterValues entry of a promotion",
                "promotions.1.member.filterValues.GENRE",
            ),
            ("a scalar member", "campaignArn"),
            ("a member of a list entry", "promotions.1.member.name"),
            (
                "an element inside a metadataColumns entry",
                "metadataColumns.ITEMS.member.1.member",
            ),
            ("the metadataColumns map itself", "metadataColumns"),
        ];

        for (case, path) in rows {
            let stated = map_value_clause(path);
            assert!(
                stated.is_none(),
                "case {case:?}: expected no grouped clause, got {stated:?}"
            );
        }
    }

    /// RULE: a `@pattern` stated about a MEMBER's own value is quoted as the model declares it
    /// less the anchors the declaring SHAPE publishes it without — both of them for a shape
    /// published unanchored, only the closing `$` for every other; a requirement NESTED in a
    /// bracketed constraint set drops the whole-value pair whatever the shape.
    #[test]
    fn a_quoted_pattern_drops_the_anchors_its_shape_publishes_it_without() {
        // The rows span what the rule generalises over: the two shapes of this model whose
        // expression a member's own clause states — `Arn`, published unanchored, and `Name`,
        // published with the anchor it opens with — and, for the shapes this service publishes
        // as declared, an expression anchored at both ends, at neither, at its open only, at
        // its close only, and one closing with an escaped dollar, which is a literal rather
        // than the anchor.
        let rows: [(&str, &str, &str, &str); 7] = [
            (
                "the Arn shape, published unanchored",
                ARN_PATTERN,
                r"arn:([a-z\d-]+):personalize:.*:.*:.+",
                r"arn:([a-z\d-]+):personalize:.*:.*:.+",
            ),
            (
                "the Name shape, published with its opening anchor",
                r"^[a-zA-Z0-9][a-zA-Z0-9\-_]*$",
                r"^[a-zA-Z0-9][a-zA-Z0-9\-_]*",
                r"[a-zA-Z0-9][a-zA-Z0-9\-_]*",
            ),
            (
                "both anchors",
                r"^[A-Za-z0-9_]+$",
                r"^[A-Za-z0-9_]+",
                r"[A-Za-z0-9_]+",
            ),
            (
                "no anchor",
                r"[A-Za-z0-9_]+",
                r"[A-Za-z0-9_]+",
                r"[A-Za-z0-9_]+",
            ),
            ("the opening anchor only", r"^arn:.+", r"^arn:.+", r"^arn:.+"),
            ("the closing anchor only", r"[0-9]+$", r"[0-9]+", r"[0-9]+$"),
            (
                "an escaped literal dollar",
                r"^costs\$",
                r"^costs\$",
                r"^costs\$",
            ),
        ];

        for (case, declared, at_a_member, in_a_set) in rows {
            let quoted = quoted_pattern(declared);
            assert_eq!(
                quoted, at_a_member,
                "case {case:?}: expected a member's clause to quote {at_a_member:?}, got \
                 {quoted:?}"
            );
            let nested = set_pattern(declared);
            assert_eq!(
                nested, in_a_set,
                "case {case:?}: expected a nested set to quote {in_a_set:?}, got {nested:?}"
            );
        }
    }

    /// RULE: a filter-value map the boundary walk no longer judges is still held to the entry
    /// count its map shape declares, stated at the member with no value, and every count inside
    /// that bound is admitted — including the map a request did not carry at all.
    #[test]
    fn a_filter_value_map_past_its_entry_count_is_refused_at_the_map_member() {
        // The rows span what the rule generalises over: no map at all, an empty one, one at
        // the declared maximum, one entry past it and several past it — each over both the
        // member an input declares the map as and the one a promotion carries.
        let counts: [(&str, Option<usize>, bool); 5] = [
            ("no map at all", None, true),
            ("an empty map", Some(0), true),
            (
                "a map at the entry maximum",
                Some(FILTER_VALUES_MAX_ENTRIES as usize),
                true,
            ),
            (
                "a map one entry past the maximum",
                Some(FILTER_VALUES_MAX_ENTRIES as usize + 1),
                false,
            ),
            (
                "a map far past the maximum",
                Some(FILTER_VALUES_MAX_ENTRIES as usize * 2),
                false,
            ),
        ];

        for member_path in [FILTER_VALUES_PATH, "promotions.1.member.filterValues"] {
            for (case, entries, admitted) in counts {
                let map: Option<HashMap<String, String>> = entries.map(|count| {
                    (0..count)
                        .map(|index| (format!("KEY_{index}"), "a value".to_string()))
                        .collect()
                });
                let stated = filter_values_count_clause(member_path, map.as_ref());
                assert_eq!(
                    stated.is_none(),
                    admitted,
                    "case {member_path} with {case:?}: expected admitted={admitted}, got \
                     {stated:?}"
                );
                if let Some(clause) = stated {
                    assert_eq!(
                        clause,
                        format!(
                            "Value at '{member_path}' failed to satisfy constraint: Member must \
                             have length less than or equal to {FILTER_VALUES_MAX_ENTRIES}"
                        ),
                        "case {member_path} with {case:?}: expected the clause at the map member \
                         with no value"
                    );
                }
            }
        }
    }

    /// One row of the filter-value length table: the case, the entries the map holds (`None` for
    /// a request that carried no map at all), and the key the sentence must name, if any.
    type LengthRow = (
        &'static str,
        Option<Vec<(&'static str, String)>>,
        Option<&'static str>,
    );

    /// RULE: an entry value longer than the filter-value shape admits is refused with the
    /// service's own sentence naming the KEY it arrived under and the maximum, every value
    /// inside that bound is admitted, and the value itself is never quoted.
    #[test]
    fn a_filter_value_past_its_length_is_refused_naming_the_key_it_arrived_under() {
        // The rows span what the rule generalises over: no map, an empty value, both ends of
        // the bound, one character past it, far past it, a value whose characters are outside
        // ASCII (so a length in characters and one in bytes differ), and a map with two
        // offending entries, which is one sentence naming one key.
        let rows: [LengthRow; 9] = [
            ("no map at all", None, None),
            ("an empty map", Some(vec![]), None),
            ("a value of no characters", Some(vec![("GENRE", String::new())]), None),
            (
                "a value at the maximum",
                Some(vec![("GENRE", "v".repeat(FILTER_VALUE_MAX_LENGTH))]),
                None,
            ),
            (
                "a value one character past the maximum",
                Some(vec![("GENRE", "v".repeat(FILTER_VALUE_MAX_LENGTH + 1))]),
                Some("GENRE"),
            ),
            (
                "a value far past the maximum",
                Some(vec![("CATEGORY", "v".repeat(FILTER_VALUE_MAX_LENGTH * 4))]),
                Some("CATEGORY"),
            ),
            (
                "a value outside ASCII past the maximum",
                Some(vec![("GENRE", "é".repeat(FILTER_VALUE_MAX_LENGTH + 1))]),
                Some("GENRE"),
            ),
            (
                "a value outside ASCII inside the maximum",
                Some(vec![("GENRE", "é".repeat(FILTER_VALUE_MAX_LENGTH))]),
                None,
            ),
            (
                "two offending entries",
                Some(vec![
                    ("ZONE", "v".repeat(FILTER_VALUE_MAX_LENGTH + 1)),
                    ("CATEGORY", "v".repeat(FILTER_VALUE_MAX_LENGTH + 2)),
                ]),
                Some("CATEGORY"),
            ),
        ];

        for (case, entries, offending_key) in rows {
            let map: Option<HashMap<String, String>> = entries.map(|entries| {
                entries
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value))
                    .collect()
            });
            let stated = filter_value_length_refusal(map.as_ref());
            let stated = stated.as_ref().map(crate::state::Denied::message);
            let expected = offending_key.map(|key| {
                format!(
                    "Value for key ({key}) in filterValues exceeds maximum length of \
                     {FILTER_VALUE_MAX_LENGTH}"
                )
            });
            assert_eq!(
                stated,
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
