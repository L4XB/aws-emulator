// SPDX-License-Identifier: CC0-1.0

//! The license-asset-group slice of this service's state: the resource
//! `CreateLicenseAssetGroup` mints, `GetLicenseAssetGroup` reports and
//! `DeleteLicenseAssetGroup` deletes.
//!
//! A **license asset group** is a named set of configurations that is ASSOCIATED WITH
//! one or more license asset rulesets: `AssociatedLicenseAssetRulesetARNs` is
//! `@required` on both the create and the update
//! (`smithy_query(query="operation",operation="CreateLicenseAssetGroup")`), so a group
//! always names at least the rulesets it was created against. That association is the
//! one this module exists for: a ruleset a stored group names is IN USE, and the
//! lifecycle of the ruleset is subordinate to it
//! ([`ComAmazonawsLicensemanagerAwslicensemanagerState::asset_ruleset_is_grouped`]).
//!
//! The group is stored exactly once, keyed by its ARN, beside the `ClientToken` the
//! request that minted it carried, so a repeat of that request reports the same group
//! instead of minting a second one — the same shape the license, the grant, the
//! license configuration and the ruleset are held in.
//!
//! A group a delete has accepted is DROPPED, like the ruleset beside it: the delete
//! answers the terminal `DELETED` status
//! (`smithy_query(query="shape",shape="LicenseAssetGroupStatus")`) and the record goes
//! with it, so the next read of that ARN resolves nothing and the rulesets the group
//! was associated with are free again.

use crate::ops::types::{
    LicenseAssetGroup, LicenseAssetGroupConfiguration, LicenseAssetGroupProperty, Tag,
};

use super::{
    list_rejection, tag_list_rejection, text_rejection,
    ComAmazonawsLicensemanagerAwslicensemanagerState, ARN_SERVICE, MAX_COLLECTION_ENTRIES,
};

/// The resource portion a license-asset-group ARN carries before its id, so a
/// generated ARN reads
/// `arn:aws:license-manager:<region>:<account>:license-asset-group:<32 hex>` — the
/// Region-carrying shape the regional resources of this service use
/// (`smithy_query(query="doc",shape="TagResourceRequest",member="ResourceArn")` spells
/// a license configuration and a report generator that way), with the group's own
/// resource word, and with the UNPREFIXED id a license-asset resource is identified by
/// ([`super::ASSET_ID_HEX_LEN`]).
pub const ASSET_GROUP_ARN_RESOURCE_PREFIX: &str = "license-asset-group:";

/// How many license asset groups this emulator holds at once, matching the bound on
/// the other resources this store keeps: every map in it is finite, so no sequence of
/// accepted requests can grow one without end.
pub const MAX_ASSET_GROUPS: usize = 500;

/// The status a group carries from the moment `CreateLicenseAssetGroup` mints it.
///
/// A created group is usable at once — the modelled statuses are `ACTIVE`, `DISABLED`
/// and `DELETED` with no transient one among them
/// (`smithy_query(query="shape",shape="LicenseAssetGroupStatus")`) — so it is created
/// in this terminal status and owes the clock no transition.
pub const ASSET_GROUP_STATUS_ACTIVE: &str = "ACTIVE";

/// The status a group an `UpdateLicenseAssetGroup` has disabled carries: the second
/// of the two statuses that update may set
/// (`smithy_query(query="doc",shape="UpdateLicenseAssetGroupRequest",member="Status")`).
pub const ASSET_GROUP_STATUS_DISABLED: &str = "DISABLED";

/// The status `DeleteLicenseAssetGroup` answers with: the terminal value the same
/// enum declares for a group that has been deleted.
pub const ASSET_GROUP_STATUS_DELETED: &str = "DELETED";

/// The statuses an `UpdateLicenseAssetGroup` may move a group to.
///
/// `LicenseAssetGroupStatus` declares three values, but the update's own `Status`
/// member documents only two of them as possible
/// (`smithy_query(query="doc",shape="UpdateLicenseAssetGroupRequest",member="Status")`):
/// the terminal `DELETED` belongs to the delete, which drops the record rather than
/// moving it, so an update naming it is refused.
pub const ASSET_GROUP_UPDATE_STATUS_VALUES: &[&str] =
    &[ASSET_GROUP_STATUS_ACTIVE, ASSET_GROUP_STATUS_DISABLED];

