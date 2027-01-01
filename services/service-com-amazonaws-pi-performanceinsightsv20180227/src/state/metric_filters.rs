// SPDX-License-Identifier: CC0-1.0

//! The `Filter` a request narrows Performance Insights activity by: which keys name a
//! dimension, which are outside the key shape altogether, and how a filter selects among
//! the sampled sessions.
//!
//! One module for every member that targets `MetricQueryFilterMap` — `MetricQuery.Filter`
//! on `GetResourceMetrics` and `Filter` on `DescribeDimensionKeys` — because both are the
//! same map of the same shape, documented with the same sentence ("one or more filters to
//! apply in the request"), and so are judged and applied the same way:
//!
//! * the map's KEY shape carries its own `@length` 0..256 and `@pattern`, which the
//!   boundary validation stage does not reach (it walks map VALUES, not map keys), so a
//!   key outside that shape is a constraint violation this service states itself, in the
//!   stage's own words and at the member's own path ([`key_outside_the_key_shape`]);
//! * a key that IS inside the key shape still has to name a dimension this service
//!   publishes for the addressed data source — the catalog
//!   `ListAvailableResourceDimensions` enumerates ([`super::dimension_groups`]) — because a
//!   name that is no dimension names no attribute of a session to select on, and is refused
//!   with the modelled `InvalidArgumentException` under [`UNKNOWN_DIMENSION_MESSAGE`]
//!   ([`unknown_dimension`]);
//! * a filter that passes both SELECTS: the sessions whose recorded activity has every
//!   dimension value the filter names ([`selection`] read through
//!   [`super::activity::matches_dimensions`]), which is what "return only those data points
//!   that match your criteria (Filter)" asks for.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// The sentence a `Filter` key that is not a dimension of the addressed data source is
/// refused with: the one this service states for every unknown dimension
/// ([`super::dimension_groups::UNKNOWN_DIMENSION_MESSAGE`]), whichever member carried the
/// name.
pub use super::dimension_groups::UNKNOWN_DIMENSION_MESSAGE;

/// The most characters a `Filter` key may hold: the `@length` maximum of the map's key
/// shape.
///
/// SOURCE: this service's own model —
/// `smithy_query(query="shape",shape="MetricQueryFilterMap")` — whose key targets
/// `SanitizedString`, `@length` 0..256.
const FILTER_KEY_MAX_LENGTH: usize = 256;

/// The `@pattern` of the map's key shape, as the model writes it.
///
/// SOURCE: the same query as [`FILTER_KEY_MAX_LENGTH`]. Held as the model's own expression
/// rather than re-expressed by hand, so the key a request sends is judged against exactly
/// what the model declares; `+` means a key holding no character at all is outside it, which
/// is why an empty key is a violation even though the length bound admits zero.
const FILTER_KEY_PATTERN: &str = r"^[a-zA-Z0-9-_\.:/*)( ]+$";

/// [`FILTER_KEY_PATTERN`], compiled once.
static COMPILED_FILTER_KEY_PATTERN: LazyLock<::regex::Regex> = LazyLock::new(|| {
    ::regex::Regex::new(FILTER_KEY_PATTERN).expect("the model's key pattern is a valid regex")
});

/// The first `filter` key that is outside the map's KEY shape — longer than its `@length`
/// maximum, or outside its `@pattern` — or `None` when every key satisfies it.
///
/// The keys are inspected in sorted order, so a map holding several offending keys names one
/// of them rather than a different one per request.
#[must_use]
pub fn key_outside_the_key_shape(filter: Option<&HashMap<String, String>>) -> Option<&str> {
    let mut keys: Vec<&str> = filter
        .into_iter()
        .flatten()
        .map(|(key, _)| key.as_str())
        .collect();
    keys.sort_unstable();
    keys.into_iter().find(|key| !satisfies_the_key_shape(key))
}

/// Whether `key` satisfies the key shape's own `@length` and `@pattern`.
fn satisfies_the_key_shape(key: &str) -> bool {
    key.chars().count() <= FILTER_KEY_MAX_LENGTH && COMPILED_FILTER_KEY_PATTERN.is_match(key)
}

/// The first `filter` key that is no dimension this service publishes for `service_type`, or
/// `None` when every key names one.
///
/// Judged against the published catalog, so a name the service publishes only for the OTHER
/// service type is no dimension of the addressed data source either — the same scoping
/// `GroupBy.Group` is judged by.
#[must_use]
pub fn unknown_dimension<'a>(
    service_type: &str,
    filter: Option<&'a HashMap<String, String>>,
) -> Option<&'a str> {
    let mut keys: Vec<&str> = filter
        .into_iter()
        .flatten()
        .map(|(key, _)| key.as_str())
        .collect();
    keys.sort_unstable();
    keys.into_iter()
        .find(|key| !super::dimension_groups::published_dimension(service_type, key))
}

