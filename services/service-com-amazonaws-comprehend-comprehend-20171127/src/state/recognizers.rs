// SPDX-License-Identifier: CC0-1.0

//! Regional, version-scoped recognizers, with a clock-driven training lifecycle.

use super::{
    datetime_parts, epoch_parts, CLASSIFIER_DELETING_SPAN, CLASSIFIER_STOPPING_SPAN,
    CLASSIFIER_SUBMITTED_SPAN, CLASSIFIER_TRAINING_SPAN,
};
use crate::ops::types::*;
use std::collections::BTreeMap;
use std::time::SystemTime;

pub(crate) mod corpus;
pub(crate) use corpus::validate;
use corpus::Lexicon;
use std::sync::Arc;

const MODEL_LIMIT: usize = 128;
const MAX_STORED_FORMS: usize = 200_000;

/// One concrete version. Its local training result is exposed only after training.
#[derive(Debug)]
pub(crate) struct Model {
    pub(crate) tags: Vec<Tag>,
    pub(crate) region: String,
    pub(crate) name: String,
    pub(crate) seq: u64,
    pub(crate) properties: EntityRecognizerProperties,
    token: Option<String>,
    request: [u8; 32],
    created: SystemTime,
    stop: Option<SystemTime>,
    deletion: Option<SystemTime>,
    outcome: Result<Arc<Lexicon>, &'static str>,
}

impl Model {
    pub(crate) fn trained(&self) -> Option<Arc<Lexicon>> {
        self.outcome
            .as_ref()
            .ok()
            .filter(|_| self.status() == "TRAINED")
            .cloned()
    }

    pub(crate) fn status(&self) -> &str {
        self.properties.status.as_deref().unwrap_or("SUBMITTED")
    }

    pub(crate) fn matches(&self, filter: &EntityRecognizerFilter) -> bool {
        let submitted = epoch_parts(self.created);
        filter
            .recognizer_name
            .as_ref()
            .is_none_or(|n| n == &self.name)
            && filter.status.as_deref().is_none_or(|s| s == self.status())
            && filter
                .submit_time_before
                .as_ref()
                .is_none_or(|t| submitted < datetime_parts(t))
            && filter
                .submit_time_after
                .as_ref()
                .is_none_or(|t| submitted > datetime_parts(t))
    }

    pub(crate) fn stop(&mut self, now: SystemTime) -> bool {
        match self.status() {
            "STOP_REQUESTED" => true,
            "SUBMITTED" | "TRAINING" => {
                self.stop = Some(now);
                self.properties.status = Some("STOP_REQUESTED".into());
                true
            }
            _ => false,
        }
    }

    pub(crate) fn delete(&mut self, now: SystemTime) -> bool {
        match self.status() {
            "DELETING" => true,
            "TRAINED" | "IN_ERROR" | "STOPPED" => {
                self.deletion = Some(now + CLASSIFIER_DELETING_SPAN);
                self.properties.status = Some("DELETING".into());
                true
            }
            _ => false,
        }
    }

    fn settle(&mut self, now: SystemTime) {
        if self.deletion.is_some() {
            return;
        }
        let start = self.created + CLASSIFIER_SUBMITTED_SPAN;
        let end = start + CLASSIFIER_TRAINING_SPAN;
        let p = &mut self.properties;
        if let Some(stop) = self.stop {
            let at = stop + CLASSIFIER_STOPPING_SPAN;
            if now >= at {
                p.end_time = Some(at.into());
                p.status = Some("STOPPED".into());
                if p.training_start_time.is_some() {
                    p.training_end_time = Some(at.into());
                }
            }
        } else if now >= start && p.end_time.is_none() {
            p.training_start_time = Some(start.into());
            if now < end {
                p.status = Some("TRAINING".into());
            } else {
                p.training_end_time = Some(end.into());
                p.end_time = Some(end.into());
                match &self.outcome {
                    Ok(model) => {
                        p.status = Some("TRAINED".into());
                        p.recognizer_metadata = Some(model.metadata());
                    }
                    Err(reason) => {
                        p.status = Some("IN_ERROR".into());
                        p.message = Some((*reason).into());
                    }
                }
            }
        }
    }
}

#[derive(Default, Debug)]
pub(crate) struct Registry {
    pub(crate) models: BTreeMap<String, Model>,
    seq: u64,
}

pub(crate) enum Conflict {
    Token,
    InUse,
    Limit,
}

impl Registry {
    pub(crate) fn settle(&mut self, now: SystemTime) {
        self.models.retain(|_, model| {
            model.settle(now);
            model.deletion.is_none_or(|at| now < at)
        });
    }

