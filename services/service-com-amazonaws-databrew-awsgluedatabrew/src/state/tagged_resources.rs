// SPDX-License-Identifier: CC0-1.0

//! Which DataBrew resource a caller-supplied resource ARN addresses, and the tag map that
//! resource carries.
//!
//! A tagging operation addresses its resource by ARN and by nothing else (model:
//! `ListTagsForResourceRequest$ResourceArn` — "The Amazon Resource Name (ARN) string that
//! uniquely identifies the DataBrew resource"), while every DataBrew resource is stored
//! under its NAME, scoped to the caller's account. Reading that ARN is therefore a
//! property of the STORE rather than of one operation: every operation that takes a
//! resource ARN has to resolve it to the same record, so the reading lives here once.
//!
//! The reading itself is the ONE parse every service in this tree shares
//! (`service_common::arn`); what this module states is whose ARN it is, which resource
//! types DataBrew mints one for, and which map each of those types is stored in. It is the
//! one place this service reads WHICH resource an ARN addresses — the ruleset target's
//! reading ([`super::rulesets::targeted_dataset_name`]) is this reading narrowed to one
//! kind. The partition, Region and account fields are not matched: a client may address
//! this emulator's one account in any Region, and the Region an ARN was minted in is not
//! part of the resource's identity here.

use std::collections::BTreeMap;

use super::ComAmazonawsDatabrewAwsgluedatabrewState;

/// The ARN vendor field a resource of THIS service carries — the service namespace
/// `super::resource_arn` mints every DataBrew ARN with.
const SERVICE_NAMESPACE: &str = "databrew";

/// A kind of resource a DataBrew ARN addresses: the kinds this service mints an ARN for,
/// which are exactly the kinds it stores a tag map for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Dataset,
    Job,
    Project,
    Recipe,
    Ruleset,
    Schedule,
}

/// Every kind an ARN can address, so a reader that has to consider them all enumerates
/// them from one place rather than restating the list.
pub const EVERY_RESOURCE_KIND: [ResourceKind; 6] = [
    ResourceKind::Dataset,
    ResourceKind::Job,
    ResourceKind::Project,
    ResourceKind::Recipe,
    ResourceKind::Ruleset,
    ResourceKind::Schedule,
];

impl ResourceKind {
    /// The resource-TYPE token this kind's ARN carries — the `dataset` of
    /// `arn:aws:databrew:<region>:<account>:dataset/<name>`, as the creates mint it
    /// through [`super::resource_arn`].
    #[must_use]
    pub fn arn_resource_type(self) -> &'static str {
        match self {
            ResourceKind::Dataset => "dataset",
            ResourceKind::Job => "job",
            ResourceKind::Project => "project",
            ResourceKind::Recipe => "recipe",
            ResourceKind::Ruleset => "ruleset",
            ResourceKind::Schedule => "schedule",
        }
    }

    /// The kind as DataBrew names it in prose, capitalised — what a refusal about a
    /// resource of this kind is worded with ([`super::not_found_message`]).
    #[must_use]
    pub fn in_prose(self) -> &'static str {
        match self {
            ResourceKind::Dataset => "Dataset",
            ResourceKind::Job => "Job",
            ResourceKind::Project => "Project",
            ResourceKind::Recipe => "Recipe",
            ResourceKind::Ruleset => "Ruleset",
            ResourceKind::Schedule => "Schedule",
        }
    }

    /// The kind an ARN's resource-type token names, or `None` for a token no DataBrew
    /// resource is minted under.
    fn of_arn_resource_type(token: &str) -> Option<Self> {
        EVERY_RESOURCE_KIND
            .into_iter()
            .find(|kind| kind.arn_resource_type() == token)
    }
}

/// The resource a well-formed DataBrew resource ARN addresses: its kind, and the name it
/// is stored under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressedResource<'a> {
    pub kind: ResourceKind,
    pub name: &'a str,
}

/// The DataBrew resource `resource_arn` addresses, or `None` when the value is not the
/// ARN of a DataBrew resource at all.
///
/// `None` covers every value that addresses nothing in this service's namespace: one that
/// is no resource ARN, one of another vendor, one whose resource type is not a kind
/// DataBrew mints ([`EVERY_RESOURCE_KIND`]), and one that carries a type but no name. All
/// of those are a bad INPUT rather than a resource that happens to be missing — there is
/// no resource for a not-found to be about — so an operation refuses them on the member
/// ([`resource_arn_not_a_resource_message`]).
///
/// Both resource forms AWS writes (`<type>/<name>` and `<type>:<name>`) name the same
/// resource, because that is what the shared parse says an ARN is.
#[must_use]
pub fn addressed_resource(resource_arn: &str) -> Option<AddressedResource<'_>> {
    let parsed = ::service_common::arn::parse_of(resource_arn, SERVICE_NAMESPACE)?;
    let kind = ResourceKind::of_arn_resource_type(parsed.resource_type())?;
    let name = ::service_common::arn::resource_id_of_type(resource_arn, kind.arn_resource_type())?;
    (!name.is_empty()).then_some(AddressedResource { kind, name })
}

