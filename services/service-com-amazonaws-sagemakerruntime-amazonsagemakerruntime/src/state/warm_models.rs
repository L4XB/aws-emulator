// SPDX-License-Identifier: CC0-1.0

//! Bounded, engine-local warm model storage for real-time multi-model endpoints.
//! Only a successfully loaded artifact may be shared. Each invocation still runs inference
//! on its own request and follows the ordinary response and capture paths.
//!
//! The emulator uses deterministic LRU replacement in lieu of host resource pressure.
//! See https://docs.aws.amazon.com/sagemaker/latest/dg/multi-model-caching.html

use service_com_amazonaws_sagemaker_sagemaker::state::{self, ServedArtifact, ServingVariant};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::SystemTime;

const MAX_TARGETS: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Target {
    region: String,
    endpoint: String,
    created: SystemTime,
    modified: SystemTime,
    config: String,
    variant: String,
    model: String,
    model_created: SystemTime,
    uri: String,
}

impl Target {
    /// This is called after target resolution. A bare prefix or a non-pool model is never cached.
    pub(super) fn resolved<Eng: Send + Sync + 'static>(
        engine: &Eng,
        region: &str,
        endpoint_name: &str,
        variant: &ServingVariant,
    ) -> Option<Self> {
        let control = state::service_state(engine)?;
        let store = control.lock();
        let endpoint = store.endpoints.get(endpoint_name)?;
        let model = store.models.get(&variant.model_name)?;
        let uri = &variant.model_data.as_ref()?.uri;
        let container = model
            .primary_container
            .iter()
            .chain(model.containers.iter().flatten())
            .find(|c| c.mode.as_deref() == Some("MultiModel"))?;
        let prefix = container.model_data_url.as_deref()?;
        let relative = uri.strip_prefix(prefix)?;
        if relative.is_empty() || (!prefix.ends_with('/') && !relative.starts_with('/')) {
            return None;
        }
        let mode = container
            .multi_model_config
            .as_ref()
            .and_then(|cfg| cfg.model_cache_setting.as_deref());
        if !matches!(mode, None | Some("Enabled")) {
            return None;
        }
        Some(Self {
            region: region.to_owned(),
            endpoint: endpoint.arn.clone(),
            created: endpoint.creation_time,
            modified: endpoint.last_modified_time,
            config: endpoint.config_name.clone(),
            variant: variant.variant_name.clone(),
            model: model.arn.clone(),
            model_created: model.creation_time,
            uri: uri.clone(),
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct WarmModels(VecDeque<(Target, Arc<ServedArtifact>)>);

impl WarmModels {
    pub(super) fn get(&mut self, key: &Target) -> Option<Arc<ServedArtifact>> {
        let i = self.0.iter().position(|(entry, _)| entry == key)?;
        let (target, model) = self.0.remove(i)?;
        self.0.push_back((target, Arc::clone(&model)));
        Some(model)
    }

    /// Concurrent successful loads converge on the first published instance. The lock
    /// is never held across an object read, decompression or inference.
    pub(super) fn publish(
        &mut self,
        key: Target,
        model: Arc<ServedArtifact>,
    ) -> Arc<ServedArtifact> {
        if let Some(resident) = self.get(&key) {
            return resident;
        }
        if self.0.len() == MAX_TARGETS {
            self.0.pop_front();
        }
        self.0.push_back((key, Arc::clone(&model)));
        model
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn key(index: usize) -> Target {
        Target {
            region: "us-east-1".into(),
            endpoint: "pool".into(),
            created: UNIX_EPOCH,
            modified: UNIX_EPOCH,
            config: "current".into(),
            variant: "shared".into(),
            model: "estimators".into(),
            model_created: UNIX_EPOCH,
            uri: format!("s3://models/customer-{index}.tar.gz"),
        }
    }

    fn artifact(intercept: f64) -> Arc<ServedArtifact> {
        Arc::new(ServedArtifact::Model(state::ServedModel::Fitted(
            state::LinearModel {
                weights: vec![3.0],
                intercept,
                epochs: 1,
                link: state::ObjectiveLink::Identity,
            },
        )))
    }

    #[test]
    fn only_a_selected_deployment_can_reuse_an_artifact() {
        let mut models = WarmModels::default();
        let k = key(1);
        let first = models.publish(k.clone(), artifact(1.0));
        for other in [
            Target {
                region: "us-west-2".into(),
                ..k.clone()
            },
            Target {
                endpoint: "sibling".into(),
                ..k.clone()
            },
            Target {
                config: "updated".into(),
                ..k.clone()
            },
            Target {
                modified: UNIX_EPOCH + Duration::from_secs(1),
                ..k.clone()
            },
            Target {
                created: UNIX_EPOCH + Duration::from_secs(1),
                ..k.clone()
            },
            Target {
                model_created: UNIX_EPOCH + Duration::from_secs(1),
                ..k.clone()
            },
            Target {
                variant: "candidate".into(),
                ..k.clone()
            },
            Target {
                model: "alternatives".into(),
                ..k.clone()
            },
            key(2),
        ] {
            assert!(models.get(&other).is_none());
        }
        assert!(Arc::ptr_eq(&first, &models.get(&k).unwrap()));
        assert!(WarmModels::default().get(&k).is_none());
    }

    #[test]
    fn late_completions_keep_the_resident_artifact() {
        let mut models = WarmModels::default();
        let resident = models.publish(key(0), artifact(10.0));
        let other = models.publish(key(0), artifact(20.0));
        assert!(Arc::ptr_eq(&resident, &other));
        assert_eq!(models.0.len(), 1);
    }

    #[test]
    fn hitting_a_model_moves_it_past_the_eviction_boundary() {
        let mut models = WarmModels::default();
        for i in 0..MAX_TARGETS {
            models.publish(key(i), artifact(i as f64));
        }
        assert!(models.get(&key(0)).is_some());
        models.publish(key(MAX_TARGETS), artifact(42.0));
        assert!(models.get(&key(1)).is_none());
        assert!(models.get(&key(0)).is_some());
        assert_eq!(models.0.len(), MAX_TARGETS);
    }
}
