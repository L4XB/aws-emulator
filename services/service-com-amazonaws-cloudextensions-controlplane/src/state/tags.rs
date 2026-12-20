// SPDX-License-Identifier: CC0-1.0

//! Applying a tag WRITE to the resource it addresses.
//!
//! Where [`super::tagged_resources`] says which record an ARN names and
//! [`super::tag_rules`] says what the tags of one REQUEST have to satisfy, this is where a
//! `TagResource`/`UntagResource` write lands: the one place a stored tag set is changed, so
//! the two operations cannot differ in how a key already held is treated or in what they
//! leave behind.
//!
//! One rule is this module's own, and it is about the RESOURCE rather than the request: a
//! resource holds at most the tags a `TagMap` admits, because that map is the shape
//! `ListTagsForResource` reports the whole set in — a resource holding more could not be read
//! back. A request carrying fifty tags is inside the request's own bound and can still take a
//! resource past that, so the MERGED set is what is measured, and a write past it stores
//! nothing. It is also what keeps the tags of this store bounded however many writes a caller
//! makes.

use std::collections::{BTreeMap, HashMap};

use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation_message as wording;

use super::ComAmazonawsCloudextensionsControlplaneState;

/// How many tags one RESOURCE holds: the `@length` of the `TagMap` its tags are reported in
/// ("At most 50 tags."), read from the one place this service states that bound.
pub const MAX_TAGS_PER_RESOURCE: i64 = super::TAG_COUNT_LENGTH;

/// Why a tag write cannot be applied: the two answers neither operation decides for itself.
///
/// Each operation lifts these into the classes the resource-tagging layer in front of this
/// service answers with, which is why this carries the REPORT rather than a built refusal.
#[derive(Debug)]
pub enum TagWriteRefusal {
    /// The ARN resolved to no resource of this store.
    NotFound,
    /// The write would leave the resource holding more tags than its `TagMap` admits, as the
    /// layer's own request-validation report.
    Report(String),
}

impl ComAmazonawsCloudextensionsControlplaneState {
    /// Merge `added` into the tags of the resource `resource_arn` names.
    ///
    /// "A tag whose key the resource already has replaces that tag's value" (`TagResource`),
    /// so a key the resource holds replaces a tag and every other key adds one — and a
    /// repeated call with the same tags leaves the same resource, which is what the
    /// operation's `@idempotent` trait says of it.
    pub fn merge_tags(
        &mut self,
        resource_arn: &str,
        added: HashMap<String, String>,
    ) -> Result<(), TagWriteRefusal> {
        let held = self
            .tags_by_arn_mut(resource_arn)
            .ok_or(TagWriteRefusal::NotFound)?;
        if let Some(report) = merged_tag_count_report(held, &added) {
            return Err(TagWriteRefusal::Report(report));
        }
        held.extend(added);
        Ok(())
    }

    /// Remove the tags `keys` names from the resource `resource_arn` names, leaving every
    /// other tag it holds.
    ///
    /// A key the resource does not hold removes nothing, so repeating the call leaves the
    /// same resource — the `@idempotent` trait again.
    pub fn remove_tags(
        &mut self,
        resource_arn: &str,
        keys: &[String],
    ) -> Result<(), TagWriteRefusal> {
        let held = self
            .tags_by_arn_mut(resource_arn)
            .ok_or(TagWriteRefusal::NotFound)?;
        for key in keys {
            held.remove(key);
        }
        Ok(())
    }
}

/// The report for a write that would leave a resource holding more tags than
/// [`MAX_TAGS_PER_RESOURCE`], or `None` for one that leaves it inside that bound.
///
/// The merged set is counted rather than the request's own map: a key the resource already
/// holds replaces a tag instead of adding one, so a write at the ceiling that only replaces
/// values is served. The report is the tagging layer's own, stated at the member that layer
/// names the tags a write merges and carrying the bound it broke — the same sentence that
/// layer states for a request whose own tag map is larger than the model admits, because it
/// is the same published bound.
fn merged_tag_count_report(
    held: &BTreeMap<String, String>,
    added: &HashMap<String, String>,
) -> Option<String> {
    let adding = added.keys().filter(|key| !held.contains_key(*key)).count();
    let merged = i64::try_from(held.len() + adding).unwrap_or(i64::MAX);
    if merged <= MAX_TAGS_PER_RESOURCE {
        return None;
    }
    wording::envelope_over(&[wording::collection_clause(
        super::ADDED_TAGS_MEMBER,
        None,
        &wording::requirement(ViolationKind::MaxLength(MAX_TAGS_PER_RESOURCE)),
    )])
}
