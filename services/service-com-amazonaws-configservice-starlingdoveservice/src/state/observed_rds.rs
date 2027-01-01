// SPDX-License-Identifier: CC0-1.0

//! Read the RDS configuration needed by the detective rules. No endpoint leaves
//! the embedded router. An unread snapshot ACL is never a private snapshot.

use super::recording::{verdict, RecordedSubject};
use super::{DiscoveredResourceEntry, ObservedResources};
use aws_sdk_rds::{types::Tag, Client};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

pub(super) const INSTANCE: &str = "AWS::RDS::DBInstance";
pub(super) const CLUSTER: &str = "AWS::RDS::DBCluster";
pub(super) const SNAPSHOT: &str = "AWS::RDS::DBSnapshot";
pub(super) const CLUSTER_SNAPSHOT: &str = "AWS::RDS::DBClusterSnapshot";
pub(super) const TYPES: [&str; 4] = [INSTANCE, CLUSTER, SNAPSHOT, CLUSTER_SNAPSHOT];
pub(super) const SNAPSHOT_RULE: &str = "RDS_SNAPSHOTS_PUBLIC_PROHIBITED";

fn client(callback: &smithy_server_runtime::EmbeddedEmulator, region: &str) -> Client {
    use aws_sdk_rds::config as c;
    let config = c::Builder::new()
        .behavior_version(c::BehaviorVersion::latest())
        .region(c::Region::new(region.to_owned()))
        .endpoint_url(format!("https://rds.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(c::retry::RetryConfig::disabled())
        .timeout_config(c::timeout::TimeoutConfig::disabled())
        .identity_cache(c::IdentityCache::no_cache())
        .stalled_stream_protection(c::StalledStreamProtectionConfig::disabled())
        .build();
    Client::from_conf(config)
}

fn entry(
    ty: &str,
    id: &str,
    arn: Option<&str>,
    tags: &[Tag],
    value: Value,
    now: SystemTime,
) -> DiscoveredResourceEntry {
    DiscoveredResourceEntry {
        resource_type: ty.to_owned(),
        resource_id: id.to_owned(),
        resource_name: Some(id.to_owned()),
        arn: arn.map(str::to_owned),
        deleted_at: None,
        schema_version_id: None,
        configuration: Some(value.to_string()),
        supplementary_configuration: BTreeMap::new(),
        tags: tags
            .iter()
            .filter_map(|t| Some((t.key()?.to_owned(), t.value()?.to_owned())))
            .collect(),
        first_recorded_at: Some(now),
        last_recorded_at: Some(now),
        relationships: Vec::new(),
        history: Vec::new(),
    }
}

/// A single named restore attribute is required. Absence, duplicate attributes
/// or a response for a different snapshot cannot establish a visibility state.
async fn visibility(client: &Client, kind: &str, id: &str) -> Option<bool> {
    let access: Vec<_> = if kind == SNAPSHOT {
        let detail = client
            .describe_db_snapshot_attributes()
            .db_snapshot_identifier(id)
            .send()
            .await
            .ok()?
            .db_snapshot_attributes_result?;
        if detail.db_snapshot_identifier.as_deref() != Some(id) {
            return None;
        }
        detail
            .db_snapshot_attributes()
            .iter()
            .filter(|a| a.attribute_name() == Some("restore"))
            .map(|a| a.attribute_values().iter().any(|v| v == "all"))
            .collect()
    } else {
        let detail = client
            .describe_db_cluster_snapshot_attributes()
            .db_cluster_snapshot_identifier(id)
            .send()
            .await
            .ok()?
            .db_cluster_snapshot_attributes_result?;
        if detail.db_cluster_snapshot_identifier.as_deref() != Some(id) {
            return None;
        }
        detail
            .db_cluster_snapshot_attributes()
            .iter()
            .filter(|a| a.attribute_name() == Some("restore"))
            .map(|a| a.attribute_values().iter().any(|v| v == "all"))
            .collect()
    };
    match access.as_slice() {
        [public] => Some(*public),
        _ => None,
    }
}

/// Stop at an incomplete inventory, rather than reporting the unvisited tail as deleted.
pub(super) async fn observe(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
    kind: &str,
) -> Option<ObservedResources> {
    let rds = client(callback, region);
    let mut result = ObservedResources::default();
    let mut marker = None;
    let mut seen = BTreeSet::new();
    let mut cursors = BTreeSet::new();
    for _ in 0..20 {
        marker = match kind {
            INSTANCE => {
                let page = rds
                    .describe_db_instances()
                    .set_marker(marker)
                    .send()
                    .await
                    .ok()?;
                for db in page.db_instances() {
                    let id = db.db_instance_identifier()?;
                    if !seen.insert(id.to_owned()) {
                        return None;
                    }
                    if only.is_some_and(|ids| !ids.contains(id)) {
                        continue;
                    }
                    if db.storage_encrypted().is_none() || db.deletion_protection().is_none() {
                        result.unread.insert(id.to_owned());
                        continue;
                    }
                    result.read.push(entry(kind,id,db.db_instance_arn(),db.tag_list(),json!({
                        "dbInstanceIdentifier":id,"dbClusterIdentifier":db.db_cluster_identifier(),
                        "engine":db.engine(),"kmsKeyId":db.kms_key_id(),
                        "storageEncrypted":db.storage_encrypted(),"deletionProtection":db.deletion_protection()
                    }),now));
                }
                page.marker
            }
            CLUSTER => {
                let page = rds
                    .describe_db_clusters()
                    .set_marker(marker)
                    .send()
                    .await
                    .ok()?;
                for db in page.db_clusters() {
                    let id = db.db_cluster_identifier()?;
                    if !seen.insert(id.to_owned()) {
                        return None;
                    }
                    if only.is_some_and(|ids| !ids.contains(id)) {
                        continue;
                    }
                    if db.deletion_protection().is_none() {
                        result.unread.insert(id.to_owned());
                        continue;
                    }
                    result.read.push(entry(kind,id,db.db_cluster_arn(),db.tag_list(),json!({
                        "dbClusterIdentifier":id,"engine":db.engine(),"deletionProtection":db.deletion_protection()
                    }),now));
                }
                page.marker
            }
            SNAPSHOT | CLUSTER_SNAPSHOT => {
                let (next, records): (_, Vec<_>) = if kind == SNAPSHOT {
                    let page = rds
                        .describe_db_snapshots()
                        .set_marker(marker)
                        .send()
                        .await
                        .ok()?;
                    (
                        page.marker,
                        page.db_snapshots
                            .unwrap_or_default()
                            .into_iter()
                            .map(|db| {
                                (
                                    db.db_snapshot_identifier,
                                    db.db_snapshot_arn,
                                    db.tag_list,
                                    db.snapshot_type,
                                )
                            })
                            .collect(),
                    )
                } else {
                    let page = rds
                        .describe_db_cluster_snapshots()
                        .set_marker(marker)
                        .send()
                        .await
                        .ok()?;
                    (
                        page.marker,
                        page.db_cluster_snapshots
                            .unwrap_or_default()
                            .into_iter()
                            .map(|db| {
                                (
                                    db.db_cluster_snapshot_identifier,
                                    db.db_cluster_snapshot_arn,
                                    db.tag_list,
                                    db.snapshot_type,
                                )
                            })
                            .collect(),
                    )
                };
                for (id, arn, tags, ty) in records {
                    let id = id?;
                    if !seen.insert(id.clone()) {
                        return None;
                    }
                    if only.is_some_and(|ids| !ids.contains(&id)) {
                        continue;
                    }
                    let Some(public) = visibility(&rds, kind, &id).await else {
                        result.unread.insert(id);
                        continue;
                    };
                    result.read.push(entry(
                        kind,
                        &id,
                        arn.as_deref(),
                        tags.as_deref().unwrap_or_default(),
                        json!({"snapshotIdentifier":id,"snapshotType":ty,"public":public}),
                        now,
                    ));
                }
                next
            }
            _ => return None,
        };
        let Some(token) = marker.as_ref() else {
            return Some(result);
        };
        if !cursors.insert(token.clone()) {
            return None;
        }
    }
    None
}

pub(super) fn encrypted(subject: &RecordedSubject<'_>) -> &'static str {
    let data = &subject.recorded.configuration;
    let matched = subject.parameters.text("kmsKeyId").is_none_or(|key| {
        data["kmsKeyId"].as_str().is_some_and(|stored| {
            key == stored
                || (!key.is_empty()
                    && !key.contains(':')
                    && stored.rsplit_once(":key/").is_some_and(|(_, id)| id == key))
        })
    });
    verdict(data["storageEncrypted"].as_bool() == Some(true) && matched)
}

pub(super) fn protected(subject: &RecordedSubject<'_>) -> &'static str {
    let data = &subject.recorded.configuration;
    if data["dbInstanceIdentifier"].is_string()
        && data["dbClusterIdentifier"].is_string()
        && data["engine"]
            .as_str()
            .is_some_and(|engine| engine.starts_with("aurora") || engine == "docdb")
    {
        return super::COMPLIANCE_TYPE_NOT_APPLICABLE;
    }
    verdict(data["deletionProtection"].as_bool() == Some(true))
}

pub(super) fn private_snapshot(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(subject.recorded.configuration["public"].as_bool() == Some(false))
}
