// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 integration with AWS Organizations in one Region: whether the account has
//! turned it on, which of its features are enabled there, and the organization path an AMI
//! created while image organization path stamping is on records.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.
//!
//! The integration is an account setting OF A REGION, at two levels: the integration itself —
//! "enables the Amazon EC2 integration with Amazon Web Services Organizations for your
//! organization in the specified Amazon Web Services Region"
//! (`EnableAwsOrganizationsManagement`) — and each feature under it, "feature enablement is
//! per Region, so enable the feature in each Region where you want it to apply"
//! (`EnableAwsOrganizationsFeature`). So the store keys both by the Region of the request that
//! set them ([`request_region`]), the way [`super::image_block_public_access_and_metadata_defaults`]
//! keys the other account-level settings of a Region, and the two levels are held in ONE map:
//! a Region with no entry has the integration off, and the entry holds exactly the features
//! enabled there. "No feature is enabled by default" (`EnableAwsOrganizationsManagement`), so
//! that entry starts empty unless the enable named features to turn on with it.
//!
//! The ORGANIZATION itself is not EC2's resource: AWS Organizations owns it, so the path a
//! stamp records is READ from that service over the emulator's in-process callback and cached
//! nowhere here — the same hop, and the same one construction of that client
//! ([`::service_common::organizations_client`]), that [`super::capacity_manager_organization`]
//! asks whether the account is in an organization at all over.

use super::*;
use smithy_server_runtime::OperationContext;

/// `image-organization-path-stamping` — the one member of the modelled
/// `AwsOrganizationsFeature` catalog (the generated
/// [`crate::ops::types::AWS_ORGANIZATIONS_FEATURE_VALUES`]), and the feature that makes EC2
/// record "the organization path of the account that owns the AMI … when the owning account
/// creates the AMI" (`Image$OwnerOrganizationPaths`).
pub const AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING: &str =
    "image-organization-path-stamping";

/// `enabled` — the `AwsOrganizationsFeatureStateValue` member
/// `GetAwsOrganizationsFeatureState` reports for a feature an enable has reached in the Region
/// it asks about.
pub const AWS_ORGANIZATIONS_FEATURE_ENABLED: &str = "enabled";

/// `disabled` — that enum's other member, which is where a feature nothing has enabled in the
/// Region sits: "no feature is enabled by default"
/// (`EnableAwsOrganizationsManagement`), whether or not the integration itself is on there.
pub const AWS_ORGANIZATIONS_FEATURE_DISABLED: &str = "disabled";

/// How many Regions this emulator holds the AWS Organizations integration for.
///
/// CHOSEN, like [`MAX_IMAGE_BLOCK_PUBLIC_ACCESS_REGIONS`] and for the same reason: the Region
/// comes from the caller's SigV4 credential scope, so without a ceiling a caller could turn
/// the integration on in unboundedly many Region names and nothing would ever reclaim the
/// entries. An emulator storage bound, not an AWS-modelled refusal — the enable models no
/// error at all.
pub const MAX_AWS_ORGANIZATIONS_INTEGRATION_REGIONS: usize = MAX_ENCRYPTION_BY_DEFAULT_REGIONS;

/// The [`crate::ops::types::AWS_ORGANIZATIONS_FEATURE_VALUES`] member `requested` names, or
/// `None` when it names none.
///
/// Answering a `&'static str` out of the GENERATED catalog is what keeps request text out of
/// the store, exactly as [`image_block_public_access_mode`] does for its own setting: what is
/// stored is the catalog member, never the string the request carried. One line over
/// [`catalog_member`], this module's shared catalog resolver.
pub fn aws_organizations_feature(requested: &str) -> Option<&'static str> {
    catalog_member(crate::ops::types::AWS_ORGANIZATIONS_FEATURE_VALUES, requested)
}

/// Refuse a change to a feature of an integration the Region has not turned on: HTTP 400
/// `OperationNotPermitted`.
///
/// "You must first turn on the integration with `EnableAwsOrganizationsManagement`"
/// (`EnableAwsOrganizationsFeature`): a feature is part of the integration, so there is
/// nothing to enable it on until the integration is on in that Region. The class is EC2's
/// `OperationNotPermitted` — "the request is well formed … but an attribute on it forbids the
/// action" — which is the code `DisableAwsOrganizationsManagement` documents for its own
/// precondition, so one family answers both of the integration's order-of-operations
/// refusals. The sentence is fixed text: it names neither the Region (the request carries it
/// in its credential scope, not in a member) nor the feature, only what has to happen first.
pub fn aws_organizations_management_not_enabled<E>() -> Scaffolded<E> {
    Scaffolded::operation_not_permitted(
        "The Amazon EC2 integration with Amazon Web Services Organizations is not enabled \
         for this Region. Call EnableAwsOrganizationsManagement first.",
    )
}

