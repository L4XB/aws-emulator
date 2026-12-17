// SPDX-License-Identifier: CC0-1.0

//! Regional Image Builder lifecycle policy definitions. This module does not run cleanup jobs.

use crate::ops::types::{
    Filter, LifecyclePolicy, LifecyclePolicyDetail, LifecyclePolicyResourceSelection,
    LifecyclePolicySummary,
};
use aws_smithy_types::DateTime;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Bound the number of definitions held in memory, like the other Image Builder stores.
pub const MAX_LIFECYCLE_POLICIES: usize = 1_000;

/// The mutable part of a policy. Updates replace every member.
#[derive(Debug)]
pub struct LifecycleRules {
    pub description: Option<String>,
    pub status: Option<String>,
    pub execution_role: String,
    pub resource_type: String,
    pub details: Vec<LifecyclePolicyDetail>,
    pub selection: LifecyclePolicyResourceSelection,
}

/// One stored lifecycle policy. Tags are shared with the generic tagging operations.
#[derive(Debug)]
pub struct LifecycleRecord {
    pub region: String,
    pub arn: String,
    pub name: String,
    pub rules: LifecycleRules,
    pub tags: Option<BTreeMap<String, String>>,
    pub created: DateTime,
    pub updated: Option<DateTime>,
}

pub fn lifecycle_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("lifecycle-policy/{}", super::normalized_name(name)),
    )
}

fn ordered(map: &Option<HashMap<String, String>>) -> Option<BTreeMap<&str, &str>> {
    map.as_ref()
        .map(|m| m.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect())
}

impl LifecycleRules {
    /// Check combinations not expressible as individual field constraints in Smithy.
    pub fn validate(&self) -> Result<(), &'static str> {
        let s = &self.selection;
        if s.recipes.is_some() == s.tag_map.is_some()
            || s.tag_map.as_ref().is_some_and(HashMap::is_empty)
        {
            return Err("Specify either recipes or a nonempty tag map for resource selection.");
        }
        let mut seen = BTreeSet::new();
        for detail in &self.details {
            let action = detail.action.r#type.as_str();
            let filter = &detail.filter;
            if !seen.insert(action) {
                return Err("A lifecycle action can occur only once.");
            }
            if action != "DELETE" {
                if self.resource_type == "CONTAINER_IMAGE" {
                    return Err("Container images support only DELETE.");
                }
                if detail
                    .action
                    .include_resources
                    .as_ref()
                    .is_some_and(|r| r.snapshots || r.containers)
                {
                    return Err("Only DELETE can include snapshots or containers.");
                }
            }
            if filter.r#type == "COUNT"
                && (action != "DELETE" || filter.unit.is_some() || filter.retain_at_least.is_some())
            {
                return Err("COUNT requires DELETE without a time unit or retainAtLeast.");
            }
            if filter.r#type == "AGE" && filter.unit.is_none() {
                return Err("AGE requires a time unit.");
            }
        }
        Ok(())
    }

    /// Keep a compact digest of all request members, independent of tag map iteration order.
    pub fn fingerprint(
        &self,
        identity: &str,
        tags: Option<&BTreeMap<String, String>>,
        dry_run: bool,
    ) -> String {
        let mut h = Sha256::new();
        h.update(format!(
            "{:?}",
            (
                identity,
                tags,
                dry_run,
                &self.description,
                &self.status,
                &self.execution_role,
                &self.resource_type,
                ordered(&self.selection.tag_map),
                &self.selection.recipes
            )
        ));
        for rule in &self.details {
            h.update(format!("{:?}", (&rule.action, &rule.filter)));
            if let Some(ex) = &rule.exclusion_rules {
                h.update(format!("{:?}", ordered(&ex.tag_map)));
                if let Some(amis) = &ex.amis {
                    h.update(format!(
                        "{:?}",
                        (
                            amis.is_public,
                            &amis.regions,
                            &amis.shared_accounts,
                            &amis.last_launched,
                            ordered(&amis.tag_map)
                        )
                    ));
                }
            }
        }
        hex::encode(h.finalize())
    }

    fn status(&self) -> &str {
        self.status.as_deref().unwrap_or("ENABLED")
    }
}

impl LifecycleRecord {
    pub fn summary(&self) -> LifecyclePolicySummary {
        LifecyclePolicySummary {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: self.rules.description.clone(),
            status: Some(self.rules.status().to_owned()),
            execution_role: Some(self.rules.execution_role.clone()),
            resource_type: Some(self.rules.resource_type.clone()),
            date_created: Some(self.created),
            date_updated: self.updated,
            date_last_run: None,
            tags: Some(super::reported_tags(self.tags.as_ref())),
        }
    }

    pub fn view(&self) -> LifecyclePolicy {
        let s = self.summary();
        LifecyclePolicy {
            arn: s.arn,
            name: s.name,
            description: s.description,
            status: s.status,
            execution_role: s.execution_role,
            resource_type: s.resource_type,
            date_created: s.date_created,
            date_updated: s.date_updated,
            date_last_run: s.date_last_run,
            tags: s.tags,
            policy_details: Some(self.rules.details.clone()),
            resource_selection: Some(self.rules.selection.clone()),
        }
    }

    pub fn matches(&self, filter: &Filter) -> bool {
        let value = match filter.name.as_deref() {
            Some("name") => self.name.as_str(),
            Some("status") => self.rules.status(),
            Some("resourceType") => self.rules.resource_type.as_str(),
            _ => return false,
        };
        filter.values.iter().flatten().any(|v| v == value)
    }
}
