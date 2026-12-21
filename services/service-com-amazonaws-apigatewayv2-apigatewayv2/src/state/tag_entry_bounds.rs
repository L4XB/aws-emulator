// SPDX-License-Identifier: CC0-1.0

//! The length a TAG VALUE a request writes has to fall in, and the ONE report a request whose
//! tag collection breaks either side of an entry — its key or its value — is refused with.
//!
//! `Tags` is "a map whose key is `__string`" and whose value targets
//! `StringWithLengthBetween1And1600` (`smithy_query(query="shape", shape="Tags")`), so the
//! model bounds a tag value only by that far wider window and no walk ahead of a handler
//! reports the tagging one. A tag value IS bounded by the resource-tagging layer this plane is
//! fronted by, though: AWS publishes a maximum of 256 characters for a tag value, and a tag
//! value may be empty (unlike a key, which an entry needs to be an entry), so the window a
//! value falls in is 0 to 256 characters. Every operation of this service that WRITES a tag
//! collection holds its values to that window here, in one place, beside the key window
//! [`super::tag_key_bound`] owns — so the tag-plane write and the creates that carry a
//! collection of their own cannot disagree about which entries are storable or about the words
//! a refusal carries.
//!
//! # One refusal over the whole collection
//!
//! A tag collection is ONE member, so a request whose collection breaks both windows is one
//! refusal carrying a clause for each ([`validate_tag_entries`] over
//! [`::service_common::validation_message::envelope_over`], the tree's one statement of AWS's
//! validation envelope): the key clause [`super::tag_key_bound`] states, then the value clause
//! here, which is the order the two sides of an entry are read in. A collection that breaks one
//! window alone is the single-clause report that window states on its own.
//!
//! The VALUE clause is the framework's own clause at the map member, quoting the map the
//! request carried and nesting what a value of it has to satisfy — built by
//! [`::service_common::validation_message::collection_clause`] over
//! [`::service_common::validation_message::map_value_set_requirement`], the tree's one
//! statement of a map-value clause, over the map as
//! [`super::tag_key_bound::quoted_collection`] renders one. It lists the two length
//! requirements and nothing else: the alphabet AWS publishes for a tag value is not part of the
//! report this surface states.
//!
//! WHO states the report decides the MEMBER it names, exactly as it does for the key window:
//! the ARN-addressed tag plane states the tags the call ADDS
//! ([`super::tag_key_bound::ADDED_TAGS_MEMBER`]) and a create states the member its own
//! collection arrived in ([`super::tag_key_bound::TAGS_MEMBER`]).

use std::collections::HashMap;

use ::service_common::validation_message::{
    collection_clause, envelope_over, map_value_set_requirement, requirement,
};
use aws_smithy_schema_server::ViolationKind;

use super::tag_key_bound::{key_clause, quoted_collection};

/// The fewest characters a tag value carries: a tag may name a key with no value at all, which
/// is the empty string.
pub const MIN_TAG_VALUE_LEN: usize = 0;

/// The most characters a tag value carries — the 256-character maximum AWS publishes for a tag
/// value, which is far below the `StringWithLengthBetween1And1600` the member's own shape
/// declares and is the bound the resource-tagging layer in front of this plane enforces.
pub const MAX_TAG_VALUE_LEN: usize = 256;

/// Whether `value` is as long as a tag value may be.
///
/// Counted in CHARACTERS rather than bytes, which is what a length requirement counts on a
/// string, so a value of non-ASCII letters is bounded by how many letters it has — the same
/// counting the key window makes.
fn value_length_admitted(value: &str) -> bool {
    (MIN_TAG_VALUE_LEN..=MAX_TAG_VALUE_LEN).contains(&value.chars().count())
}

/// The clause a collection carrying a value outside the window is reported with, or `None`
/// when every value of it is storable.
///
/// ONE clause for the map member whatever value got it wrong and however many values did, which
/// is what a clause about a map's values states, and the clause quotes the WHOLE map the request
/// carried.
#[must_use]
pub fn value_clause(member: &str, tags: &HashMap<String, String>) -> Option<String> {
    if tags.values().all(|value| value_length_admitted(value)) {
        return None;
    }
    Some(collection_clause(
        member,
        quoted_collection(tags).as_deref(),
        &map_value_set_requirement(&[
            requirement(ViolationKind::MaxLength(MAX_TAG_VALUE_LEN as i64)),
            requirement(ViolationKind::MinLength(MIN_TAG_VALUE_LEN as i64)),
        ]),
    ))
}

