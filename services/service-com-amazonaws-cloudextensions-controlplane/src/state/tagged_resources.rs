// SPDX-License-Identifier: CC0-1.0

//! How a caller-supplied `resourceArn` resolves to the resource it names.
//!
//! The ARN-addressed tagging operations (`/tags/{resourceArn}`) name their resource
//! themselves rather than by a label the model constrains to one resource's identifier, so
//! this is the one place an ARN of this service is read back into the record it was minted
//! for: `ListTagsForResource` reports "the tags on a profile or profile entry", and a
//! `TagResource`/`UntagResource` that writes them resolves the same way.
//!
//! The resolution is EXACT: an ARN resolves only to the record whose own stored ARN it is,
//! so a value naming the right resource in the wrong partition, account or Region names
//! nothing — the ARN this service minted is the one it answers for. A value that resolves to
//! nothing is the tagging layer's not-found ([`super::tagged_resource_not_found`]), whatever
//! its spelling, because none of those spellings names a resource either.
//!
//! Which record an ARN addresses is read ONCE ([`Addressed`]), and the reading is shared by
//! the read of a tag set and the write of one, so a tagging operation that writes cannot
//! resolve an ARN differently from the one that reports.

use std::collections::BTreeMap;

use super::ComAmazonawsCloudextensionsControlplaneState;

/// The first segment of the resource field of a profile's ARN, from the `Profile`
/// resource's own ARN template (`profiles/{profileIdentifier}`).
const PROFILES_SEGMENT: &str = "profiles";

/// The segment that follows a profile's id in a profile ENTRY's ARN, from the
/// `ProfileEntry` resource's template
/// (`profiles/{profileIdentifier}/entries/{profileEntryIdentifier}`).
const ENTRIES_SEGMENT: &str = "entries";

/// Which record of this store an ARN's own fields address, before the store is asked whether
/// it holds it.
///
/// Borrows into the ARN it was read from, so reading one allocates nothing. The Region comes
/// from the ARN too — "an ARN that uniquely identifies a Cloud Extensions resource" carries
/// the Region the resource lives in — so nothing about which record is addressed depends on
/// request metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed<'arn> {
    /// `profiles/<id>`: the profile itself.
    Profile {
        /// The Region the ARN names.
        region: &'arn str,
        /// The profile's id.
        id: &'arn str,
    },
    /// `profiles/<id>/entries/<id>`: one entry of that profile.
    ProfileEntry {
        /// The Region the ARN names.
        region: &'arn str,
        /// The owning profile's id.
        profile_id: &'arn str,
        /// The entry's own id.
        entry_id: &'arn str,
    },
}

/// What `resource_arn` addresses, or `None` when it is no ARN of this service's vendor or
/// its resource field is neither of the two forms a taggable resource is addressed under.
fn addressed(resource_arn: &str) -> Option<Addressed<'_>> {
    let arn = ::service_common::arn::parse_of(resource_arn, super::ARN_NAMESPACE)?;
    let mut segments = arn.resource.split('/');
    if segments.next()? != PROFILES_SEGMENT {
        return None;
    }
    let id = segments.next()?;
    match (segments.next(), segments.next(), segments.next()) {
        (None, _, _) => Some(Addressed::Profile {
            region: arn.region,
            id,
        }),
        // Nothing may follow the entry's id: a longer path names no resource of this
        // service, and neither does a segment other than the entries one.
        (Some(ENTRIES_SEGMENT), Some(entry_id), None) => Some(Addressed::ProfileEntry {
            region: arn.region,
            profile_id: id,
            entry_id,
        }),
        _ => None,
    }
}

impl ComAmazonawsCloudextensionsControlplaneState {
    /// The tags on the profile or profile entry `resource_arn` names, or `None` when this
    /// store holds no resource with exactly that ARN.
    ///
    /// The ARN's own fields say where to look ([`addressed`]), and the record found there
    /// answers only when the ARN it stores is the one submitted.
    pub fn tags_by_arn(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        match addressed(resource_arn)? {
            Addressed::Profile { region, id } => {
                let profile = self.profile(region, id)?;
                (profile.arn == resource_arn).then_some(&profile.tags)
            }
            Addressed::ProfileEntry {
                region,
                profile_id,
                entry_id,
            } => {
                let entry = self.profile(region, profile_id)?.entry(entry_id)?;
                (entry.arn == resource_arn).then_some(&entry.tags)
            }
        }
    }

    /// [`Self::tags_by_arn`], for a tagging operation about to WRITE the resource's tags:
    /// the same resolution, so a write reaches exactly the resource a read reports on.
    pub fn tags_by_arn_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        match addressed(resource_arn)? {
            Addressed::Profile { region, id } => {
                let profile = self.profile_mut(region, id)?;
                (profile.arn == resource_arn).then_some(&mut profile.tags)
            }
            Addressed::ProfileEntry {
                region,
                profile_id,
                entry_id,
            } => {
                let entry = self.profile_mut(region, profile_id)?.entry_mut(entry_id)?;
                (entry.arn == resource_arn).then_some(&mut entry.tags)
            }
        }
    }
}
