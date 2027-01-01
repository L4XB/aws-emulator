// SPDX-License-Identifier: CC0-1.0

//! Bounded cached-volume control plane. No host disk or iSCSI listener is created.
//! Snapshot records carry provenance and capacity, never block data.

use super::{
    gateway_not_found, invalid_gateway_request, resource_not_found,
    ComAmazonawsStoragegatewayStoragegateway20130630State as Store, Gateway,
};
use crate::ops::types::*;
use std::collections::{BTreeMap, BTreeSet};

type Failure = InvalidGatewayRequestException;
type Answer<T> = Result<T, Failure>;
const GIB: i64 = 1 << 30;
const DISK_BYTES: i64 = 150 * GIB;
const MAX_RECORDS: usize = 1024;

#[derive(Debug, Default)]
pub struct CachedStorage {
    allocations: BTreeMap<String, BTreeSet<String>>,
    volumes: BTreeMap<String, Volume>,
    snapshots: BTreeMap<String, Snapshot>,
    sequence: u64,
}

#[derive(Debug)]
struct Volume {
    request: CreateCachediSCSIVolumeInput,
    id: String,
    target: String,
    created: std::time::SystemTime,
}

#[derive(Debug)]
struct Snapshot {
    bytes: i64,
    region: String,
}

fn invalid(message: &str) -> Failure {
    invalid_gateway_request("InvalidParameters", message)
}

fn absent() -> Failure {
    resource_not_found("VolumeNotFound", "volume")
}

fn ids(gateway: &Gateway) -> [String; 2] {
    [
        format!("{}-disk-1", gateway.gateway_id),
        format!("{}-disk-2", gateway.gateway_id),
    ]
}

impl Store {
    fn cached(&self, arn: &str) -> Answer<&Gateway> {
        let gateway = self.gateways.get(arn).ok_or_else(gateway_not_found)?;
        if gateway.gateway_type != "CACHED" {
            return Err(invalid("Expected a cached volume gateway."));
        }
        Ok(gateway)
    }

    pub fn local_disks(&self, input: ListLocalDisksInput) -> Answer<ListLocalDisksOutput> {
        let name = input.gateway_arn;
        let gw = self.cached(&name)?;
        let assigned = self.storage.allocations.get(&name);
        let disks = ids(gw)
            .into_iter()
            .enumerate()
            .map(|(index, id)| {
                let in_use = assigned.is_some_and(|set| set.contains(&id));
                let path = if index == 0 { "/dev/sdb" } else { "/dev/sdc" };
                Disk {
                    disk_id: Some(id),
                    disk_path: Some(path.into()),
                    disk_node: Some(path.into()),
                    disk_status: Some("present".into()),
                    disk_size_in_bytes: DISK_BYTES,
                    disk_allocation_type: in_use.then(|| "CACHE_STORAGE".into()),
                    ..Default::default()
                }
            })
            .collect();
        Ok(ListLocalDisksOutput {
            gateway_arn: Some(name),
            disks: Some(disks),
        })
    }

    pub fn add_cache_disks(&mut self, input: AddCacheInput) -> Answer<AddCacheOutput> {
        let name = input.gateway_arn;
        let allowed = ids(self.cached(&name)?);
        if input.disk_ids.is_empty() || input.disk_ids.iter().any(|d| !allowed.contains(d)) {
            return Err(invalid("Select local disks belonging to the gateway."));
        }
        self.storage
            .allocations
            .entry(name.clone())
            .or_default()
            .extend(input.disk_ids);
        Ok(AddCacheOutput {
            gateway_arn: Some(name),
        })
    }

    pub fn cache_status(&self, input: DescribeCacheInput) -> Answer<DescribeCacheOutput> {
        let name = input.gateway_arn;
        self.cached(&name)?;
        let disks: Vec<_> = self
            .storage
            .allocations
            .get(&name)
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        Ok(DescribeCacheOutput {
            gateway_arn: Some(name),
            cache_allocated_in_bytes: DISK_BYTES * disks.len() as i64,
            disk_ids: Some(disks),
            ..Default::default()
        })
    }