/// The fixed text of the refusal an `UpdateLicenseAssetGroup` naming other usage
/// dimensions than the stored group holds is answered with: License Manager phrases the
/// rule around the existing product and then enumerates what is permitted, so the
/// sentence ends in the separator the stored group's own dimensions follow
/// ([`asset_group_usage_dimension_message`] appends them).
pub const ASSET_GROUP_USAGE_DIMENSION_PREFIX: &str =
    "Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: ";

/// How this service refuses an `UpdateLicenseAssetGroup` that would change the usage
/// dimensions the group was created against.
///
/// The fixed text is [`ASSET_GROUP_USAGE_DIMENSION_PREFIX`]; the variable part is the
/// set of dimensions the STORED group allows, read from its own
/// `LicenseAssetGroupConfigurations[].UsageDimension` and never from the request that
/// was refused, so a caller is told which dimensions it may resubmit with. The
/// dimensions are listed in the order the group holds them, each named once — the
/// enumeration is the SET of permitted dimensions, the same set the comparison in
/// [`usage_dimensions_differ`] is made over — and a configuration carrying no dimension
/// names nothing, because `UsageDimension` is optional
/// (`smithy_query(query="shape",shape="LicenseAssetGroupConfiguration")`).
pub fn asset_group_usage_dimension_message(stored: &[LicenseAssetGroupConfiguration]) -> String {
    let mut allowed: Vec<&str> = Vec::new();
    for dimension in stored
        .iter()
        .filter_map(|configuration| configuration.usage_dimension.as_deref())
    {
        if !allowed.contains(&dimension) {
            allowed.push(dimension);
        }
    }
    format!(
        "{ASSET_GROUP_USAGE_DIMENSION_PREFIX}{}",
        allowed.join(ASSET_GROUP_USAGE_DIMENSION_SEPARATOR)
    )
}

/// What separates two dimensions in the enumeration
/// [`asset_group_usage_dimension_message`] ends with: the comma-and-space this service
/// lists several values of one member with. The one recorded refusal of this rule
/// carries a group of a single dimension, so the separator is this service's spelling
/// of a list rather than text AWS publishes.
const ASSET_GROUP_USAGE_DIMENSION_SEPARATOR: &str = ", ";

/// How this service refuses an `UpdateLicenseAssetGroup` that would change which
/// license asset rulesets the group is associated with.
///
/// Fully fixed text, in the shape of the sentence beside it: the association is settled
/// by the create, so what a caller can act on is that the member must repeat the
/// rulesets the group already names.
pub const ASSET_GROUP_ASSOCIATION_MESSAGE: &str =
    "LicenseAssetGroup AssociatedLicenseAssetRulesetARNs cannot be updated.";

/// The Smithy name of the member the rulesets a group is associated with arrive at, as
/// the create and the update both declare it
/// (`smithy_query(query="operation",operation="UpdateLicenseAssetGroup")`).
pub const ASSOCIATED_RULESETS_MEMBER: &str = "AssociatedLicenseAssetRulesetARNs";

/// The fewest license asset rulesets a group may be associated with.
///
/// `LicenseAssetRulesetArnList` publishes no `@length` of its own
/// (`smithy_query(query="shape",shape="LicenseAssetRulesetArnList")`), so this floor is
/// the SERVICE's and lives here: the association is what the resource is for and the
/// member is `@required` on both the create and the update, so a request that carries
/// it empty names no ruleset at all and is refused rather than stored.
pub const MIN_ASSOCIATED_RULESETS: usize = 1;

/// How this service refuses a list member carried EMPTY where it requires at least
/// `min` entries: the constraint report a value outside a length floor is refused with,
/// over the empty collection the request carried.
///
/// Every part of it comes from the shared spelling of one, so this report cannot drift
/// from the ones the framework's own walk writes: the member's lowerCamel path from the
/// framework's path speller, the quoted collection from
/// [`::service_common::validation::rendered_list`], the `Member must …` requirement
/// from [`::service_common::validation_message::requirement`] and the envelope from
/// [`::service_common::validation_message::envelope_over`]. `member` is the member's
/// Smithy name, cased into the path here.
///
/// Only the EMPTY collection is stated: a floor this service enforces at one is broken
/// by no other size, and a larger list has elements this sentence does not carry.
pub fn empty_list_constraint_message(member: &str, min: usize) -> String {
    let clause = ::service_common::validation_message::collection_clause(
        &::aws_smithy_schema_server::constraints::path::member(member),
        Some(&::service_common::validation::rendered_list(&[])),
        &::service_common::validation_message::requirement(
            ::smithy_server_runtime::ViolationKind::MinLength(
                i64::try_from(min).unwrap_or(i64::MAX),
            ),
        ),
    );
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
        .unwrap_or(clause)
}

