// SPDX-License-Identifier: CC0-1.0

//! What the TAGS of a request have to satisfy, and how a request carrying one that does not
//! is reported.
//!
//! Tags are judged by the resource-tagging layer in front of this service rather than by the
//! service's own field validation, and that layer reports them its own way:
//!
//! * the report is stated at the COLLECTION member, quoting the whole collection the request
//!   carried and nesting every bound the key or value shape declares — not at the entry that
//!   broke a bound with the one bound it broke;
//! * the member it names is the model's own where the request names the tags itself (a
//!   create's [`TAGS_MEMBER`]) and the layer's own where the layer does (the tags a write
//!   MERGES, [`ADDED_TAGS_MEMBER`], the keys one names for REMOVAL,
//!   [`REMOVED_TAG_KEYS_MEMBER`]);
//! * it carries that layer's own bad-request class, which no model declares
//!   (`crate::scaffolded::Scaffolded::bad_request`).
//!
//! Every sentence is the shared one each service that layer fronts states
//! (`::service_common::validation_message`, `::service_common::validation`), so this
//! service's report cannot drift from another's.

use std::collections::HashMap;

use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation_message as wording;

/// The member the model declares the tags of a create at, which is the member such a request
/// names them itself.
pub const TAGS_MEMBER: &str = "tags";

/// The member the tagging layer names the tags a write MERGES at — a member no model
/// declares.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The member that layer names the keys a write REMOVES at, from the same source as
/// [`ADDED_TAGS_MEMBER`].
pub const REMOVED_TAG_KEYS_MEMBER: &str = "removedTagKeys";

/// The `@length` of a `TagKey`: "The key of a tag, between 1 and 128 characters."
const TAG_KEY_LENGTH: (i64, i64) = (1, 128);

/// The `@length` of a `TagValue`: "The value of a tag, up to 256 characters", whose minimum
/// a `@length` without one declares is `0`.
const TAG_VALUE_LENGTH: (i64, i64) = (0, 256);

/// The `@length` of a `TagMap` and of a `TagKeyList`: "At most 50 tags."
pub(super) const TAG_COUNT_LENGTH: i64 = 50;

/// Both bounds of `length`, as a clause states them: the maximum first, each as the sentence
/// the framework states for that bound, so a nested requirement reads exactly like one a
/// reported member gets.
fn both_bounds(length: (i64, i64)) -> Vec<String> {
    vec![
        wording::requirement(ViolationKind::MaxLength(length.1)),
        wording::requirement(ViolationKind::MinLength(length.0)),
    ]
}

/// The report for the tag map `tags` a request carried at `member`, or `None` when every tag
/// in it satisfies the bounds the model declares.
///
/// The keys are judged before the values, and the collection's own size before either: a
/// request carrying more tags than the model admits is reported against the member with no
/// value at all, which is the half a collection's own `@length` clause drops.
pub fn tag_map_report(member: &str, tags: Option<&HashMap<String, String>>) -> Option<String> {
    let tags = tags?;
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    let clause = if i64::try_from(tags.len()).unwrap_or(i64::MAX) > TAG_COUNT_LENGTH {
        wording::collection_clause(
            member,
            None,
            &wording::requirement(ViolationKind::MaxLength(TAG_COUNT_LENGTH)),
        )
    } else if tags.keys().any(|key| outside(key, TAG_KEY_LENGTH)) {
        wording::collection_clause(
            member,
            quoted.as_deref(),
            &wording::map_key_set_requirement(&both_bounds(TAG_KEY_LENGTH)),
        )
    } else if tags.values().any(|value| outside(value, TAG_VALUE_LENGTH)) {
        wording::collection_clause(
            member,
            quoted.as_deref(),
            &wording::map_value_set_requirement(&both_bounds(TAG_VALUE_LENGTH)),
        )
    } else {
        return None;
    };
    wording::envelope_over(&[clause])
}

