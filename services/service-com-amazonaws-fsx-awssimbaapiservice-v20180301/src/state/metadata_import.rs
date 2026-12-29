// SPDX-License-Identifier: CC0-1.0

//! Explicit FSx for Lustre metadata imports. S3 owns the object listing.
//! Take a bounded snapshot before scheduling and publish only completed jobs.
//! https://docs.aws.amazon.com/fsx/latest/LustreGuide/import-data-repo-task-dra.html

use super::{
    parse_s3_data_repository_path, s3_data_repository::client,
    ComAmazonawsFsxAwssimbaapiserviceV20180301State as Store, DataRepositoryAssociationRecord,
    DATA_REPOSITORY_LIFECYCLE_AVAILABLE,
};
use std::collections::BTreeMap;

/// Emulator limits. Do not silently truncate the source when a bound is exceeded.
const MAX_ENTRIES: usize = 8192;
const MAX_PAGES: usize = 128;
const UNLINKED: &str = "The requested import path is outside the available S3 associations.";
const UNREADABLE: &str = "FSx could not read the linked S3 object metadata.";
const LIMIT: &str = "The import exceeds the emulator metadata capacity.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Metadata {
    etag: String,
    size: i64,
    // S3's XML formatter exposes LastModified at whole-second precision.
    // Normalize event timestamps to the same precision as ListObjectsV2.
    modified: i64,
}

pub(crate) type Listing = BTreeMap<String, Metadata>;
pub(crate) type Snapshot = Result<BTreeMap<String, (u64, Listing)>, &'static str>;

impl Store {
    /// Association IDs are immutable and unique for the life of this store.
    pub(crate) fn import_links(&self, fs: &str) -> Vec<(String, String, u64)> {
        self.data_repository_associations
            .values()
            .filter(|link| {
                link.file_system_id == fs && link.lifecycle == DATA_REPOSITORY_LIFECYCLE_AVAILABLE
            })
            .map(|link| {
                (
                    link.association_id.clone(),
                    link.data_repository_path.clone(),
                    link.generation,
                )
            })
            .collect()
    }
}

fn selected(key: &str, path: &str) -> bool {
    path.is_empty()
        || key == path
        || key
            .strip_prefix(path)
            .is_some_and(|tail| path.ends_with('/') || tail.starts_with('/'))
}

/// Never hold the FSx state lock while routing an SDK request to S3.
pub(crate) async fn snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    links: &[(String, String, u64)],
    paths: &[String],
) -> Snapshot {
    let mut result = BTreeMap::new();
    if links.is_empty() {
        // Preserve the existing standalone FSx lifecycle on an unlinked file system.
        return Ok(result);
    }
    let requests = paths
        .iter()
        .map(|p| parse_s3_data_repository_path(p).ok_or(UNLINKED))
        .collect::<Result<Vec<_>, _>>()?;
    let mut matched = vec![false; requests.len()];
    let s3 = client(ctx, region);
    let mut remaining = MAX_PAGES;
    let mut items = 0;
    for (id, uri, generation) in links {
        let root = parse_s3_data_repository_path(uri).ok_or(UNLINKED)?;
        let mut filters = Vec::new();
        for (i, req) in requests.iter().enumerate() {
            if req.bucket == root.bucket && selected(&req.prefix, root.prefix.trim_end_matches('/'))
            {
                matched[i] = true;
                filters.push(req.prefix.as_str());
            }
        }
        if !requests.is_empty() && filters.is_empty() {
            continue;
        }
        let mut entries = Listing::new();
        let mut token: Option<String> = None;
        loop {
            if remaining == 0 {
                return Err(LIMIT);
            }
            remaining -= 1;
            let response = s3
                .list_objects_v2()
                .bucket(&root.bucket)
                .prefix(&root.prefix)
                .max_keys(256)
                .set_continuation_token(token.clone())
                .send()
                .await
                .map_err(|_| UNREADABLE)?;
            for item in response.contents() {
                let key = item.key().ok_or(UNREADABLE)?;
                if !selected(key, &root.prefix)
                    || (!filters.is_empty() && !filters.iter().any(|f| selected(key, f)))
                {
                    continue;
                }
                let timestamp = item.last_modified().ok_or(UNREADABLE)?;
                let meta = Metadata {
                    etag: item.e_tag().ok_or(UNREADABLE)?.to_owned(),
                    modified: timestamp.secs(),
                    size: item.size().ok_or(UNREADABLE)?,
                };
                if entries.insert(key.to_owned(), meta).is_some() {
                    return Err(UNREADABLE);
                }
                items += 1;
                if items > MAX_ENTRIES {
                    return Err(LIMIT);
                }
            }
            if response.is_truncated() != Some(true) {
                break;
            }
            let next = response
                .next_continuation_token()
                .filter(|v| !v.is_empty())
                .ok_or(UNREADABLE)?;
            if token.as_deref() == Some(next) {
                return Err(UNREADABLE);
            }
            token = Some(next.to_owned());
        }
        result.insert(id.clone(), (*generation, entries));
    }
    if matched.contains(&false) {
        return Err(UNLINKED);
    }
    Ok(result)
}

