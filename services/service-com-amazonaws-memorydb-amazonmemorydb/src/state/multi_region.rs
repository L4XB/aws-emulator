// SPDX-License-Identifier: CC0-1.0

//! Global Valkey configuration. The member index is the regional store itself.
//! This is control-plane membership, without a cross-Region replication engine.

use super::{ComAmazonawsMemorydbAmazonmemorydbState as State, ARN_NAMESPACE};
use crate::ops::types::{CreateClusterInput, MultiRegionCluster, RegionalCluster};
use sha2::{Digest, Sha256};

pub const DEFAULT_GROUP: &str = "default.memorydb-valkey7.multiregion";
pub const ENGINE: &str = "valkey";
pub const VERSION: &str = "7.3";

/// A regional prefix is service-generated, never taken from the joining member.
/// Use the documented us-west-1 example and deterministic emulator labels elsewhere.
pub fn global_name(region: &str, suffix: &str) -> String {
    let prefix = if region == "us-west-1" {
        "virxk".to_owned()
    } else {
        Sha256::digest(region.as_bytes())[..5]
            .iter()
            .map(|n| char::from(b'a' + n % 26))
            .collect()
    };
    format!("{prefix}-{}", super::fold_name(suffix))
}

/// The global catalog is a subset of the service's regional engine and node catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalCluster {
    pub name: String,
    pub arn: String,
    pub description: Option<String>,
    pub node_type: String,
    pub shards: i32,
    pub tls: bool,
}

impl GlobalCluster {
    pub fn new(
        name: String,
        description: Option<String>,
        node_type: String,
        shards: i32,
        tls: bool,
    ) -> Self {
        Self {
            arn: format!(
                "arn:aws:{ARN_NAMESPACE}::{}:multiregioncluster/{name}",
                ::engine::emulator_account_id()
            ),
            name,
            description,
            node_type,
            shards,
            tls,
        }
    }

    /// Reject contradictions before filling omitted settings, including the shard count.
    pub fn configure(&self, input: &mut CreateClusterInput) -> Result<(), &'static str> {
        if input.node_type != self.node_type
            || input.num_shards.is_some_and(|s| s != self.shards)
            || input.tls_enabled.is_some_and(|t| t != self.tls)
            || input.engine.as_deref().is_some_and(|e| e != ENGINE)
            || input
                .engine_version
                .as_deref()
                .is_some_and(|v| v != VERSION)
            || input.parameter_group_name.is_some()
        {
            return Err("Member settings must agree with the multi-Region cluster.");
        }
        input.multi_region_cluster_name = Some(self.name.clone());
        input.num_shards = Some(self.shards);
        input.tls_enabled = Some(self.tls);
        input.engine = Some(ENGINE.into());
        input.engine_version = Some(VERSION.into());
        Ok(())
    }

    pub fn occupied(&self, state: &State, region: Option<&str>) -> bool {
        state.clusters.values().any(|c| {
            c.multi_region_cluster_name.as_ref() == Some(&self.name)
                && region.is_none_or(|r| r == c.region)
        })
    }

    pub fn describe(&self, state: &State, details: bool) -> MultiRegionCluster {
        MultiRegionCluster {
            multi_region_cluster_name: Some(self.name.clone()),
            description: self.description.clone(),
            status: Some("available".into()),
            node_type: Some(self.node_type.clone()),
            engine: Some(ENGINE.into()),
            engine_version: Some(VERSION.into()),
            number_of_shards: Some(self.shards),
            clusters: details.then(|| {
                state
                    .clusters
                    .values()
                    .filter(|c| c.multi_region_cluster_name.as_ref() == Some(&self.name))
                    .map(|c| RegionalCluster {
                        cluster_name: Some(c.name.clone()),
                        region: Some(c.region.clone()),
                        status: Some(c.status.clone()),
                        arn: Some(c.arn.clone()),
                    })
                    .collect()
            }),
            multi_region_parameter_group_name: Some(DEFAULT_GROUP.into()),
            tls_enabled: Some(self.tls),
            arn: Some(self.arn.clone()),
        }
    }
}