/// How `DeleteLicenseAssetRuleset` refuses a ruleset a stored license asset group
/// still names.
///
/// Fully fixed text: the sentence interpolates nothing — not the ruleset's ARN, not
/// its name and not how many groups hold it — because what a caller can act on is that
/// the ruleset is still associated at all.
pub const ASSET_RULESET_GROUPED_MESSAGE: &str = "LicenseAssetRuleset is currently associated with at least one LicenseAssetGroup and cannot be deleted.";

/// How `GetLicenseAssetGroup` refuses a `LicenseAssetGroupArn` that resolves to no
/// stored group — one that was deleted, or never created.
///
/// Fully fixed text, in the shape the sibling resource's read states its own
/// ([`super::INVALID_ASSET_RULESET_ARN_MESSAGE`]): the sentence interpolates nothing,
/// so it names neither the ARN the request carried nor the group's own name.
pub const INVALID_ASSET_GROUP_ARN_MESSAGE: &str = "Invalid LicenseAssetGroup Arn.";

/// One license asset group, as this service stores it.
///
/// Every member a create request carries is held here, plus the identity the service
/// mints for it and the status it carries, so a read answers from the record rather
/// than from the request that made it.
#[derive(Debug, Clone)]
pub struct StoredAssetGroup {
    /// The minted 32-hex id, the last segment of [`Self::arn`].
    pub id: String,
    /// The group's ARN: the key this record is stored under.
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The configurations the group carries, in the order the request listed them.
    pub configurations: Vec<LicenseAssetGroupConfiguration>,
    /// The rulesets this group is associated with, in the order the request listed
    /// them. A ruleset named here by a stored group cannot be deleted.
    pub associated_ruleset_arns: Vec<String>,
    /// The properties the group carries, in the order the last write listed them —
    /// EMPTY when none were carried, never absent: the member is a list AWS reports
    /// for every group, so "no properties" is an empty list rather than a missing key.
    pub properties: Vec<LicenseAssetGroupProperty>,
    /// The status this group carries: [`ASSET_GROUP_STATUS_ACTIVE`] from the create
    /// that minted it, until an update moves it.
    pub status: String,
    /// The `ClientToken` of the request that minted this group, so a repeat of it
    /// mints nothing.
    pub client_token: String,
    /// The `ClientToken` of the `UpdateLicenseAssetGroup` this record last accepted,
    /// so the repeat of that request applies nothing a second time. One slot rather
    /// than a growing list: it is the retry of the update in flight that a caller
    /// repeats a token for, and the record stays finite however many updates it takes.
    pub update_client_token: Option<String>,
}

impl StoredAssetGroup {
    /// This group as the modelled read shape, member for member.
    ///
    /// The members this emulator holds nothing for are the ones no call it serves
    /// writes: `StatusMessage` is the prose a status change explains itself with, and
    /// the two analysis instants are written by the resource discovery this emulator
    /// runs none of, so each is reported absent rather than invented.
    pub fn wire(&self) -> LicenseAssetGroup {
        LicenseAssetGroup {
            name: self.name.clone(),
            description: self.description.clone(),
            license_asset_group_configurations: Some(self.configurations.clone()),
            associated_license_asset_ruleset_ar_ns: self.associated_ruleset_arns.clone(),
            // Always a list, empty for a group that carries no properties: a reader
            // that iterates the member finds it present either way.
            properties: Some(self.properties.clone()),
            license_asset_group_arn: self.arn.clone(),
            status: self.status.clone(),
            status_message: None,
            latest_usage_analysis_time: None,
            latest_resource_discovery_time: None,
        }
    }
}

/// The ARN of the license asset group `id` in `region`.
pub fn asset_group_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{ASSET_GROUP_ARN_RESOURCE_PREFIX}{id}"),
    )
}