/// The message a tagging operation answers its `ValidationException` with for a resource
/// ARN that addresses no DataBrew resource: the member that was refused and what a value
/// of it has to be, so a client can tell this 400 from a resource that merely does not
/// exist (which is a 404 about that resource).
///
/// `member` is the member as the model spells it, so one sentence serves every operation
/// that takes a resource ARN. The sentence the model documents on the error SHAPE ("The
/// input parameters for this request failed validation.") describes the error class, and
/// the error carries no per-member field, so the message is the only detail the client has
/// about which value was refused — the same reason
/// [`super::rulesets::target_arn_not_a_dataset_message`] states its member too.
#[must_use]
pub fn resource_arn_not_a_resource_message(member: &str) -> String {
    format!("{member} must be the Amazon Resource Name of a DataBrew resource.")
}

impl ComAmazonawsDatabrewAwsgluedatabrewState {
    /// The tag map of the resource `addressed` names, or `None` when this account holds no
    /// resource of that kind under that name.
    ///
    /// The map is the resource's own — the one its create stored and its read reports — so
    /// a tag listing and a resource read can never disagree about what a resource is
    /// tagged with.
    pub fn tags_of(&self, addressed: &AddressedResource<'_>) -> Option<&BTreeMap<String, String>> {
        match addressed.kind {
            ResourceKind::Dataset => self.datasets.get(addressed.name).map(|held| &held.tags),
            ResourceKind::Job => self.jobs.get(addressed.name).map(|held| &held.tags),
            ResourceKind::Project => self.projects.get(addressed.name).map(|held| &held.tags),
            ResourceKind::Recipe => self.recipes.get(addressed.name).map(|held| &held.tags),
            ResourceKind::Ruleset => self.rulesets.get(addressed.name).map(|held| &held.tags),
            ResourceKind::Schedule => self.schedules.get(addressed.name).map(|held| &held.tags),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind's ARN reads back as that kind and the name it was minted for, in both the
    /// Region the ARN names and in another one, and in both resource forms AWS writes.
    #[test]
    fn every_kind_reads_back_out_of_the_arn_its_create_mints() {
        for kind in EVERY_RESOURCE_KIND {
            let minted = super::super::resource_arn("us-east-1", kind.arn_resource_type(), "orders");
            let read = addressed_resource(&minted);
            assert_eq!(
                read,
                Some(AddressedResource {
                    kind,
                    name: "orders"
                }),
                "case {kind:?}: expected the minted ARN {minted} to address that kind's \
                 resource, got {read:?}"
            );

            let colon_form = minted.replacen(
                &format!("{}/", kind.arn_resource_type()),
                &format!("{}:", kind.arn_resource_type()),
                1,
            );
            let read = addressed_resource(&colon_form);
            assert_eq!(
                read,
                Some(AddressedResource {
                    kind,
                    name: "orders"
                }),
                "case {kind:?}: expected the colon form {colon_form} to address the same \
                 resource, got {read:?}"
            );
        }
    }

    /// A value that addresses nothing in this service's namespace reads back as no
    /// resource: rows differ along WHAT about the value addresses nothing — the vendor,
    /// the resource type, the name, the ARN form itself.
    #[test]
    fn a_value_that_addresses_no_databrew_resource_reads_back_as_none() {
        let cases = [
            ("another vendor's resource", "arn:aws:s3:::brew-bucket/orders.csv"),
            (
                "an IAM role, which is no DataBrew resource",
                "arn:aws:iam::000000000000:role/brew",
            ),
            (
                "a DataBrew ARN of a resource type DataBrew mints none of",
                "arn:aws:databrew:us-east-1:000000000000:workspace/orders",
            ),
            (
                "a DataBrew ARN carrying a type but no name",
                "arn:aws:databrew:us-east-1:000000000000:dataset/",
            ),
            (
                "a DataBrew ARN whose resource field names no type",
                "arn:aws:databrew:us-east-1:000000000000:/orders",
            ),
            ("no ARN at all", "totally-not-an-arn-but-long-enough"),
            ("the vendor field left empty", "arn:aws::us-east-1:000000000000:dataset/orders"),
        ];

        for (case, value) in cases {
            let read = addressed_resource(value);
            assert!(
                read.is_none(),
                "case {case:?}: expected {value} to address no DataBrew resource, got {read:?}"
            );
        }
    }
}
