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
    modified: (i64, u32),
}

pub(crate) type Listing = BTreeMap<String, Metadata>;
pub(crate) type Snapshot = Result<BTreeMap<String, Listing>, &'static str>;

impl Store {
    /// Association IDs are immutable and unique for the life of this store.
    pub(crate) fn import_links(&self, fs: &str) -> Vec<(String, String)> {
        self.data_repository_associations
            .values()
            .filter(|link| {
                link.file_system_id == fs && link.lifecycle == DATA_REPOSITORY_LIFECYCLE_AVAILABLE
            })
            .map(|link| {
                (
                    link.association_id.clone(),
                    link.data_repository_path.clone(),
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
    links: &[(String, String)],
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
    for (id, uri) in links {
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
                    modified: (timestamp.secs(), timestamp.subsec_nanos()),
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
        result.insert(id.clone(), entries);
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
    for (id, entries) in &batch {
        let link = links
            .get(id)
            .filter(|v| v.lifecycle == DATA_REPOSITORY_LIFECYCLE_AVAILABLE)
            .ok_or(UNLINKED)?;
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
    for (id, entries) in batch {
        links
            .get_mut(&id)
            .expect("checked under the same lock")
            .imported
            .extend(entries);
    }
    Ok(changed)
}