/// Whether `arn` is spelled like a license-asset-group ARN this service mints: one
/// whose resource part is [`ASSET_GROUP_ARN_RESOURCE_PREFIX`] followed by the
/// unprefixed hex id a license-asset resource carries ([`super::is_asset_id`]).
///
/// It says nothing about whether the store HOLDS one — that is
/// [`ComAmazonawsLicensemanagerAwslicensemanagerState::asset_group`]'s answer, and it
/// is the store that every handler asks: text this service hands a caller and reads
/// back is resolved against the record, never against its spelling.
pub fn is_asset_group_arn(arn: &str) -> bool {
    arn.starts_with("arn:")
        && arn
            .split_once(ASSET_GROUP_ARN_RESOURCE_PREFIX)
            .is_some_and(|(_, id)| super::is_asset_id(id))
}

/// The members a group-writing request persists, borrowed for validation.
#[derive(Debug)]
pub struct AssetGroupInput<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub configurations: &'a [LicenseAssetGroupConfiguration],
    pub associated_ruleset_arns: &'a [String],
    pub properties: Option<&'a [LicenseAssetGroupProperty]>,
    pub tags: Option<&'a [Tag]>,
}

/// Why the group body `input` carries is unacceptable, or `None` when every member of
/// it fits the store.
///
/// The modelled constraints — the length of `Name` and `Description`, and the ARN
/// grammar of every entry of `AssociatedLicenseAssetRulesetARNs` — are refused before
/// any handler runs. What is left is this service's own: the size of the lists the
/// request carries and the length of the strings inside them.
pub fn asset_group_input_rejection(input: &AssetGroupInput<'_>) -> Option<String> {
    text_rejection("Name", input.name)
        .or_else(|| text_rejection("Description", input.description))
        .or_else(|| {
            list_rejection(
                "LicenseAssetGroupConfigurations",
                input.configurations.len(),
                MAX_COLLECTION_ENTRIES,
            )
        })
        .or_else(|| {
            input.configurations.iter().find_map(|configuration| {
                text_rejection(
                    "a LicenseAssetGroupConfiguration's UsageDimension",
                    configuration.usage_dimension.as_deref(),
                )
            })
        })
        .or_else(|| {
            list_rejection(
                "AssociatedLicenseAssetRulesetARNs",
                input.associated_ruleset_arns.len(),
                MAX_COLLECTION_ENTRIES,
            )
        })
        .or_else(|| input.properties.and_then(properties_rejection))
        .or_else(|| input.tags.and_then(tag_list_rejection))
}

/// The members an accepted `UpdateLicenseAssetGroup` writes onto a stored group.
///
/// Every member the update may change is here, each owned, so the write itself is a
/// single pass over the record. `None` is a member the request did not carry, which
/// keeps its stored value; `AssociatedLicenseAssetRulesetARNs` is `@required` on the
/// update (`smithy_query(query="operation",operation="UpdateLicenseAssetGroup")`), so
/// it always arrives and always replaces the stored list.
#[derive(Debug)]
pub struct AssetGroupUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub configurations: Option<Vec<LicenseAssetGroupConfiguration>>,
    pub associated_ruleset_arns: Vec<String>,
    /// The properties the group is to carry from now on: the list REPLACES the stored
    /// one wholesale, so a key the request omits is gone from the group.
    pub properties: Option<Vec<LicenseAssetGroupProperty>>,
    pub status: Option<String>,
    /// The `ClientToken` the update arrived with, recorded on the record it changes.
    pub client_token: String,
}

/// The usage dimensions `configurations` name, in one order, so two configuration
/// lists can be compared as the SET of dimensions they state.
///
/// `UsageDimension` is the only member a `LicenseAssetGroupConfiguration` carries
/// (`smithy_query(query="shape",shape="LicenseAssetGroupConfiguration")`), and it is
/// optional, so a configuration that states none is compared as the absence it is
/// rather than dropped.
fn usage_dimensions(configurations: &[LicenseAssetGroupConfiguration]) -> Vec<Option<&str>> {
    let mut dimensions: Vec<Option<&str>> = configurations
        .iter()
        .map(|configuration| configuration.usage_dimension.as_deref())
        .collect();
    dimensions.sort_unstable();
    dimensions
}