/// Check every link before committing any changes. Missing keys retain their
/// previous listings, as an explicit metadata import does not propagate deletes.
pub(crate) fn publish(
    links: &mut BTreeMap<String, DataRepositoryAssociationRecord>,
    staged: Snapshot,
) -> Result<i64, &'static str> {
    let batch = staged?;
    let mut changed = 0;
    for (id, (generation, entries)) in &batch {
        let link = links
            .get(id)
            .filter(|v| v.lifecycle == DATA_REPOSITORY_LIFECYCLE_AVAILABLE)
            .ok_or(UNLINKED)?;
        if link.generation != *generation {
            return Err("S3 updated this association during the import.");
        }
        let mut size = link.imported.len();
        for (key, meta) in entries {
            match link.imported.get(key) {
                Some(old) if old == meta => continue,
                None => size += 1,
                _ => {}
            }
            changed += 1;
        }
        if size > MAX_ENTRIES {
            return Err(LIMIT);
        }
    }
    for (id, (_, entries)) in batch {
        links
            .get_mut(&id)
            .expect("checked under the same lock")
            .imported
            .extend(entries);
    }
    Ok(changed)
}

/// Seed a new association from its own prefix before making the record visible.
pub(crate) async fn initial(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    uri: &str,
) -> Result<Listing, &'static str> {
    let mut batch = snapshot(ctx, region, &[(String::new(), uri.to_owned(), 0)], &[]).await?;
    batch.remove("").map(|(_, m)| m).ok_or(UNREADABLE)
}

impl DataRepositoryAssociationRecord {
    /// Diagnostic view for in-process service tests, keyed relative to the file system.
    /// No data-plane API or object contents are exposed here.
    pub fn file_metadata(&self) -> BTreeMap<String, (String, i64)> {
        let Some(root) = parse_s3_data_repository_path(&self.data_repository_path) else {
            return BTreeMap::new();
        };
        let base = self
            .file_system_path
            .as_deref()
            .unwrap_or("/")
            .trim_end_matches('/');
        self.imported
            .iter()
            .filter_map(|(key, item)| {
                let suffix = key.strip_prefix(&root.prefix)?.trim_start_matches('/');
                Some((format!("{base}/{suffix}"), (item.etag.clone(), item.size)))
            })
            .collect()
    }
}

/// Deliver directly from the S3 writer. This function never requests an S3 operation.
/// https://docs.aws.amazon.com/fsx/latest/APIReference/API_AutoImportPolicy.html
pub(crate) fn attach(engine: &dyn std::any::Any, state: engine::ServiceState<Store>) {
    use ::service_common::file_repository_events::{register, Change};
    register(engine, move |bucket, key, event| {
        let mut store = state.lock();
        store.repository_event = store.repository_event.wrapping_add(1);
        store.settle_due_transitions();
        for link in store.data_repository_associations.values_mut() {
            if !matches!(
                link.lifecycle.as_str(),
                DATA_REPOSITORY_LIFECYCLE_AVAILABLE | super::DATA_REPOSITORY_LIFECYCLE_CREATING
            ) {
                continue;
            }
            let Some(events) = link
                .s3
                .as_ref()
                .and_then(|s| s.auto_import_policy.as_ref())
                .and_then(|p| p.events.as_ref())
            else {
                continue;
            };
            let Some(root) = parse_s3_data_repository_path(&link.data_repository_path) else {
                continue;
            };
            if root.bucket != bucket || !selected(key, &root.prefix) {
                continue;
            }
            let change = match event {
                Change::Delete => "DELETED",
                Change::Put { .. } if link.imported.contains_key(key) => "CHANGED",
                Change::Put { .. } => "NEW",
            };
            if !events.iter().any(|e| e == change) {
                continue;
            }
            link.generation = link.generation.wrapping_add(1);
            match event {
                Change::Delete => {
                    link.imported.remove(key);
                }
                Change::Put {
                    etag,
                    size,
                    modified,
                } => {
                    if link.imported.len() >= MAX_ENTRIES && !link.imported.contains_key(key) {
                        link.pending = None;
                        link.lifecycle = "MISCONFIGURED".into();
                        continue;
                    }
                    let timestamp = ::aws_smithy_types::DateTime::from(modified);
                    link.imported.insert(
                        key.into(),
                        Metadata {
                            etag: etag.into(),
                            size,
                            modified: timestamp.secs(),
                        },
                    );
                }
            }
        }
    });
}
