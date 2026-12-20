// SPDX-License-Identifier: CC0-1.0

//! ONTAP storage virtual machines, their root volumes and scoped model projections.
//! These are control-plane records. No client mount or file data is simulated.

use super::*;
use crate::ops::types::{OntapVolumeConfiguration, StorageVirtualMachine, TieringPolicy};

pub const SVM_RESOURCE_TYPE: &str = "storage-virtual-machine";

#[derive(Debug, Clone)]
pub struct SvmRecord {
    pub id: String,
    pub fs: String,
    pub name: String,
    pub style: String,
    pub arn: String,
    pub tags: BTreeMap<String, String>,
    pub created: SystemTime,
    pub ready: Instant,
}

impl DescribedRecord for SvmRecord {
    fn filtered_value(&self, name: &str) -> Option<&str> {
        (name == ONTAP_FILTER_FILE_SYSTEM_ID).then_some(self.fs.as_str())
    }
}

impl SvmRecord {
    pub fn to_svm(&self, now: Instant) -> StorageVirtualMachine {
        StorageVirtualMachine {
            file_system_id: Some(self.fs.clone()),
            storage_virtual_machine_id: Some(self.id.clone()),
            name: Some(self.name.clone()),
            resource_arn: Some(self.arn.clone()),
            uuid: Some(ontap_uuid(&self.id)),
            root_volume_security_style: Some(self.style.clone()),
            creation_time: Some(epoch_date_time(self.created)),
            lifecycle: Some(
                if now >= self.ready {
                    ONTAP_LIFECYCLE_CREATED
                } else {
                    ONTAP_LIFECYCLE_CREATING
                }
                .into(),
            ),
            subtype: Some("DEFAULT".into()),
            tags: tag_list(&self.tags),
            ..Default::default()
        }
    }

    /// The namespace root belongs to exactly one SVM. Its junction is reserved.
    pub fn root(&self, region: &str, id: String) -> VolumeRecord {
        self.volume(
            region,
            id,
            format!("{}_root", self.name),
            BTreeMap::new(),
            OntapVolumeConfiguration {
                junction_path: Some("/".into()),
                security_style: Some(self.style.clone()),
                storage_virtual_machine_root: Some(true),
                ontap_volume_type: Some("RW".into()),
                volume_style: Some("FLEXVOL".into()),
                tiering_policy: Some(TieringPolicy {
                    name: Some("NONE".into()),
                    cooling_period: None,
                }),
                ..Default::default()
            },
        )
    }

    pub fn volume(
        &self,
        region: &str,
        id: String,
        name: String,
        tags: BTreeMap<String, String>,
        mut config: OntapVolumeConfiguration,
    ) -> VolumeRecord {
        config.storage_virtual_machine_id = Some(self.id.clone());
        config.uuid = Some(ontap_uuid(&id));
        let root = config.storage_virtual_machine_root == Some(true);
        let mut transition = PendingTransition::due_now_plus_span(TransitionTarget::Available);
        if root {
            transition.due = self.ready;
        }
        VolumeRecord {
            resource_arn: fsx_arn(region, VOLUME_RESOURCE_TYPE, &format!("{}/{id}", self.fs)),
            volume_id: id,
            file_system_id: self.fs.clone(),
            name,
            tags,
            lifecycle: VOLUME_LIFECYCLE_CREATING.into(),
            volume_type: "ONTAP".into(),
            creation_time: if root {
                self.created
            } else {
                SystemTime::now()
            },
            ontap_configuration: Some(config),
            open_zfs_configuration: None,
            pending: Some(transition),
        }
    }
}
