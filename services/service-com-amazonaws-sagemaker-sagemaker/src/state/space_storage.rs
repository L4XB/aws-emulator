// SPDX-License-Identifier: CC0-1.0

//! The STORAGE a Studio space is provisioned with: the EBS volume behind
//! `SpaceSettings$SpaceStorageSettings`, as the service RESOLVES it.
//!
//! `SpaceStorageSettings` is "the storage settings for a space" and carries
//! `EbsStorageSettings$EbsVolumeSizeInGb`, "the size of an EBS storage volume for a space" —
//! a space ALWAYS has one, because that volume is what its apps run on. So a space carries a
//! size whether or not its create named one, and every reader of the space reports the size
//! it carries: `DescribeSpace` inside `SpaceSettings`, and `ListSpaces` inside each summary's
//! `SpaceSettingsSummary`.
//!
//! Which size a create that named none gets is what the DEFAULTS above the space say. The
//! model names them in two places, each "a collection of default EBS storage settings that
//! apply to spaces created within a domain or user profile"
//! ([`DefaultEbsStorageSettings$DefaultEbsVolumeSizeInGb`], "the default size of the EBS
//! storage volume for a space"):
//!
//! * the OWNER user profile's `UserSettings$SpaceStorageSettings`, which applies to the
//!   spaces that profile creates, and
//! * the domain's `DefaultSpaceSettings$SpaceStorageSettings`, which applies to the spaces of
//!   the domain.
//!
//! The nearer default wins — the profile's over the domain's — and a space whose create named
//! a size of its own keeps that. Where nothing named one, the volume is the smallest the
//! model admits ([`SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB`]).
//!
//! Resolved ONCE on the write path, like the domain's own resolved settings
//! ([`resolved_default_user_settings`]), so two readers of one space cannot report two sizes
//! and nothing is re-decided on a read.

use crate::ops::types::{
    DefaultSpaceSettings, EbsStorageSettings, SpaceSettings, SpaceStorageSettings, UserSettings,
};

/// The smallest EBS volume a space may be given, which is also the one it gets when neither
/// its own create nor the defaults above it name a size.
///
/// `SpaceEbsVolumeSizeInGb` — the shape BOTH the space's own `EbsVolumeSizeInGb` and the
/// defaults' `DefaultEbsVolumeSizeInGb` target — is modelled `range 5..16384`, so this is
/// that range's floor: the least storage the model admits provisioning for a space.
pub const SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB: i32 = 5;

/// The EBS volume size that applies to a space of this domain created by this owner, i.e.
/// what a create that named none gets.
///
/// The nearer default wins: the owner user profile's own setting, then the domain's, then the
/// floor. `owner_user_settings` is `None` for a space with no owner profile to inherit from —
/// a shared space of the domain — and for one whose named owner carries no storage settings.
#[must_use]
pub fn default_space_ebs_volume_size_in_gb(
    owner_user_settings: Option<&UserSettings>,
    default_space_settings: Option<&DefaultSpaceSettings>,
) -> i32 {
    let from_owner = owner_user_settings.and_then(|settings| settings.space_storage_settings.as_ref());
    let from_domain = default_space_settings.and_then(|settings| settings.space_storage_settings.as_ref());
    from_owner
        .or(from_domain)
        .and_then(|storage| storage.default_ebs_storage_settings.as_ref())
        .map_or(SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB, |ebs| {
            ebs.default_ebs_volume_size_in_gb
        })
}