/// The report for the tag keys `keys` a request carried at `member`, or `None` when every one
/// of them satisfies the bounds the model declares.
///
/// The counterpart of [`tag_map_report`] for the keys a write removes, which are a LIST: the
/// clause quotes them as a list and nests the key shape's whole set.
pub fn tag_key_report(member: &str, keys: &[&str]) -> Option<String> {
    let clause = if i64::try_from(keys.len()).unwrap_or(i64::MAX) > TAG_COUNT_LENGTH {
        wording::collection_clause(
            member,
            None,
            &wording::requirement(ViolationKind::MaxLength(TAG_COUNT_LENGTH)),
        )
    } else if keys.iter().any(|key| outside(key, TAG_KEY_LENGTH)) {
        wording::collection_clause(
            member,
            Some(&::service_common::validation::rendered_list(keys)),
            &wording::element_set_requirement(&both_bounds(TAG_KEY_LENGTH)),
        )
    } else {
        return None;
    };
    wording::envelope_over(&[clause])
}

/// Whether `value` is outside `length`, counted in characters as the model's `@length` counts
/// a string.
fn outside(value: &str, length: (i64, i64)) -> bool {
    let counted = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    counted < length.0 || counted > length.1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag whose VALUE is past the bound is reported at the map member, quoting the whole
    /// map and listing both of the value shape's bounds.
    #[test]
    fn an_over_long_value_is_reported_at_the_map_member() {
        let value = "v".repeat(257);
        let tags = HashMap::from([("env".to_string(), value.clone())]);
        let report = tag_map_report(TAGS_MEMBER, Some(&tags)).expect("257 characters is past 256");
        assert_eq!(
            report,
            format!(
                "1 validation error detected: Value '{{env={value}}}' at 'tags' failed to \
                 satisfy constraint: Map value must satisfy constraint: [Member must have \
                 length less than or equal to 256, Member must have length greater than or \
                 equal to 0]"
            ),
            "the whole value the request carried is quoted, not an elision of it"
        );
    }

    /// A tag whose KEY is past the bound is reported at the same member, listing the key
    /// shape's bounds instead.
    #[test]
    fn an_over_long_key_is_reported_with_the_key_bounds() {
        let key = "k".repeat(129);
        let tags = HashMap::from([(key.clone(), "v".to_string())]);
        let report =
            tag_map_report(ADDED_TAGS_MEMBER, Some(&tags)).expect("129 characters is past 128");
        assert_eq!(
            report,
            format!(
                "1 validation error detected: Value '{{{key}=v}}' at 'addedTags' failed to \
                 satisfy constraint: Map keys must satisfy constraint: [Member must have \
                 length less than or equal to 128, Member must have length greater than or \
                 equal to 1]"
            ),
            "got {report:?}"
        );
    }

    /// A key a write names for REMOVAL is reported as a list element of the member that layer
    /// names the removal collection.
    #[test]
    fn an_over_long_removed_key_is_reported_as_a_list_element() {
        let key = "k".repeat(129);
        let report = tag_key_report(REMOVED_TAG_KEYS_MEMBER, &[key.as_str()])
            .expect("129 characters is past 128");
        assert_eq!(
            report,
            format!(
                "1 validation error detected: Value '[{key}]' at 'removedTagKeys' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must have length \
                 less than or equal to 128, Member must have length greater than or equal to 1]"
            ),
            "got {report:?}"
        );
    }

    /// Tags inside every bound are no report at all, and neither is a request carrying none.
    #[test]
    fn tags_inside_the_bounds_are_no_report() {
        let tags = HashMap::from([
            ("env".to_string(), "prod".to_string()),
            // The empty value is inside `TagValue`'s own minimum of zero.
            ("owner".to_string(), String::new()),
        ]);
        assert_eq!(tag_map_report(TAGS_MEMBER, Some(&tags)), None);
        assert_eq!(tag_map_report(TAGS_MEMBER, None), None);
        assert_eq!(tag_key_report(REMOVED_TAG_KEYS_MEMBER, &["env"]), None);
    }
}
