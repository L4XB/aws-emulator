// SPDX-License-Identifier: CC0-1.0

//! The constraints the KEYS of a map member are held to: the one constrained leaf no walk ahead
//! of a handler judges.
//!
//! The validating walk reads a map's KEY as the path SEGMENT of the entry it descended into —
//! the position it reports that entry's value at — rather than as a value of the key shape, so a
//! key outside that shape's `@length` or `@pattern` reaches the handler unreported
//! (`aws_smithy_schema_server::constraints`, and codegen captures a map member's VALUE
//! constraints only). The operation carrying the map therefore applies the key shape's own
//! constraints, which is what this table is.
//!
//! It is the KEY counterpart of [`super::element_constraint_clauses`]: this half owns WHICH
//! constraints a map's keys are held to and which keys they admit, and
//! [`super::element_constraints::outside_map_key_constraints`] owns how the refusal is WORDED —
//! once at the map member, carrying the key shape's whole set, the same way a clause about a
//! map's VALUES is stated. So the set a clause lists and the set the service admits cannot
//! drift apart.

/// The constraints the keys of ONE map member are held to.
pub(super) struct MapKeyConstraints {
    /// The member the set belongs to, by the name the shape that declares it names it — so the
    /// entry holds wherever that member is carried, on an input and nested inside a structure
    /// the request carried alike.
    pub(super) member: &'static str,
    /// The `@length` bounds every key is held to.
    pub(super) min_length: i64,
    pub(super) max_length: i64,
    /// The expression every key has to satisfy, where the key shape declares one, stated as
    /// this service renders a shape's expression (`super::requirement`).
    pub(super) pattern: Option<&'static str>,
}

/// Every map member of this model whose key shape declares a constraint.
///
/// Source: the model. `Dimensions`, the map a metric transformation's `dimensions` targets,
/// keys it with `DimensionsKey` (`@length` 0..255); `Tags`, the map every operation that writes
/// a resource's tags carries — and the one a scheduled query's lookup-table destination nests —
/// keys it with `TagKey` (`@length` 1..128, `@pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$`);
/// `EntityAttributes`, the map an ingested entity's additional attributes travel in, keys it
/// with `EntityAttributesKey` (`@length` 1..256); `EntityKeyAttributes`, the map its
/// identity travels in, keys it with `EntityKeyAttributesKey` (`@length` 1..32); and
/// `DeliverySourceConfiguration`, the map a delivery source's settings arrive in, keys it with
/// `DeliverySourceConfigurationKey` (`@length` 1..255).
pub(super) const MAP_KEY_CONSTRAINTS: &[MapKeyConstraints] = &[
    MapKeyConstraints {
        member: "attributes",
        min_length: 1,
        max_length: 256,
        pattern: None,
    },
    MapKeyConstraints {
        member: "deliverySourceConfiguration",
        min_length: 1,
        max_length: 255,
        pattern: None,
    },
    MapKeyConstraints {
        member: "dimensions",
        min_length: 0,
        max_length: 255,
        pattern: None,
    },
    MapKeyConstraints {
        member: "keyAttributes",
        min_length: 1,
        max_length: 32,
        pattern: None,
    },
    MapKeyConstraints {
        member: "tags",
        min_length: 1,
        max_length: 128,
        pattern: Some(r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$"),
    },
];

/// The constraints the keys of the map member DECLARED as `member` are held to, or `None` for a
/// map member whose keys this model constrains in no way.
pub(super) fn constraints_of(member: &str) -> Option<&'static MapKeyConstraints> {
    MAP_KEY_CONSTRAINTS
        .iter()
        .find(|constraints| constraints.member == member)
}

/// Each expression in [`MAP_KEY_CONSTRAINTS`] compiled ONCE, in that table's own order, so
/// judging a map's keys costs a match per key rather than a compile. `None` for an entry that
/// declares no expression, and for one whose expression does not compile — a key that cannot be
/// judged is admitted rather than refused on a reading of its own. Nothing of the request is
/// ever compiled, and the `regex` crate matches in time linear in the key.
static MAP_KEY_MATCHERS: ::std::sync::LazyLock<Vec<Option<::regex::Regex>>> =
    ::std::sync::LazyLock::new(|| {
        MAP_KEY_CONSTRAINTS
            .iter()
            .map(|constraints| {
                constraints
                    .pattern
                    .and_then(|pattern| ::regex::Regex::new(pattern).ok())
            })
            .collect()
    });

/// Whether `constraints` admit `key`.
///
/// The bounds are asked before the expression, so a key past the maximum never reaches the
/// matcher.
pub(super) fn admits(constraints: &MapKeyConstraints, key: &str) -> bool {
    let characters = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    if characters < constraints.min_length || characters > constraints.max_length {
        return false;
    }
    let matcher = MAP_KEY_CONSTRAINTS
        .iter()
        .position(|held| held.member == constraints.member)
        .and_then(|at| MAP_KEY_MATCHERS.get(at))
        .and_then(Option::as_ref);
    matcher.is_none_or(|compiled| compiled.is_match(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expression a key is held to is recovered by the member the entry names
    /// ([`admits`]), so the table must hold no member twice: a duplicate would pair an entry
    /// with another's matcher, and a key would be judged by an expression that is not its
    /// shape's.
    #[test]
    fn every_constrained_map_member_is_named_once() {
        let mut named: Vec<&str> = MAP_KEY_CONSTRAINTS
            .iter()
            .map(|constraints| constraints.member)
            .collect();
        let held = named.len();
        named.sort_unstable();
        named.dedup();
        assert_eq!(
            named.len(),
            held,
            "case the table: every member is named once, got {named:?}"
        );
        // And every entry's own expression is the one `admits` recovers for it.
        for constraints in MAP_KEY_CONSTRAINTS {
            let at = MAP_KEY_CONSTRAINTS
                .iter()
                .position(|held| held.member == constraints.member);
            assert_eq!(
                at.and_then(|at| MAP_KEY_MATCHERS.get(at))
                    .and_then(Option::as_ref)
                    .map(::regex::Regex::as_str),
                constraints.pattern,
                "case {:?}: the recovered matcher is this entry's own expression",
                constraints.member
            );
        }
    }
}
