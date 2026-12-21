// SPDX-License-Identifier: CC0-1.0

//! Regional, immutable Studio lifecycle configurations. Scripts are opaque registration data.

use std::time::SystemTime;

use crate::ops::types::{ResourceSpec, Tag, UserSettings};

/// Local resource bound per engine, across all regions.
pub const STORE_LIMIT: usize = 1_000;

#[derive(Clone, Debug)]
pub struct StudioConfig {
    pub name: String,
    pub arn: String,
    pub region: String,
    pub app_type: String,
    pub content: String,
    pub created: SystemTime,
    pub tags: Vec<Tag>,
}

pub fn arn(region: &str, name: &str) -> String {
    super::resource_arn(region, "studio-lifecycle-config", name)
}

fn selected(spec: &Option<ResourceSpec>, arn: &str) -> bool {
    spec.as_ref()
        .and_then(|r| r.lifecycle_config_arn.as_deref())
        == Some(arn)
}

fn attached(settings: &UserSettings, arn: &str) -> bool {
    let uses = |resource: &Option<ResourceSpec>, names: &Option<Vec<String>>| {
        selected(resource, arn) || names.iter().flatten().any(|name| name == arn)
    };
    settings
        .jupyter_server_app_settings
        .as_ref()
        .is_some_and(|s| uses(&s.default_resource_spec, &s.lifecycle_config_arns))
        || settings
            .kernel_gateway_app_settings
            .as_ref()
            .is_some_and(|s| uses(&s.default_resource_spec, &s.lifecycle_config_arns))
        || settings.jupyter_lab_app_settings.as_ref().is_some_and(|s| {
            uses(&s.default_resource_spec, &s.lifecycle_config_arns)
                || s.built_in_lifecycle_config_arn.as_deref() == Some(arn)
        })
        || settings.code_editor_app_settings.as_ref().is_some_and(|s| {
            uses(&s.default_resource_spec, &s.lifecycle_config_arns)
                || s.built_in_lifecycle_config_arn.as_deref() == Some(arn)
        })
}

/// The caller holds the service lock until checking and removing the config are complete.
pub fn in_use(store: &mut super::ComAmazonawsSagemakerSagemakerState, arn: &str) -> bool {
    let now = SystemTime::now();
    store
        .domains
        .values()
        .any(|domain| attached(&domain.default_user_settings, arn))
        || store
            .user_profiles
            .values()
            .filter_map(|p| p.user_settings.as_ref())
            .any(|s| attached(s, arn))
        || store.apps.values_mut().any(|app| {
            if !selected(&app.resource_spec, arn) {
                return false;
            }
            app.settle_status(now);
            !super::app::APP_RESTARTABLE_STATUSES.contains(&app.status.as_str())
        })
}