/// Refuse a disable of the integration while a feature of it is still enabled: HTTP 400
/// `OperationNotPermitted`.
///
/// "You must first disable every feature of the integration with
/// `DisableAwsOrganizationsFeature`. While any feature is enabled, this operation returns
/// `OperationNotPermitted`" (`DisableAwsOrganizationsManagement`) — the code the operation's
/// own documentation names. Fixed text for the same reason the sentence above is: the refusal
/// is about the order the two calls go in, not about any value of the request.
pub fn aws_organizations_features_still_enabled<E>() -> Scaffolded<E> {
    Scaffolded::operation_not_permitted(
        "The Amazon EC2 integration with Amazon Web Services Organizations still has \
         features enabled for this Region. Call DisableAwsOrganizationsFeature for each \
         enabled feature first.",
    )
}

impl ComAmazonawsEc2Amazonec2State {
    /// Whether the account has turned the EC2 integration with AWS Organizations on in
    /// `region`.
    ///
    /// A pure READ: a Region with no entry has it off, which is where every Region starts, and
    /// the setting has no clock-owed move — the state an enable asks for is the state the next
    /// read reports — so nothing about it changes with time.
    pub fn aws_organizations_management_enabled(&self, region: &str) -> bool {
        self.aws_organizations_integration.contains_key(region)
    }

    /// The state of `feature` in `region`, as the modelled
    /// `AwsOrganizationsFeatureStateValue` [`AWS_ORGANIZATIONS_FEATURE_ENABLED`] /
    /// [`AWS_ORGANIZATIONS_FEATURE_DISABLED`] pair.
    ///
    /// A pure read: a feature the Region holds no entry for, and every feature of a Region
    /// whose integration is off, is `disabled` without anything being stored.
    pub fn aws_organizations_feature_state(&self, region: &str, feature: &str) -> &'static str {
        if self
            .aws_organizations_integration
            .get(region)
            .is_some_and(|enabled| enabled.contains(&feature))
        {
            AWS_ORGANIZATIONS_FEATURE_ENABLED
        } else {
            AWS_ORGANIZATIONS_FEATURE_DISABLED
        }
    }

    /// Whether ANY feature of the integration is enabled in `region` — the question
    /// `DisableAwsOrganizationsManagement` refuses on.
    pub fn aws_organizations_features_enabled(&self, region: &str) -> bool {
        self.aws_organizations_integration
            .get(region)
            .is_some_and(|enabled| !enabled.is_empty())
    }

    /// Turn the integration on in `region` with `features` enabled from the start, and answer
    /// whether it is on there now.
    ///
    /// "To enable image organization path stamping in the same call, pass
    /// `image-organization-path-stamping` in the `Features` parameter"
    /// (`EnableAwsOrganizationsManagement`), and "no feature is enabled by default", so an
    /// enable that names none leaves the Region's features exactly as they were — which for a
    /// Region turning the integration on is none at all. `features` are `&'static str` so only
    /// members of the modelled catalog can be stored ([`aws_organizations_feature`] is what
    /// turns a request's word into one).
    ///
    /// Idempotent: enabling a Region it is already on in keeps the features already enabled
    /// there and adds the ones this call named.
    pub fn enable_aws_organizations_management(
        &mut self,
        region: &str,
        features: &[&'static str],
    ) -> bool {
        self.aws_organizations_integration
            .entry(region.to_string())
            .or_default()
            .extend(features.iter().copied());
        self.aws_organizations_management_enabled(region)
    }

    /// Turn the integration off in `region` and answer whether it is on there now.
    ///
    /// The entry leaves the store, which is where a Region that never had the integration
    /// stands. Every feature has to be disabled before this is called
    /// ([`Self::aws_organizations_features_enabled`] is the gate), so no enabled feature can
    /// leave with it. Idempotent: disabling a Region it was never on in changes nothing.
    pub fn disable_aws_organizations_management(&mut self, region: &str) -> bool {
        self.aws_organizations_integration.remove(region);
        self.aws_organizations_management_enabled(region)
    }

    /// Put `feature` into `enabled` in `region` and answer the state now in effect, read back
    /// off the store rather than echoed.
    ///
    /// Only a Region whose integration is on holds features at all, so a Region with no entry
    /// is left alone: an enable is refused before reaching here
    /// ([`aws_organizations_management_not_enabled`]), and a disable asks for the state such a
    /// Region is already in.
    pub fn set_aws_organizations_feature(
        &mut self,
        region: &str,
        feature: &'static str,
        enabled: bool,
    ) -> &'static str {
        if let Some(features) = self.aws_organizations_integration.get_mut(region) {
            if enabled {
                features.insert(feature);
            } else {
                features.remove(&feature);
            }
        }
        self.aws_organizations_feature_state(region, feature)
    }

    /// Whether turning the integration on in `region` would take the store past
    /// [`MAX_AWS_ORGANIZATIONS_INTEGRATION_REGIONS`].
    ///
    /// A Region the store already holds an entry for costs nothing, so re-enabling one is
    /// never refused.
    pub fn would_exceed_aws_organizations_integration_regions(&self, region: &str) -> bool {
        !self.aws_organizations_integration.contains_key(region)
            && self.aws_organizations_integration.len()
                >= MAX_AWS_ORGANIZATIONS_INTEGRATION_REGIONS
    }

    /// Whether an AMI created in `region` right now records its owner's organization path:
    /// "Amazon EC2 records the path … if the account's organization has image organization
    /// path stamping enabled in that Amazon Web Services Region"
    /// (`Image$OwnerOrganizationPaths`).
    ///
    /// A pure read of the feature's own state, so every writer that creates an AMI asks one
    /// question rather than its own.
    pub fn stamps_image_organization_path(&self, region: &str) -> bool {
        self.aws_organizations_feature_state(
            region,
            AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
        ) == AWS_ORGANIZATIONS_FEATURE_ENABLED
    }
}

