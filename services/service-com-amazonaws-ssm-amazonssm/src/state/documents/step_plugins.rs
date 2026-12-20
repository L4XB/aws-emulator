// SPDX-License-Identifier: CC0-1.0

//! WHICH plugin or action a step of a caller-supplied document body may name.
//!
//! A step names the work Systems Manager performs for it: a command document's step names the
//! AGENT PLUGIN that runs on the node (`aws:runShellScript`), and a runbook's step names the
//! AUTOMATION ACTION the service itself performs (`aws:executeAwsApi`). Both vocabularies are
//! published and closed — the "command document plugin reference" and the "Automation action
//! reference" of the AWS Systems Manager User Guide list them — so a step naming something
//! outside them names work nothing could ever perform, and the body is refused rather than
//! registered as a version no node and no automation can run.
//!
//! RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
//! `ssm-create-document-schema-2-2-plugin-and-type-refusals` step `task#1`): a schema 2.2
//! command document whose step names a plugin Systems Manager does not publish is refused
//! `InvalidDocumentContent` carrying [`unknown_plugin_message`], and no document is created.
//!
//! The reading is the one every other step rule of this crate takes: the steps of a schema 2.x
//! or 0.3 body are the elements of its `mainSteps` sequence, each with its own `action`, and
//! the steps of a schema 1.2 body are the `runtimeConfig` plugin entries, whose KEYS are the
//! plugin names ([`super::super::document_platforms`] reads the same two spellings for the
//! platforms a step runs on).

use super::{mapping_get, scalar_string};

/// The agent plugins a COMMAND document's steps may name.
///
/// Source: the "command document plugin reference" of the AWS Systems Manager User Guide,
/// which documents one section per plugin, together with the plugins Patch Manager and
/// Distributor publish their own documents against (`aws:runPatchBaseline`,
/// `aws:configurePackage`) and the schema 1.2 spelling of the CloudWatch one
/// (`aws:cloudWatch`, which later schemas name `aws:configureCloudWatch`).
pub const COMMAND_DOCUMENT_PLUGINS: &[&str] = &[
    "aws:applications",
    "aws:cloudWatch",
    "aws:configureCloudWatch",
    "aws:configureDocker",
    "aws:configurePackage",
    "aws:domainJoin",
    "aws:downloadContent",
    "aws:psModule",
    "aws:refreshAssociation",
    "aws:runDockerAction",
    "aws:runDocument",
    "aws:runPatchBaseline",
    "aws:runPowerShellScript",
    "aws:runShellScript",
    "aws:softwareInventory",
    "aws:updateAgent",
    "aws:updateSsmAgent",
];

/// Whether `action` names work Systems Manager publishes for a document step: one of the
/// agent plugins ([`COMMAND_DOCUMENT_PLUGINS`]) or one of the Automation actions
/// (`crate::state::execution_previews::is_published_automation_action`).
///
/// Both vocabularies are read together rather than per document type, because a body names its
/// own schema and a type may carry either generation's steps: what decides the refusal is
/// whether the name is published at all.
#[must_use]
pub fn is_published_step_action(action: &str) -> bool {
    COMMAND_DOCUMENT_PLUGINS.contains(&action)
        || crate::state::execution_previews::is_published_automation_action(action)
}

/// The first step action `content` declares that Systems Manager publishes no plugin or
/// action for ([`is_published_step_action`]), or `None` when every step it declares names one.
///
/// A step that names NO action at all is not this check's to refuse — a body carrying one is
/// refused for the member it is missing ([`super::step_details`]) — so an empty action is
/// passed over here.
#[must_use]
pub fn unpublished_step_action(content: &str) -> Option<String> {
    let document = super::load_single_document(content).ok()?;
    let map = document.as_hash()?;
    declared_actions(map)
        .into_iter()
        .find(|action| !action.is_empty() && !is_published_step_action(action))
}

/// The action each step `map` declares, in the body's own order: the `action` of every
/// `mainSteps` element, or the KEYS of the `runtimeConfig` plugin entries a schema 1.2 body
/// declares its steps as.
fn declared_actions(map: &::yaml_rust2::yaml::Hash) -> Vec<String> {
    if let Some(steps) = mapping_get(map, super::DOCUMENT_MAIN_STEPS).and_then(::yaml_rust2::Yaml::as_vec)
    {
        return steps
            .iter()
            .filter_map(|step| {
                let step = step.as_hash()?;
                mapping_get(step, super::STEP_MEMBER_ACTION).and_then(scalar_string)
            })
            .collect();
    }
    mapping_get(map, super::DOCUMENT_RUNTIME_CONFIG)
        .and_then(::yaml_rust2::Yaml::as_hash)
        .map(|plugins| {
            plugins
                .keys()
                .filter_map(::yaml_rust2::Yaml::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// How this service states that a step names work it publishes nothing for.
///
/// RECORDED BEHAVIOUR: the sentence is the fixed text `Unknown plugin name: ` and the action
/// the step declared, which is the only part of the request it carries — a caller is told
/// which name is not one, not which names are.
#[must_use]
pub fn unknown_plugin_message(action: &str) -> String {
    format!("Unknown plugin name: {action}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the plugin and action vocabularies are closed, so a step naming work Systems
    /// Manager publishes is admitted and one naming anything else is not — whichever
    /// generation's spelling the body declares its steps in.
    #[test]
    fn only_a_published_plugin_or_action_is_admitted() {
        // (case, the body, the action the reading refuses)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a command step naming a published plugin",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"s","action":"aws:runShellScript"}]}"#
                    .to_string(),
                None,
            ),
            (
                "a runbook step naming a published action",
                r#"{"schemaVersion":"0.3","mainSteps":[{"name":"s","action":"aws:executeAwsApi"}]}"#
                    .to_string(),
                None,
            ),
            (
                "a schema 1.2 plugin entry naming a published plugin",
                r#"{"schemaVersion":"1.2","runtimeConfig":{"aws:runShellScript":{"properties":[]}}}"#
                    .to_string(),
                None,
            ),
            (
                "a command step naming no published plugin",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"s","action":"aws:doesNotExist"}]}"#
                    .to_string(),
                Some("aws:doesNotExist"),
            ),
            (
                "a step naming a plugin outside the namespace",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"s","action":"runShellScript"}]}"#
                    .to_string(),
                Some("runShellScript"),
            ),
            (
                "a schema 1.2 plugin entry naming no published plugin",
                r#"{"schemaVersion":"1.2","runtimeConfig":{"aws:doesNotExist":{"properties":[]}}}"#
                    .to_string(),
                Some("aws:doesNotExist"),
            ),
            (
                "the FIRST unpublished action of several steps",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"a","action":"aws:runShellScript"},
                   {"name":"b","action":"aws:nope"},{"name":"c","action":"aws:alsoNope"}]}"#
                    .to_string(),
                Some("aws:nope"),
            ),
            (
                "a step declaring no action at all",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"s"}]}"#.to_string(),
                None,
            ),
            (
                "a body declaring no step at all",
                r#"{"schemaVersion":"2.2","description":"nothing runs"}"#.to_string(),
                None,
            ),
        ];
        for (case, content, expected) in rows {
            let found = unpublished_step_action(&content);
            assert_eq!(
                found.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }
}