/// The dimension values a `Filter` selects sessions by: the map as the one projection
/// [`super::activity::matches_dimensions`] reads.
///
/// EMPTY for a request that named no filter, and for one that named an empty map — both ask
/// for nothing to be selected out, and an empty selection matches every sample.
#[must_use]
pub fn selection(filter: Option<&HashMap<String, String>>) -> BTreeMap<String, String> {
    filter
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One filter map, from pairs.
    fn filter(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a key satisfies the map's key shape when it holds at least one character, at
    /// most the `@length` maximum of them, and nothing outside the `@pattern`.
    #[test]
    fn a_key_is_judged_against_the_key_shapes_length_and_pattern() {
        // The rows span what the shape constrains: both ends of the length bound and one
        // past the top, a character outside the pattern, and characters the pattern admits
        // beyond the alphanumerics (`-`, `_`, `.`, `:`, `/`, `*`, `)`, `(`, a space).
        let rows: &[(&str, bool)] = &[
            ("db.wait_event.type", true),
            ("a", true),
            ("-_.:/*)( ", true),
            ("db.sql_tokenized.statement", true),
            ("", false),
            ("db.wait_event.type!", false),
            ("db.wait_event.type\n", false),
            ("db.user.name;", false),
            ("db.user.name'", false),
        ];
        for (key, satisfied) in rows {
            assert_eq!(
                satisfies_the_key_shape(key),
                *satisfied,
                "case the key {key:?}: expected satisfied = {satisfied}"
            );
        }
        // Each bound of the length constraint, and one past the top.
        for (length, satisfied) in [(1_usize, true), (FILTER_KEY_MAX_LENGTH, true), (FILTER_KEY_MAX_LENGTH + 1, false)] {
            let key = "w".repeat(length);
            assert_eq!(
                satisfies_the_key_shape(&key),
                satisfied,
                "case a key of {length} characters: expected satisfied = {satisfied}"
            );
        }
    }

    /// RULE: the offending key a map is refused for is the same one whatever order its
    /// entries were sent in, and a map whose keys all satisfy the shape is refused for none.
    #[test]
    fn the_key_outside_the_shape_is_reported_deterministically() {
        let held = filter(&[("db.user.name", "a"), ("", "b"), ("db.wait_event.type!", "c")]);
        assert_eq!(
            key_outside_the_key_shape(Some(&held)),
            Some(""),
            "case two offending keys: expected the first in sorted order"
        );
        let clean = filter(&[("db.user.name", "a"), ("db.wait_event.type", "b")]);
        assert_eq!(
            key_outside_the_key_shape(Some(&clean)),
            None,
            "case a map of legal keys: expected no violation"
        );
        assert_eq!(
            key_outside_the_key_shape(None),
            None,
            "case no filter at all: expected no violation"
        );
    }

    /// RULE: a filter key must name a dimension the addressed data source publishes — and a
    /// name the service publishes only for the other service type is no dimension of it.
    #[test]
    fn an_unknown_dimension_is_found_per_service_type() {
        // (the key, known on RDS, known on DOCDB)
        let rows: &[(&str, bool, bool)] = &[
            ("db.wait_event.type", true, false),
            ("db.user.name", true, false),
            ("db.name", true, true),
            ("db.host.id", true, true),
            ("db.wait_state.name", false, true),
            ("db.query.statement", false, true),
            ("db.wait_event", false, false),
            ("db.not_a_dimension", false, false),
            ("DB.USER.NAME", false, false),
            ("", false, false),
        ];
        for (key, on_rds, on_docdb) in rows {
            for (service_type, known) in [("RDS", on_rds), ("DOCDB", on_docdb)] {
                let held = filter(&[(key, "value")]);
                let found = unknown_dimension(service_type, Some(&held));
                assert_eq!(
                    found.is_none(),
                    *known,
                    "case the key {key:?} on {service_type}: expected known = {known}, got \
                     {found:?}"
                );
            }
        }
        let every = filter(&[("db.user.name", "a"), ("db.wait_event.name", "b")]);
        assert_eq!(
            unknown_dimension("RDS", Some(&every)),
            None,
            "case two published dimensions: expected neither refused"
        );
    }

    /// RULE: the selection is the filter's own pairs, and an absent or empty filter selects
    /// nothing out.
    #[test]
    fn the_selection_is_the_filters_own_pairs() {
        let held = filter(&[("db.user.name", "appuser"), ("db.wait_event.type", "CPU")]);
        let selected = selection(Some(&held));
        assert_eq!(
            selected.get("db.user.name").map(String::as_str),
            Some("appuser"),
            "case a filter: expected its own pairs, got {selected:?}"
        );
        assert_eq!(selected.len(), 2, "case a filter: got {selected:?}");
        assert!(
            selection(None).is_empty() && selection(Some(&HashMap::new())).is_empty(),
            "case no filter and an empty filter: expected an empty selection"
        );
    }
}