    pub fn create_cached(
        &mut self,
        input: CreateCachediSCSIVolumeInput,
    ) -> Answer<CreateCachediSCSIVolumeOutput> {
        let gw = self.cached(&input.gateway_arn)?;
        if !self.storage.allocations.contains_key(&input.gateway_arn) {
            return Err(invalid("Allocate cache storage before creating a volume."));
        }
        if !gw.network_interfaces.iter().any(|n| {
            n.ipv4_address.as_ref() == Some(&input.network_interface_id)
                || n.ipv6_address.as_ref() == Some(&input.network_interface_id)
        }) {
            return Err(invalid(
                "The network interface is not assigned to this gateway.",
            ));
        }
        if input.volume_size_in_bytes <= 0 || input.volume_size_in_bytes % GIB != 0 {
            return Err(invalid("Use a positive whole number of GiB."));
        }
        if input.kms_encrypted.unwrap_or(false) != input.kms_key.is_some() {
            return Err(invalid(
                "Encrypted volumes need a matching KMS key setting.",
            ));
        }
        if input.source_volume_arn.is_some() && input.snapshot_id.is_some() {
            return Err(invalid("Use a single recovery source."));
        }
        if input.tags.as_ref().is_some_and(|tags| !tags.is_empty()) {
            return Err(invalid(
                "Volume tags are not supported by this local backend.",
            ));
        }
        for (arn, v) in &self.storage.volumes {
            let previous = &v.request;
            if previous.gateway_arn == input.gateway_arn
                && previous.client_token == input.client_token
            {
                if previous.target_name != input.target_name
                    || previous.snapshot_id != input.snapshot_id
                    || previous.volume_size_in_bytes != input.volume_size_in_bytes
                    || previous.network_interface_id != input.network_interface_id
                    || previous.kms_key != input.kms_key
                    || previous.source_volume_arn != input.source_volume_arn
                {
                    return Err(invalid(
                        "Client token already used with different parameters.",
                    ));
                }
                return Ok(CreateCachediSCSIVolumeOutput {
                    volume_arn: Some(arn.clone()),
                    target_arn: Some(v.target.clone()),
                });
            }
            if previous.gateway_arn == input.gateway_arn
                && previous.target_name == input.target_name
            {
                return Err(invalid("The target name is already in use."));
            }
        }
        if let Some(id) = &input.snapshot_id {
            let snap = self
                .storage
                .snapshots
                .get(id)
                .filter(|s| s.region == gw.region)
                .ok_or_else(|| resource_not_found("SnapshotNotFound", "snapshot"))?;
            if input.volume_size_in_bytes < snap.bytes {
                return Err(invalid("The snapshot does not fit on this volume."));
            }
        }
        if let Some(arn) = &input.source_volume_arn {
            let source = self.storage.volumes.get(arn).ok_or_else(absent)?;
            if self.cached(&source.request.gateway_arn)?.region != gw.region
                || input.volume_size_in_bytes < source.request.volume_size_in_bytes
            {
                return Err(invalid("The source volume is incompatible."));
            }
        }
        if self.storage.volumes.len() >= MAX_RECORDS {
            return Err(invalid("Local volume capacity reached."));
        }
        let id = self.storage.next_id("vol")?;
        let arn = format!("{}/volume/{id}", input.gateway_arn);
        let target = format!(
            "{}/target/iqn.1997-05.com.amazon:{}",
            input.gateway_arn, input.target_name
        );
        let record = Volume {
            request: input,
            id,
            target: target.clone(),
            created: std::time::SystemTime::now(),
        };
        self.storage.volumes.insert(arn.clone(), record);
        Ok(CreateCachediSCSIVolumeOutput {
            volume_arn: Some(arn),
            target_arn: Some(target),
        })
    }