/// The organization path of the account this emulator serves, in the form the
/// `aws:PrincipalOrgPaths` condition key uses, or `None` when it has none.
///
/// A READ of another service: "the path starts with the organization ID and the root ID,
/// followed by the organizational units (OUs) from the root down to the account's parent"
/// (`OwnerOrganizationPath$Path`), and AWS Organizations owns every one of those facts. So the
/// organization comes from `DescribeOrganization`, which "retrieves information about the
/// organization that the user's account belongs to", and the root from `ListRoots`, which
/// "lists the roots that are defined in the current organization" — both reads, writing
/// nothing.
///
/// `None` is an account with no path to record: one that belongs to no organization (and an
/// emulator serving no Organizations control plane at all, which holds no organization it
/// could belong to), or one that is not the organization's MANAGEMENT account — the account
/// the path can be completed for here, since it is the account at the root, so its path ends
/// there with no OU of its own to walk down.
pub async fn owning_account_organization_path(ctx: &OperationContext<'_>) -> Option<String> {
    let organizations = ::service_common::organizations_client::organizations_client(
        ctx.callback(),
        ORGANIZATIONS_HOME_REGION,
    );
    let organization = organizations
        .describe_organization()
        .send()
        .await
        .ok()?
        .organization?;
    let organization_id = organization.id?;
    if organization.master_account_id.as_deref() != Some(::engine::emulator_account_id()) {
        return None;
    }
    let root_id = organizations
        .list_roots()
        .send()
        .await
        .ok()?
        .roots?
        .into_iter()
        .next()?
        .id?;
    Some(format!("{organization_id}/{root_id}/"))
}

/// The `OwnerOrganizationPaths` an AMI created in `region` at this moment records, and `None`
/// for one that records none.
///
/// The ONE stamp every writer that CREATES an AMI takes, so no two of them can stamp an image
/// differently: the feature has to be enabled in the Region the AMI is created in
/// ([`ComAmazonawsEc2Amazonec2State::stamps_image_organization_path`]), and the path itself is
/// read from the service that owns the organization
/// ([`owning_account_organization_path`]) — an owner with no path records none. "When present,
/// the list contains one path" (`Image$OwnerOrganizationPaths`).
///
/// The store is locked only to read the feature's state, and released before the hop that
/// awaits, so no caller holds this service's store across the call to another service.
pub async fn image_organization_path_stamp(
    store: &::engine::ServiceState<ComAmazonawsEc2Amazonec2State>,
    ctx: &OperationContext<'_>,
    region: &str,
) -> Option<Vec<crate::ops::types::OwnerOrganizationPath>> {
    if !store.lock().stamps_image_organization_path(region) {
        return None;
    }
    let path = owning_account_organization_path(ctx).await?;
    Some(vec![crate::ops::types::OwnerOrganizationPath {
        path: Some(path),
    }])
}