/// A space's `SpaceSettings` as the service RESOLVES them, i.e. what every reader of the
/// space reports: the settings the create carried, with the storage the space is provisioned
/// with filled in.
///
/// `ebs_volume_size_in_gb` is the size that applies where the create named none
/// ([`default_space_ebs_volume_size_in_gb`]). Every value the request DID carry is kept
/// exactly as it was sent — a create that named its own size keeps it, and one that named
/// `SpaceStorageSettings` without the EBS collection inside it has only that gap filled.
#[must_use]
pub fn resolved_space_settings(
    settings: Option<SpaceSettings>,
    ebs_volume_size_in_gb: i32,
) -> SpaceSettings {
    let mut settings = settings.unwrap_or_default();
    settings
        .space_storage_settings
        .get_or_insert_with(SpaceStorageSettings::default)
        .ebs_storage_settings
        .get_or_insert(EbsStorageSettings {
            ebs_volume_size_in_gb,
        });
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{DefaultEbsStorageSettings, DefaultSpaceStorageSettings};

    /// The defaults carrying `size` as the volume size spaces inherit.
    fn defaults(size: i32) -> DefaultSpaceStorageSettings {
        DefaultSpaceStorageSettings {
            default_ebs_storage_settings: Some(DefaultEbsStorageSettings {
                default_ebs_volume_size_in_gb: size,
                // "The maximum size of the EBS storage volume for a space", which bounds
                // what a space may be resized to rather than what it starts with.
                maximum_ebs_volume_size_in_gb: 16_384,
            }),
        }
    }

    /// RULE: the nearer default wins — the owner profile's setting over the domain's — and a
    /// space with neither gets the smallest volume the model admits.
    #[test]
    fn the_nearest_default_decides_a_spaces_volume() {
        // Sizes at the modelled extremes of `SpaceEbsVolumeSizeInGb` (`range 5..16384`) and
        // one in between, none of them the floor, so each case shows WHICH default was read.
        for (case, owner, domain, expected) in [
            ("neither", None, None, SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB),
            ("the domain's only", None, Some(defaults(100)), 100),
            ("the owner's only", Some(defaults(16_384)), None, 16_384),
            (
                "both, the owner's nearer",
                Some(defaults(7)),
                Some(defaults(100)),
                7,
            ),
            (
                "the owner carries settings with no EBS collection",
                Some(DefaultSpaceStorageSettings::default()),
                Some(defaults(100)),
                SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB,
            ),
        ] {
            let owner_settings = owner.map(|storage| UserSettings {
                space_storage_settings: Some(storage),
                ..UserSettings::default()
            });
            let domain_settings = domain.map(|storage| DefaultSpaceSettings {
                space_storage_settings: Some(storage),
                ..DefaultSpaceSettings::default()
            });
            let resolved = default_space_ebs_volume_size_in_gb(
                owner_settings.as_ref(),
                domain_settings.as_ref(),
            );
            assert!(
                resolved == expected,
                "case {case:?}: expected {expected} GiB, got {resolved}"
            );
        }
    }

    /// RULE: the resolved settings always carry a volume size, and a size the create named is
    /// never overwritten.
    #[test]
    fn every_space_carries_a_volume_size() {
        let named = |size: i32| SpaceSettings {
            space_storage_settings: Some(SpaceStorageSettings {
                ebs_storage_settings: Some(EbsStorageSettings {
                    ebs_volume_size_in_gb: size,
                }),
            }),
            ..SpaceSettings::default()
        };
        for (case, settings, default_size, expected) in [
            ("no settings at all", None, 5, 5),
            (
                "settings without storage",
                Some(SpaceSettings {
                    app_type: Some("JupyterLab".to_string()),
                    ..SpaceSettings::default()
                }),
                30,
                30,
            ),
            (
                "storage without the EBS collection",
                Some(SpaceSettings {
                    space_storage_settings: Some(SpaceStorageSettings::default()),
                    ..SpaceSettings::default()
                }),
                16_384,
                16_384,
            ),
            ("a size of its own", Some(named(120)), 30, 120),
            (
                "a size of its own at the modelled floor",
                Some(named(SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB)),
                30,
                SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB,
            ),
        ] {
            let resolved = resolved_space_settings(settings, default_size);
            let size = resolved
                .space_storage_settings
                .as_ref()
                .and_then(|storage| storage.ebs_storage_settings.as_ref())
                .map(|ebs| ebs.ebs_volume_size_in_gb);
            assert!(
                size == Some(expected),
                "case {case:?}: expected {expected} GiB, got {size:?}"
            );
        }
    }
}
