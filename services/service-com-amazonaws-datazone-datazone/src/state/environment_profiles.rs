// SPDX-License-Identifier: CC0-1.0

//! Environment profiles: the stored record of one blueprint-and-account template an
//! environment is created from, and the view every operation that reports one renders it
//! with.
//!
//! An environment profile belongs to a DOMAIN and is addressed with the domain alone
//! (`/v2/domains/{domainIdentifier}/environment-profiles/{identifier}`, smithy_query
//! operation="GetEnvironmentProfile"), so the records are kept in one per-domain map keyed
//! by that `EnvironmentProfileId` and go with the domain when it is deleted.
//!
//! A profile names the BLUEPRINT an environment made from it is provisioned by and the
//! PROJECT that owns it (`environmentBlueprintIdentifier` and `projectIdentifier`, both
//! required on the create), and may name the account and Region such an environment is
//! placed in. The profile carries no status member at all
//! (smithy_query shape="EnvironmentProfileSummary"), so a created profile is settled at once
//! and owes the clock no transition.

use super::date_time;

/// How many environment profiles this emulator stores in ONE domain.
///
/// A CHOSEN ceiling, not a published quota: `CreateEnvironmentProfile` is a caller-driven
/// growth site, so the per-domain map has to be bounded or a create loop grows the
/// emulator's heap without limit. The refusal past it is the
/// `ServiceQuotaExceededException` the operation already models.
pub const MAX_ENVIRONMENT_PROFILES_PER_DOMAIN: usize = 500;

/// One stored environment profile of one domain.
#[derive(Debug, Clone)]
pub struct EnvironmentProfile {
    /// The profile's own `EnvironmentProfileId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    pub name: String,
    pub description: Option<String>,
    /// The blueprint an environment created from this profile is provisioned by — the
    /// `EnvironmentBlueprintId` the create named, which the handler resolves against the
    /// blueprints the domain holds before the profile is stored.
    pub environment_blueprint_id: String,
    /// The project that owns the profile, resolved against the projects the domain holds
    /// the same way.
    pub project_id: String,
    /// The account an environment made from this profile is placed in, absent while the
    /// create named none: a member the caller did not send is not an empty one, and a
    /// report of the profile reproduces that difference.
    pub aws_account_id: Option<String>,
    pub aws_account_region: Option<String>,
    /// The parameters the create carried for the environments this profile describes,
    /// stored exactly as they were sent.
    pub user_parameters: Option<Vec<crate::ops::types::EnvironmentParameter>>,
    pub created_by: String,
    pub created_at_ms: i64,
    /// Moves with every update of the profile; equal to [`Self::created_at_ms`] until
    /// something updates it.
    pub updated_at_ms: i64,
}

impl EnvironmentProfile {
    /// When this profile was created, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `updatedAt` timestamp — its creation until
    /// something changes it, so the member is reported from the moment the profile is
    /// stored.
    #[must_use]
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.updated_at_ms)
    }

    /// This profile as the modelled `EnvironmentProfileSummary` a listing reports it with.
    ///
    /// Every member is read off the stored record, so a listing cannot describe a profile
    /// differently from the read that resolves the same id.
    #[must_use]
    pub fn summary(&self) -> crate::ops::types::EnvironmentProfileSummary {
        crate::ops::types::EnvironmentProfileSummary {
            id: self.id.clone(),
            domain_id: self.domain_id.clone(),
            aws_account_id: self.aws_account_id.clone(),
            aws_account_region: self.aws_account_region.clone(),
            created_by: self.created_by.clone(),
            created_at: Some(self.created_at()),
            updated_at: Some(self.updated_at()),
            name: self.name.clone(),
            description: self.description.clone(),
            environment_blueprint_id: self.environment_blueprint_id.clone(),
            project_id: Some(self.project_id.clone()),
        }
    }
}
