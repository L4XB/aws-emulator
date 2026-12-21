// SPDX-License-Identifier: CC0-1.0

//! The custom permissions profiles an account holds: what a create persists, and what
//! every later profile read answers from.
//!
//! A profile belongs to one account and its `CustomPermissionsName` identifies it there
//! — every operation of this resource takes the account as a path label and the name
//! either in the body (the create) or as a second label (the read, the update, the
//! delete) — so the record is keyed by `(AwsAccountId, CustomPermissionsName)`.
//!
//! What the record holds is exactly what the modelled `CustomPermissions` structure
//! reports (`smithy_query(query="shape", shape="CustomPermissions")`): the profile's
//! ARN, its name, the capabilities it sets and the governance configuration it carries.
//! The capability set is stored as the caller submitted it rather than expanded to every
//! capability the model declares, because a capability the request did not name is not
//! part of the profile — the model gives `Capabilities` no defaults.

use super::*;

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The custom permissions profile `aws_account_id` holds under
    /// `custom_permissions_name`, or `None` when no create stored one — the record every
    /// profile read answers from.
    pub fn custom_permissions(
        &self,
        aws_account_id: &str,
        custom_permissions_name: &str,
    ) -> Option<&CustomPermissionsRecord> {
        self.custom_permissions.get(&(
            aws_account_id.to_string(),
            custom_permissions_name.to_string(),
        ))
    }

    /// How many custom permissions profiles `aws_account_id` holds.
    pub fn custom_permissions_count(&self, aws_account_id: &str) -> usize {
        self.custom_permissions
            .keys()
            .filter(|(account, _)| account == aws_account_id)
            .count()
    }
}

/// A stored custom permissions profile: what `CreateCustomPermissions` persisted, which
/// is what every later read of the profile reports.
#[derive(Debug, Clone)]
pub struct CustomPermissionsRecord {
    pub arn: String,
    /// The name that identifies the profile in its account.
    pub custom_permissions_name: String,
    /// The capabilities the profile sets, as the create submitted them — `None` when it
    /// submitted none, which is a profile that sets no capability of its own.
    pub capabilities: Option<Capabilities>,
    /// The governance configuration the profile carries, if the create submitted one.
    pub governance: Option<Governance>,
    /// The tags the create associated with the profile.
    pub tags: Vec<Tag>,
}

impl CustomPermissionsRecord {
    /// This profile as the modelled `CustomPermissions` structure every profile read
    /// reports.
    pub fn to_custom_permissions(&self) -> CustomPermissions {
        CustomPermissions {
            arn: Some(self.arn.clone()),
            custom_permissions_name: Some(self.custom_permissions_name.clone()),
            capabilities: self.capabilities.clone(),
            governance: self.governance.clone(),
        }
    }
}

/// The ARN segment of a custom permissions profile, as [`custom_permissions_arn`] writes
/// it.
pub const CUSTOM_PERMISSIONS_ARN_SEGMENT: &str = "custompermissions";

/// The ARN of a custom permissions profile: `.../custompermissions/<CustomPermissionsName>`.
pub fn custom_permissions_arn(
    region: &str,
    aws_account_id: &str,
    custom_permissions_name: &str,
) -> String {
    quicksight_arn(
        region,
        aws_account_id,
        &format!("{CUSTOM_PERMISSIONS_ARN_SEGMENT}/{custom_permissions_name}"),
    )
}

/// How many custom permissions profiles this emulator holds in all before a create is
/// refused with the modelled `LimitExceededException`.
///
/// Every part of the store key comes from the request — the account id is an
/// `@httpLabel` the caller chooses and the name is a body member — so this ceiling is
/// what bounds the process, in the same way the other creates of this crate bound theirs.
pub const MAX_CUSTOM_PERMISSIONS: usize = 10_000;
