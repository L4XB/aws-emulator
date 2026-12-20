// SPDX-License-Identifier: CC0-1.0

//! A bounded in-process file-close stimulus for FSx for Lustre. This is not a
//! new wire operation or a mount. Only regular files on available S3 links are
//! represented. Local writes use the link's NEW, CHANGED and DELETED policy.
//! https://docs.aws.amazon.com/fsx/latest/APIReference/API_AutoExportPolicy.html

use super::{
    parse_s3_data_repository_path, s3_data_repository::embedded_client, service_state,
    DataRepositoryAssociationRecord, DATA_REPOSITORY_LIFECYCLE_AVAILABLE, LIFECYCLE_AVAILABLE,
};
use bytes::Bytes;
use smithy_server_runtime::EmbeddedEmulator;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::Mutex;

const LIMIT: &str = "The change exceeds the emulator file capacity.";
const PATH: &str = "A regular file must be inside one available Lustre association.";
const IO: &str = "The in-process S3 export did not complete.";
const MAX_FILE: usize = 1 << 20;
const MAX_BYTES: usize = 8 << 20;
const MAX_ENTRIES: usize = 1024;

/// Entries with no bytes shadow imported metadata after local removal.
#[derive(Clone, Debug, Default)]
pub(crate) struct LocalFiles {
    files: BTreeMap<String, Option<Bytes>>,
    gate: Arc<Mutex<()>>,
}

impl DataRepositoryAssociationRecord {
    fn relative_key(&self, path: &str) -> Option<String> {
        let base = self
            .file_system_path
            .as_deref()
            .unwrap_or("/")
            .trim_end_matches('/');
        let relative = path.strip_prefix(base)?.strip_prefix('/')?;
        if relative
            .split('/')
            .any(|p| matches!(p, "" | "." | "..") || p.contains('\0'))
        {
            return None;
        }
        let root = parse_s3_data_repository_path(&self.data_repository_path)?;
        let prefix = root.prefix.trim_end_matches('/');
        let key = if prefix.is_empty() {
            relative.to_owned()
        } else {
            format!("{prefix}/{relative}")
        };
        (key.len() <= 1024).then_some(key)
    }

    /// The last local write, if any. This never hydrates imported objects from S3.
    pub fn locally_written_file(&self, path: &str) -> Option<Bytes> {
        self.local.files.get(&self.relative_key(path)?)?.clone()
    }

    fn classify(&self, key: &str, body: &Option<Bytes>) -> Result<&'static str, &'static str> {
        let exists = self
            .local
            .files
            .get(key)
            .map_or_else(|| self.imported.contains_key(key), Option::is_some);
        let used = self
            .local
            .files
            .iter()
            .filter(|(k, _)| k.as_str() != key)
            .filter_map(|(_, data)| data.as_ref())
            .map(Bytes::len)
            .sum::<usize>();
        if (self.local.files.len() >= MAX_ENTRIES && !self.local.files.contains_key(key))
            || body
                .as_ref()
                .is_some_and(|b| b.len() > MAX_FILE || used + b.len() > MAX_BYTES)
        {
            return Err(LIMIT);
        }
        match (exists, body) {
            (false, Some(_)) => Ok("NEW"),
            (true, Some(_)) => Ok("CHANGED"),
            (true, None) => Ok("DELETED"),
            (false, None) => Err("The file does not exist."),
        }
    }
}

/// Submit a completed local file write or removal to an engine and its own
/// embedded router. Returns whether S3 was updated. Only the emulator derives
/// the event, object key and destination from the association and old state.
/// Writers on one association are serialized. Never hold the FSx state lock
/// across a call to S3, which can publish an import callback to this engine.
pub async fn change_file(
    engine: &engine::InMemoryEngine,
    router: &EmbeddedEmulator,
    file_system_id: &str,
    path: &str,
    body: Option<Bytes>,
) -> Result<bool, &'static str> {
    let store = service_state(engine).ok_or(PATH)?;
    let (id, gate) = {
        let mut state = store.lock();
        state.settle_due_transitions();
        let mut links = state.data_repository_associations.values().filter(|link| {
            link.file_system_id == file_system_id && link.relative_key(path).is_some()
        });
        let link = links.next().ok_or(PATH)?;
        if links.next().is_some() {
            return Err(PATH);
        }
        (link.association_id.clone(), link.local.gate.clone())
    };
    let _writer = gate.lock().await;
    let (key, bucket, region, export) = {
        let mut state = store.lock();
        state.settle_due_transitions();
        let fs = state.file_systems.get(file_system_id).ok_or(PATH)?;
        let link = state.data_repository_associations.get(&id).ok_or(PATH)?;
        if fs.file_system_type != "LUSTRE"
            || fs.lifecycle != LIFECYCLE_AVAILABLE
            || link.lifecycle != DATA_REPOSITORY_LIFECYCLE_AVAILABLE
            || !Arc::ptr_eq(&link.local.gate, &gate)
        {
            return Err(PATH);
        }
        let key = link.relative_key(path).ok_or(PATH)?;
        let event = link.classify(&key, &body)?;
        let root = parse_s3_data_repository_path(&link.data_repository_path).ok_or(PATH)?;
        let region = link.resource_arn.split(':').nth(3).ok_or(PATH)?.to_owned();
        let export = link
            .s3
            .as_ref()
            .and_then(|cfg| cfg.auto_export_policy.as_ref())
            .and_then(|policy| policy.events.as_ref())
            .is_some_and(|events| events.iter().any(|e| e == event));
        (key, root.bucket, region, export)
    };
    if export {
        let s3 = embedded_client(router, &region);
        if let Some(data) = &body {
            s3.put_object()
                .bucket(bucket)
                .key(&key)
                .body(data.clone().into())
                .send()
                .await
                .map_err(|_| IO)?;
        } else {
            s3.delete_object()
                .bucket(bucket)
                .key(&key)
                .send()
                .await
                .map_err(|_| IO)?;
        }
    }
    let mut state = store.lock();
    let link = state
        .data_repository_associations
        .get_mut(&id)
        .ok_or(PATH)?;
    if !Arc::ptr_eq(&link.local.gate, &gate) {
        return Err(PATH);
    }
    if body.is_none() && !link.imported.contains_key(&key) {
        link.local.files.remove(&key);
    } else {
        link.local.files.insert(key, body);
    }
    link.generation = link.generation.wrapping_add(1);
    Ok(export)
}