/// Whether `requested` states usage dimensions other than the ones `stored` holds —
/// the change a stored group does not accept.
///
/// The comparison is over the dimensions themselves and not over the order a request
/// happened to list them in, so repeating a group's own configurations in any order is
/// no change at all.
pub fn usage_dimensions_differ(
    stored: &[LicenseAssetGroupConfiguration],
    requested: &[LicenseAssetGroupConfiguration],
) -> bool {
    usage_dimensions(stored) != usage_dimensions(requested)
}

/// Whether `requested` names rulesets other than the ones `stored` is associated with
/// — the change a stored group does not accept.
///
/// Compared as the SET of rulesets rather than as the list a request happened to order
/// them in, so repeating a group's own association in any order is no change at all.
pub fn associations_differ(stored: &[String], requested: &[String]) -> bool {
    fn sorted(arns: &[String]) -> Vec<&str> {
        let mut arns: Vec<&str> = arns.iter().map(String::as_str).collect();
        arns.sort_unstable();
        arns
    }
    sorted(stored) != sorted(requested)
}

/// Why the properties a group carries are unacceptable, or `None` when all of them
/// fit.
fn properties_rejection(properties: &[LicenseAssetGroupProperty]) -> Option<String> {
    list_rejection("Properties", properties.len(), MAX_COLLECTION_ENTRIES).or_else(|| {
        properties.iter().find_map(|property| {
            text_rejection("a property Key", Some(&property.key))
                .or_else(|| text_rejection("a property Value", Some(&property.value)))
        })
    })
}

impl ComAmazonawsLicensemanagerAwslicensemanagerState {
    /// The license asset group `arn` names, for a reporting operation.
    pub fn asset_group(&self, arn: &str) -> Option<&StoredAssetGroup> {
        self.asset_groups.get(arn)
    }

    /// The group the request carrying `client_token` minted, or `None` when no
    /// accepted `CreateLicenseAssetGroup` has carried it. This is what makes the
    /// repeat of a create idempotent: the second call reports this record and mints
    /// nothing.
    pub fn asset_group_for_client_token(&self, client_token: &str) -> Option<&StoredAssetGroup> {
        let arn = self.asset_group_client_tokens.get(client_token)?;
        self.asset_groups.get(arn)
    }

    /// Store a newly minted group, with the `ClientToken` it was minted under,
    /// refusing it — and changing nothing — when the store already holds
    /// [`MAX_ASSET_GROUPS`] or already holds a group under this ARN.
    ///
    /// The bound is enforced HERE, at the growth site, like every other store bound in
    /// this module, so no handler can grow the store past it by forgetting a pre-check,
    /// and an ARN collision can never silently replace a stored group. `false` means
    /// nothing was stored.
    #[must_use]
    pub fn insert_asset_group(&mut self, group: StoredAssetGroup) -> bool {
        if self.asset_groups.len() >= MAX_ASSET_GROUPS
            || self.asset_groups.contains_key(&group.arn)
        {
            return false;
        }
        // The token map is written only here, so it can never name an ARN the store
        // does not hold.
        if !group.client_token.is_empty() {
            self.asset_group_client_tokens
                .insert(group.client_token.clone(), group.arn.clone());
        }
        self.asset_groups.insert(group.arn.clone(), group);
        true
    }

    /// Apply an accepted `UpdateLicenseAssetGroup` to the stored group `arn` names,
    /// answering the status the group carries afterwards. `None` when no stored group
    /// is held under that ARN, in which case nothing changed.
    ///
    /// The identity stays exactly as the create minted it — the ARN this record is
    /// keyed by, its id, and the `ClientToken` it was minted under — so every handle a
    /// client holds keeps naming this group, and the next read reports what the update
    /// wrote for every member it carried. A member the request omits keeps its stored
    /// value; `Properties` and `AssociatedLicenseAssetRulesetARNs` replace their stored
    /// lists wholesale, because each is the whole set the group is to carry rather than
    /// an addition to it.
    ///
    /// The repeat of an update already applied under the same `ClientToken` writes
    /// nothing and reports the status the group already carries, the way a repeated
    /// create reports the group it already minted.
    pub fn update_asset_group(&mut self, arn: &str, update: AssetGroupUpdate) -> Option<String> {
        let group = self.asset_groups.get_mut(arn)?;
        if !update.client_token.is_empty()
            && group.update_client_token.as_deref() == Some(update.client_token.as_str())
        {
            return Some(group.status.clone());
        }
        if let Some(name) = update.name {
            group.name = name;
        }
        if let Some(description) = update.description {
            group.description = Some(description);
        }
        if let Some(configurations) = update.configurations {
            group.configurations = configurations;
        }
        group.associated_ruleset_arns = update.associated_ruleset_arns;
        if let Some(properties) = update.properties {
            group.properties = properties;
        }
        if let Some(status) = update.status {
            group.status = status;
        }
        group.update_client_token =
            (!update.client_token.is_empty()).then_some(update.client_token);
        Some(group.status.clone())
    }

