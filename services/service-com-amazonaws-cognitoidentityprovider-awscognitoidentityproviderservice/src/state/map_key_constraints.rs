// SPDX-License-Identifier: CC0-1.0

//! The constraints a model declares on a map's KEY SHAPE, applied where a handler is the
//! only layer that can apply them.
//!
//! # The rule
//!
//! A map key is a constrained value like any other: the `@length` and the `@pattern` its key
//! shape declares are requirements of the request, and a key outside them is a validation
//! error — one clause naming the MAP member, quoting the map the request carried and listing
//! the key shape's WHOLE declared set, so one offending map is one validation error however
//! many of its keys broke a rule.
//!
//! # Why a handler
//!
//! The validating walk in front of every operation treats a map's key as a PATH SEGMENT
//! rather than as a constrained leaf (`vendor/smithy-schema-server/src/constraints.rs`), so
//! it reports nothing at all about one: a request whose only defect is a key outside its
//! shape's bounds reaches the handler with no violation. The handler is therefore where the
//! key's own constraints are applied, and the sentence it answers is the shared one every
//! other map-key refusal of this emulator is worded with
//! ([`map_key_requirements_refusal`]), so a clause about a key cannot read differently from a
//! clause about a member the walk did report.
//!
//! Nothing about the sentence is spelled here: the clause, the bracketed requirement list,
//! each requirement's own words ([`requirement`]) and the envelope round them are that shared
//! renderer's, and the map is quoted with the shared rendering of one
//! ([`rendered_map_in_key_order`]) under the shared ceiling on what a clause may carry —
//! which, past that ceiling, states no value at all.
//!
//! The SET each reading lists is stated by the caller, from the model: the walk carries no
//! key constraints to read them off, so each call site names the key shape it is applying and
//! the `smithy_query` that reads it — and lists exactly what that shape declares, so a key
//! shape with no `@length` is never told about one.

use ::std::collections::HashMap;

use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation::rendered_map_in_key_order;
use ::service_common::validation_message::{map_key_requirements_refusal, requirement};

/// The refusal the map at `member` earns when one of its keys is outside the `@length` its
/// key shape declares — `min` to `max` characters — or `None` when every key is within it.
///
/// The clause names the member, quotes the map and lists that shape's two bounds, so a
/// request carrying two offending keys is refused once: the sentence is about the map, not
/// about a key.
pub fn key_length_defect(
    member: &str,
    entries: &HashMap<String, String>,
    min: i64,
    max: i64,
) -> Option<String> {
    let outside = entries.keys().any(|key| {
        let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
        length < min || length > max
    });
    outside.then(|| {
        refusal_over(
            member,
            entries,
            &[
                requirement(ViolationKind::MaxLength(max)),
                requirement(ViolationKind::MinLength(min)),
            ],
        )
    })
}

/// The refusal the map at `member` earns when one of its keys is outside the `@pattern` its
/// key shape declares, or `None` when every key matches it.
///
/// `declared` is the expression as the model writes it, which is what DECIDES a key, and
/// `published` the expression the clause quotes for it: the two differ wherever this endpoint
/// publishes an expression of its own for a shape. The requirement list holds that expression
/// alone, for a key shape that declares nothing else.
///
/// A `declared` expression the regex engine cannot compile refuses nothing: serving the
/// request is the fail-safe direction, as against refusing every key.
pub fn key_pattern_defect(
    member: &str,
    entries: &HashMap<String, String>,
    declared: &str,
    published: &str,
) -> Option<String> {
    let expression = ::regex::Regex::new(declared).ok()?;
    let outside = entries.keys().any(|key| !expression.is_match(key));
    outside.then(|| {
        refusal_over(
            member,
            entries,
            &[requirement(ViolationKind::Pattern(published.to_string()))],
        )
    })
}

/// The whole refusal both readings above answer with: the shared map-key sentence over
/// `requirements`, quoting the map the request carried in key order and under the shared
/// ceiling on what one clause quotes — which, past that ceiling, quotes nothing.
///
/// Key order because a map reaches a handler as the built input's own unordered map, so the
/// order the request wrote its entries in is no longer there to state.
fn refusal_over(member: &str, entries: &HashMap<String, String>, requirements: &[String]) -> String {
    let mut pairs: Vec<(&str, String)> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    pairs.sort_by_key(|(key, _)| *key);
    let quoted = rendered_map_in_key_order(&pairs);
    map_key_requirements_refusal(member, quoted.as_deref(), requirements)
}
