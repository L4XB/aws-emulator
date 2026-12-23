// SPDX-License-Identifier: CC0-1.0

//! Server-assigned Lustre mounts and SSD metadata performance. No file I/O is simulated.

use super::{
    ComAmazonawsFsxAwssimbaapiserviceV20180301State as Store, FileSystemRecord, MAX_FILE_SYSTEMS,
};
use crate::ops::types::UpdateFileSystemLustreConfiguration;

// https://docs.aws.amazon.com/fsx/latest/LustreGuide/performance.html
fn automatic_iops(capacity: i32) -> i32 {
    match capacity {
        ..=1200 => 1500,
        1201..=2400 => 3000,
        2401..=9600 => 6000,
        9601..=45600 => 12000,
        _ => ((capacity / 24000) * 12000).min(192000),
    }
}

// https://docs.aws.amazon.com/fsx/latest/APIReference/API_CreateFileSystemLustreMetadataConfiguration.html
fn check_ssd(mode: &str, requested: Option<i32>) -> Result<(), &'static str> {
    match (mode, requested) {
        ("AUTOMATIC", None) | ("USER_PROVISIONED", None) => Ok(()),
        ("USER_PROVISIONED", Some(iops))
            if matches!(iops, 1500 | 3000 | 6000)
                || ((12000..=192000).contains(&iops) && iops % 12000 == 0) =>
        {
            Ok(())
        }
        _ => Err("Invalid Lustre SSD metadata mode or IOPS value."),
    }
}

impl Store {
    /// Assign once, while holding the same store lock as the insertion. A restore gets its own name.
    pub(crate) fn prepare_lustre(
        &self,
        fs: &mut FileSystemRecord,
        inherited: bool,
    ) -> Result<(), &'static str> {
        if fs.file_system_type != "LUSTRE" {
            return Ok(());
        }
        let config = fs.lustre_configuration.get_or_insert_with(Default::default);
        let deployment = config
            .deployment_type
            .get_or_insert_with(|| "SCRATCH_1".into());
        if let Some(metadata) = &config.metadata_configuration {
            if deployment != "PERSISTENT_2"
                || fs.file_system_type_version.as_deref() != Some("2.15")
            {
                return Err(
                    "Lustre metadata configuration requires PERSISTENT_2 and version 2.15.",
                );
            }
            if fs.storage_type == "SSD" {
                // An automatic budget in a backup is server state, never a requested value.
                if !inherited {
                    check_ssd(&metadata.mode, metadata.iops)?;
                    // AWS FSx for Lustre, "Managing metadata performance":
                    // user provisioning cannot undercut the automatic SSD tier.
                    if matches!((fs.storage_capacity, metadata.iops), (Some(gib), Some(iops))
                        if iops < automatic_iops(gib))
                    {
                        return Err("Metadata IOPS cannot be below the automatic SSD budget.");
                    }
                }
            }
        }
        // https://docs.aws.amazon.com/fsx/latest/APIReference/API_LustreFileSystemConfiguration.html
        config.mount_name = Some(if deployment == "SCRATCH_1" {
            "fsx".to_owned()
        } else {
            // At most MAX_FILE_SYSTEMS names are live. Even after the low bits wrap,
            // one of these distinct candidates is free. The store spans all regions.
            (0..=MAX_FILE_SYSTEMS)
                .map(|offset| {
                    format!(
                        "{:08x}",
                        (self.next_id_counter as u32).wrapping_add(offset as u32)
                    )
                })
                .find(|name| {
                    !self.file_systems.values().any(|other| {
                        other
                            .lustre_configuration
                            .as_ref()
                            .and_then(|c| c.mount_name.as_ref())
                            == Some(name)
                    })
                })
                .ok_or("Unable to allocate a unique Lustre mount name.")?
        });
        Ok(())
    }
}

impl FileSystemRecord {
    /// Derive the automatic budget from committed capacity, including completed increases.
    pub(crate) fn materialize_lustre_iops(&mut self) {
        if self.file_system_type != "LUSTRE" || self.storage_type != "SSD" {
            return;
        }
        if let (Some(capacity), Some(metadata)) = (
            self.storage_capacity,
            self.lustre_configuration
                .as_mut()
                .and_then(|config| config.metadata_configuration.as_mut()),
        ) {
            if metadata.mode == "AUTOMATIC" {
                metadata.iops = Some(automatic_iops(capacity));
            }
        }
    }

    /// Check the entire update before accepting unrelated changes on the same request.
    pub(crate) fn validate_lustre_update(
        &self,
        update: &UpdateFileSystemLustreConfiguration,
        capacity_change: bool,
    ) -> Result<(), &'static str> {
        let Some(change) = &update.metadata_configuration else {
            return Ok(());
        };
        let Some(current) = self
            .lustre_configuration
            .as_ref()
            .and_then(|c| c.metadata_configuration.as_ref())
        else {
            return Err("Metadata configuration must have been enabled at creation.");
        };
        if self.storage_type != "SSD" {
            return Ok(());
        }
        let mode = change.mode.as_deref().unwrap_or(&current.mode);
        check_ssd(mode, change.iops)?;
        let target = if mode == "AUTOMATIC" {
            self.storage_capacity.map(automatic_iops)
        } else {
            change.iops.or(current.iops)
        };
        // https://docs.aws.amazon.com/fsx/latest/LustreGuide/managing-metadata-performance.html
        if let Some(next) = target {
            if self
                .storage_capacity
                .is_some_and(|gib| next < automatic_iops(gib))
            {
                return Err("Metadata IOPS cannot be below the automatic SSD budget.");
            }
            if current.iops.is_none_or(|old| next > old)
                && (capacity_change || self.storage_capacity_update_in_flight())
            {
                return Err("Lustre SSD capacity and metadata IOPS cannot increase concurrently.");
            }
        }
        if matches!((target,current.iops),(Some(next),Some(old)) if next < old) {
            return Err("Lustre metadata IOPS cannot be decreased.");
        }
        Ok(())
    }
}