    pub fn snapshot_cached(&mut self, input: CreateSnapshotInput) -> Answer<CreateSnapshotOutput> {
        if self.storage.snapshots.len() >= MAX_RECORDS {
            return Err(invalid("Local snapshot capacity reached."));
        }
        if input.tags.as_ref().is_some_and(|tags| !tags.is_empty()) {
            return Err(invalid(
                "Snapshot tags are not supported by this local backend.",
            ));
        }
        let source = input.volume_arn;
        let volume = self.storage.volumes.get(&source).ok_or_else(absent)?;
        let region = self.cached(&volume.request.gateway_arn)?.region.clone();
        let data = Snapshot {
            bytes: volume.request.volume_size_in_bytes,
            region,
        };
        let id = self.storage.next_id("snap")?;
        self.storage.snapshots.insert(id.clone(), data);
        Ok(CreateSnapshotOutput {
            volume_arn: Some(source),
            snapshot_id: Some(id),
        })
    }

    pub fn describe_cached(
        &self,
        input: DescribeCachediSCSIVolumesInput,
    ) -> Answer<DescribeCachediSCSIVolumesOutput> {
        let mut result = Vec::new();
        for arn in input.volume_ar_ns {
            let volume = self.storage.volumes.get(&arn).ok_or_else(absent)?;
            let req = &volume.request;
            result.push(CachediSCSIVolume {
                volume_arn: Some(arn),
                volume_id: Some(volume.id.clone()),
                volume_type: Some("CACHED iSCSI".into()),
                volume_status: Some("AVAILABLE".into()),
                volume_attachment_status: Some("ATTACHED".into()),
                volume_size_in_bytes: req.volume_size_in_bytes,
                source_snapshot_id: req.snapshot_id.clone(),
                volumei_scsi_attributes: Some(VolumeiSCSIAttributes {
                    target_arn: Some(volume.target.clone()),
                    network_interface_id: Some(req.network_interface_id.clone()),
                    network_interface_port: 3260,
                    lun_number: Some(0),
                    chap_enabled: false,
                }),
                created_date: Some(volume.created.into()),
                kms_key: req.kms_key.clone(),
                target_name: Some(req.target_name.clone()),
                ..Default::default()
            });
        }
        Ok(DescribeCachediSCSIVolumesOutput {
            cachedi_scsi_volumes: Some(result),
        })
    }

    pub fn list_cached(&self, input: ListVolumesInput) -> Answer<ListVolumesOutput> {
        if let Some(gateway) = &input.gateway_arn {
            if !self.gateways.contains_key(gateway) {
                return Err(gateway_not_found());
            }
        }
        let ordered = self.storage.volumes.iter().filter_map(|(arn, volume)| {
            let parent = &volume.request.gateway_arn;
            if input.gateway_arn.as_ref().is_some_and(|a| a != parent)
                || input.marker.as_ref().is_some_and(|key| arn <= key)
            {
                return None;
            }
            let gateway = self.gateways.get(parent)?;
            Some((
                arn.clone(),
                VolumeInfo {
                    volume_arn: Some(arn.clone()),
                    volume_id: Some(volume.id.clone()),
                    gateway_arn: Some(parent.clone()),
                    gateway_id: Some(gateway.gateway_id.clone()),
                    volume_type: Some("CACHED iSCSI".into()),
                    volume_size_in_bytes: volume.request.volume_size_in_bytes,
                    volume_attachment_status: Some("ATTACHED".into()),
                },
            ))
        });
        let page = super::paginate(ordered, input.limit);
        Ok(ListVolumesOutput {
            gateway_arn: input.gateway_arn,
            marker: page.next_marker,
            volume_infos: Some(page.items),
        })
    }

    pub fn delete_cached(&mut self, input: DeleteVolumeInput) -> Answer<DeleteVolumeOutput> {
        self.storage
            .volumes
            .remove(&input.volume_arn)
            .ok_or_else(absent)?;
        Ok(DeleteVolumeOutput {
            volume_arn: Some(input.volume_arn),
        })
    }
}

impl CachedStorage {
    fn next_id(&mut self, prefix: &str) -> Answer<String> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| invalid("Local identifiers exhausted."))?;
        Ok(format!("{prefix}-{:017x}", self.sequence))
    }

    pub(super) fn remove_gateway(&mut self, gateway: &str) {
        self.allocations.remove(gateway);
        self.volumes.retain(|_, v| v.request.gateway_arn != gateway);
    }
}