    /// Check once before any I/O and again under the insertion lock.
    fn existing(
        &mut self,
        region: &str,
        arn: &str,
        token: Option<&str>,
        request: &[u8; 32],
    ) -> Result<bool, Conflict> {
        self.settle(SystemTime::now());
        if let Some(token) = token {
            if let Some((held, item)) = self
                .models
                .iter()
                .find(|(_, model)| model.region == region && model.token.as_deref() == Some(token))
            {
                return if held == arn && &item.request == request {
                    Ok(true)
                } else {
                    Err(Conflict::Token)
                };
            }
        }
        if self.models.contains_key(arn) {
            return Err(Conflict::InUse);
        }
        if self.models.len() >= MODEL_LIMIT {
            return Err(Conflict::Limit);
        }
        Ok(false)
    }

    pub(crate) fn summaries(&self, region: &str) -> Vec<(u64, EntityRecognizerSummary)> {
        let mut grouped: BTreeMap<&str, (i32, &Model)> = BTreeMap::new();
        for model in self.models.values().filter(|m| m.region == region) {
            let (n, newest) = grouped.entry(&model.name).or_insert((0, model));
            *n += 1;
            if model.seq > newest.seq {
                *newest = model;
            }
        }
        grouped
            .into_iter()
            .map(|(name, (count, latest))| {
                (
                    latest.seq,
                    EntityRecognizerSummary {
                        recognizer_name: Some(name.into()),
                        number_of_versions: Some(count),
                        latest_version_created_at: Some(latest.created.into()),
                        latest_version_name: latest.properties.version_name.clone(),
                        latest_version_status: latest.properties.status.clone(),
                    },
                )
            })
            .collect()
    }
}

/// Select one page using an exclusive sequence cursor, even after a deletion.
pub(crate) fn page<T>(
    mut rows: Vec<(u64, T)>,
    token: Option<&str>,
    max: Option<i32>,
    descending: bool,
) -> Result<(Vec<T>, Option<String>), &'static str> {
    let count = usize::try_from(max.unwrap_or(100)).map_err(|_| "Invalid MaxResults.")?;
    if !(1..=500).contains(&count) {
        return Err("Invalid MaxResults.");
    }
    if let Some(key) = token {
        let seq = super::decode_page_cursor(key).ok_or("Malformed NextToken.")?;
        rows.retain(|(n, _)| if descending { *n < seq } else { *n > seq });
    }
    rows.sort_unstable_by_key(|(n, _)| *n);
    if descending {
        rows.reverse();
    }
    let more = rows.len() > count;
    rows.truncate(count);
    let next = rows
        .last()
        .filter(|_| more)
        .map(|(n, _)| super::encode_page_cursor(*n));
    Ok((rows.into_iter().map(|(_, item)| item).collect(), next))
}

pub(crate) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &engine::ServiceState<super::ComAmazonawsComprehendComprehend20171127State>,
    region: &str,
    input: CreateEntityRecognizerInput,
) -> Result<String, Conflict> {
    use sha2::{Digest, Sha256};
    let mut resource = format!("entity-recognizer/{}", input.recognizer_name);
    if let Some(version) = &input.version_name {
        resource.push_str("/version/");
        resource.push_str(version);
    }
    let arn = emulator_server::emulator_arn("comprehend", region, &resource);
    // Only an in-memory equality check within the lifetime of this process.
    let request: [u8; 32] = Sha256::digest(format!("{input:?}").as_bytes()).into();
    let token = input.client_request_token.as_deref();
    if state
        .lock()
        .recognizers
        .existing(region, &arn, token, &request)?
    {
        return Ok(arn);
    }
    let outcome = corpus::train(ctx, region, &input.input_data_config)
        .await
        .map(Arc::new);
    let mut store = state.lock();
    let registry = &mut store.recognizers;
    if registry.existing(region, &arn, token, &request)? {
        return Ok(arn);
    }
    if let Ok(model) = &outcome {
        let held: usize = registry
            .models
            .values()
            .filter_map(|m| m.outcome.as_ref().ok())
            .map(|model| model.size())
            .sum();
        if held + model.size() > MAX_STORED_FORMS {
            return Err(Conflict::Limit);
        }
    }
    let created = SystemTime::now();
    registry.seq += 1;
    let properties = EntityRecognizerProperties {
        entity_recognizer_arn: Some(arn.clone()),
        language_code: Some(input.language_code),
        status: Some("SUBMITTED".into()),
        submit_time: Some(created.into()),
        input_data_config: Some(input.input_data_config),
        data_access_role_arn: Some(input.data_access_role_arn),
        version_name: input.version_name,
        ..Default::default()
    };
    registry.models.insert(
        arn.clone(),
        Model {
            seq: registry.seq,
            region: region.into(),
            request,
            created,
            properties,
            outcome,
            token: input.client_request_token,
            name: input.recognizer_name,
            tags: input.tags.unwrap_or_default(),
            stop: None,
            deletion: None,
        },
    );
    Ok(arn)
}