    /// Remove the group `arn` names, with its tags and the client token it was minted
    /// under. `None` when nothing matched.
    ///    ///
    /// What the removal gives up is the group's ASSOCIATIONS: every ruleset it named
    /// becomes deletable again, which is what makes the ordinary teardown order —
    /// delete the group, then the rulesets it held — work.
    pub fn remove_asset_group(&mut self, arn: &str) -> Option<StoredAssetGroup> {
        let group = self.asset_groups.remove(arn)?;
        self.tags.remove(arn);
        self.asset_group_client_tokens
            .retain(|_, minted| minted != arn);
        Some(group)
    }

    /// Whether any stored license asset group names the ruleset `ruleset_arn`.
    ///
    /// This is the referential integrity `DeleteLicenseAssetRuleset` is gated on: a
    /// ruleset an association points at cannot be deleted, so no group is ever left
    /// naming a ruleset that is gone.
    pub fn asset_ruleset_is_grouped(&self, ruleset_arn: &str) -> bool {
        self.asset_groups.values().any(|group| {
            group
                .associated_ruleset_arns
                .iter()
                .any(|associated| associated == ruleset_arn)
        })
    }

    /// An unprefixed 32-hex id ([`super::is_asset_id`]) no stored group is using.
    pub fn fresh_asset_group_id(&mut self) -> String {
        let groups = &self.asset_groups;
        super::fresh_asset_id(&mut self.id_counter, groups.len(), |candidate| {
            groups.keys().any(|arn| arn.ends_with(candidate))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample id of the form this service mints a group id in, for a spelling the
    /// test varies one part of at a time. It carries hex LETTERS as well as digits, so
    /// a case that changes the alphabet changes the id.
    fn sample_id() -> String {
        format!("{:032x}", 0x1a2b_3c4d_5e6f_u64)
    }

    /// What this service mints is what it recognises: a minted group ARN is spelled
    /// like one, and text that differs from it in any one part of the resource — the
    /// resource word, the id's form, its width or its alphabet — is not.
    #[test]
    fn a_minted_group_arn_is_the_only_spelling_recognised_as_one() {
        let minted = asset_group_arn("us-west-2", &sample_id());
        let cases: [(&str, String, bool); 9] = [
            ("the minted ARN", minted.clone(), true),
            (
                "another Region's minted ARN",
                asset_group_arn("eu-west-1", &sample_id()),
                true,
            ),
            (
                "a Region-less minted ARN",
                asset_group_arn("", &sample_id()),
                true,
            ),
            (
                "a ruleset's resource word",
                minted.replace("license-asset-group", "license-asset-ruleset"),
                false,
            ),
            (
                "a UUID instead of this service's unprefixed resource id",
                asset_group_arn("us-west-2", "0189b4ff-7c2e-4b1a-9f3d-2c6a8e5d4b31"),
                false,
            ),
            (
                "a kind prefix before the id",
                asset_group_arn("us-west-2", &format!("lag-{}", sample_id())),
                false,
            ),
            (
                "an id one character short",
                minted[..minted.len() - 1].to_string(),
                false,
            ),
            (
                "an id outside the hex alphabet",
                format!("{}z", &minted[..minted.len() - 1]),
                false,
            ),
            (
                "an id in upper-case hex",
                asset_group_arn("us-west-2", &sample_id().to_uppercase()),
                false,
            ),
        ];

        for (case, arn, expected) in cases {
            assert_eq!(
                is_asset_group_arn(&arn),
                expected,
                "case {case:?}: expected is_asset_group_arn({arn:?}) to be {expected}, got {}",
                is_asset_group_arn(&arn)
            );
        }
    }
}
