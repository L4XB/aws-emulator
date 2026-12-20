// SPDX-License-Identifier: CC0-1.0

//! Bounded residency of successfully loaded multi-model estimators.
//! The eviction order is a local policy. Real fleets can evict on memory pressure.

use super::sagemaker::state::{self, ModelDataForm, ServedArtifact, ServingVariant};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::SystemTime;

// A small service-wide bound in addition to the loader's artifact size limits.
const CAPACITY: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Key {
    region: String,
    endpoint: String,
    created: SystemTime,
    deployed: SystemTime,
    config: String,
    variant: String,
    model: String,
    registered: SystemTime,
    object: String,
}

/// Only a resolved target in a multi-model container can use a resident artifact.
/// Recreated endpoints and models get fresh identities even when their names are reused.
pub(super) fn key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    name: &str,
    variant: &ServingVariant,
) -> Option<Key> {
    let location = variant.model_data.as_ref()?;
    if location.form != ModelDataForm::CompressedArchive {
        return None;
    }
    let control = state::service_state(engine)?;
    let store = control.lock();
    let endpoint = store.endpoints.get(name)?;
    let model = store.models.get(&variant.model_name)?;
    let container = model
        .primary_container
        .iter()
        .chain(model.containers.iter().flatten())
        .find(|c| {
            c.model_data_url
                .as_deref()
                .is_some_and(|url| !url.is_empty())
        })?;
    if container.mode.as_deref() != Some("MultiModel") {
        return None;
    }
    let setting = container
        .multi_model_config
        .as_ref()
        .and_then(|cfg| cfg.model_cache_setting.as_deref());
    if !matches!(setting, None | Some("Enabled")) {
        return None;
    }
    Some(Key {
        region: region.to_owned(),
        endpoint: endpoint.arn.clone(),
        created: endpoint.creation_time,
        deployed: endpoint.in_service_at,
        config: endpoint.config_name.clone(),
        variant: variant.variant_name.clone(),
        model: model.arn.clone(),
        registered: model.creation_time,
        object: location.uri.clone(),
    })
}

#[derive(Debug, Default)]
pub(super) struct Cache(VecDeque<(Key, Arc<ServedArtifact>)>);

impl Cache {
    pub(super) fn get(&mut self, key: &Key) -> Option<Arc<ServedArtifact>> {
        let index = self.0.iter().position(|(id, _)| id == key)?;
        let entry = self.0.remove(index)?;
        let artifact = Arc::clone(&entry.1);
        self.0.push_back(entry);
        Some(artifact)
    }

    /// Keep a concurrent successful load if another worker finished first.
    pub(super) fn insert(&mut self, key: Key, loaded: Arc<ServedArtifact>) -> Arc<ServedArtifact> {
        if let Some(resident) = self.get(&key) {
            return resident;
        }
        if self.0.len() >= CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back((key, Arc::clone(&loaded)));
        loaded
    }
}