/// `Ok(())`, or the report a request whose tag collection carries an entry outside either
/// window is refused with — the message for the operation's `BadRequestException`.
///
/// THE entry point every writer of a tag collection of this service holds its input to: a
/// collection is one member, so one request is one refusal, carrying the key clause and the
/// value clause the collection earned. `member` is the path the report names (see the module
/// docs). A request that carries no collection at all names no entry, so it has nothing to
/// refuse. Called BEFORE anything is minted or written, so a refused request leaves no tag
/// behind.
pub fn validate_tag_entries(
    member: &str,
    tags: Option<&HashMap<String, String>>,
) -> Result<(), String> {
    let Some(tags) = tags else {
        return Ok(());
    };
    let clauses: Vec<String> = [key_clause(member, tags), value_clause(member, tags)]
        .into_iter()
        .flatten()
        .collect();
    match envelope_over(&clauses) {
        Some(report) => Err(report),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tag_key_bound::{ADDED_TAGS_MEMBER, MAX_TAG_KEY_LEN, TAGS_MEMBER};
    use super::*;

    /// The report a refusal over the map `quoted` states for a VALUE outside the window: the
    /// validation sentence, naming the member the collection was written through. Written out
    /// rather than taken from the crate's own builders: a test that asserts a handler's own
    /// rendering back at it cannot catch the wording drifting away from AWS's.
    fn expected_value_report(member: &str, quoted: &str) -> String {
        format!(
            "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
             constraint: Map value must satisfy constraint: [Member must have length less than \
             or equal to {MAX_TAG_VALUE_LEN}, Member must have length greater than or equal to \
             {MIN_TAG_VALUE_LEN}]"
        )
    }

    /// `pairs` as a tag collection.
    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// One refused row: what it exercises, the collection's entries, and the map as the report
    /// quotes it.
    type RefusedRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, String);

    /// One admitted-or-not row: what it exercises, the collection, and whether it is storable.
    type AdmissionRow<'a> = (&'a str, Option<HashMap<String, String>>, bool);

    /// RULE: a tag value outside the window refuses the write, with the report naming the
    /// member the collection was written through, quoting the submitted map in key order and
    /// listing both length requirements.
    ///
    /// The rows differ along how far past the maximum the value sits (one character, far past
    /// it, a non-ASCII value past it), how many entries the map holds, and whether the
    /// offending entry sits beside a storable one.
    #[test]
    fn a_value_outside_the_window_states_the_map_value_report() {
        let one_past = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let far_past = "v".repeat(MAX_TAG_VALUE_LEN * 4);
        // Counted in letters, so one accented letter past the maximum is one letter too many.
        let accented_past = "é".repeat(MAX_TAG_VALUE_LEN + 1);
        let rows: Vec<RefusedRow<'_>> = vec![
            (
                "a value one character past the maximum",
                vec![("env", one_past.as_str())],
                format!("{{env={one_past}}}"),
            ),
            (
                "a value far past the maximum",
                vec![("env", far_past.as_str())],
                format!("{{env={far_past}}}"),
            ),
            (
                "a non-ASCII value past the maximum",
                vec![("env", accented_past.as_str())],
                format!("{{env={accented_past}}}"),
            ),
            (
                "an offending value beside a storable entry",
                vec![("team", "payments"), ("env", one_past.as_str())],
                format!("{{env={one_past}, team=payments}}"),
            ),
            (
                "two offending values at once, which is still one clause",
                vec![("env", one_past.as_str()), ("note", far_past.as_str())],
                format!("{{env={one_past}, note={far_past}}}"),
            ),
        ];
        for (case, pairs, quoted) in rows {
            let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, Some(&tags(&pairs)));
            assert_eq!(
                refusal,
                Err(expected_value_report(ADDED_TAGS_MEMBER, &quoted)),
                "case {case:?}: expected the map-value report"
            );
        }
    }

    /// A CREATE states the same report at the member its own collection arrived in.
    #[test]
    fn a_creates_own_refusal_states_the_report_at_its_own_member() {
        let one_past = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let refusal = validate_tag_entries(TAGS_MEMBER, Some(&tags(&[("env", one_past.as_str())])));
        assert_eq!(
            refusal,
            Err(expected_value_report(
                TAGS_MEMBER,
                &format!("{{env={one_past}}}")
            )),
            "case \"a create carrying an over-long value\": expected the report at that member"
        );
    }

    /// RULE's other half: a collection whose values are all inside the window — each published
    /// bound included — is nothing to refuse, and nor is a request carrying no collection.
    #[test]
    fn a_value_inside_the_window_is_not_refused() {
        let shortest = "v".repeat(MIN_TAG_VALUE_LEN);
        let longest = "v".repeat(MAX_TAG_VALUE_LEN);
        let accented = "é".repeat(MAX_TAG_VALUE_LEN);
        let rows: Vec<AdmissionRow<'_>> = vec![
            ("no collection at all", None, true),
            ("the empty collection", Some(HashMap::new()), true),
            (
                "the shortest value the window admits",
                Some(tags(&[("note", shortest.as_str())])),
                true,
            ),
            (
                "the longest value the window admits",
                Some(tags(&[("note", longest.as_str())])),
                true,
            ),
            (
                "a non-ASCII value at the maximum",
                Some(tags(&[("note", accented.as_str())])),
                true,
            ),
            (
                "several storable entries",
                Some(tags(&[("team", "payments"), ("env", "staging")])),
                true,
            ),
        ];
        for (case, collection, storable) in rows {
            let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, collection.as_ref());
            assert_eq!(
                refusal.is_ok(),
                storable,
                "case {case:?}: expected storable {storable}, got {refusal:?}"
            );
            let through_a_create = validate_tag_entries(TAGS_MEMBER, collection.as_ref());
            assert_eq!(
                through_a_create.is_ok(),
                storable,
                "case {case:?}: expected a create to admit exactly what the tag plane does, got \
                 {through_a_create:?}"
            );
        }
    }

    /// A collection that breaks BOTH windows is ONE refusal carrying both clauses, counted as
    /// the two validation errors they are, the key's clause first.
    #[test]
    fn a_collection_breaking_both_windows_states_both_clauses() {
        let long_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
        let long_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let collection = tags(&[(long_key.as_str(), long_value.as_str())]);
        let quoted = format!("{{{long_key}={long_value}}}");
        let expected = format!(
            "2 validation errors detected: Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to \
             satisfy constraint: Map keys must satisfy constraint: [Member must have length \
             less than or equal to {MAX_TAG_KEY_LEN}, Member must have length greater than or \
             equal to 1]; Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to satisfy \
             constraint: Map value must satisfy constraint: [Member must have length less than \
             or equal to {MAX_TAG_VALUE_LEN}, Member must have length greater than or equal to \
             {MIN_TAG_VALUE_LEN}]"
        );
        let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, Some(&collection));
        assert_eq!(
            refusal,
            Err(expected),
            "case \"a key and a value both past their maximum\": expected one report carrying \
             both clauses"
        );
    }
}
