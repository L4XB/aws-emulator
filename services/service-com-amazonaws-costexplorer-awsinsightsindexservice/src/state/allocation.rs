// SPDX-License-Identifier: CC0-1.0

//! Cost allocation is a property of a key. The owner services remain the source of
//! resource tags. Discover their current keys via the same view as GetTagKeys.
//! The emulator has no billing ingestion pipeline. Discovery is immediate in the
//! requested region and LastUsedDate is absent because no usage was metered.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126 as tagging;

use crate::ops::types::{
    CostAllocationTag, CostAllocationTagStatusEntry, ListCostAllocationTagsInput,
    ListCostAllocationTagsOutput, UpdateCostAllocationTagsStatusError2,
    UpdateCostAllocationTagsStatusOutput,
};

const APPLICATION: &str = "awsApplication";
const LIMIT: usize = 500;
const ACTIVE: &str = "Active";
const INACTIVE: &str = "Inactive";

/// Project keys only, never tag values. Finish reading all resource locks before
/// the caller takes the Cost Explorer lock.
pub fn discover<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &http::request::Parts,
) -> Option<BTreeSet<String>> {
    let region = tagging::state::request_region(parts);
    let owned = tagging::state::owners::tagged_resources(engine, &region);
    let store = tagging::state::service_state(engine)?;
    let resources = store.lock().resources_in_region(owned, &region);
    Some(
        resources
            .into_iter()
            .flat_map(|r| r.tags.into_keys())
            .collect(),
    )
}

#[derive(Debug)]
struct Change {
    active: bool,
    updated: String,
}

/// Store explicit status transitions independently of the resource or tag value.
/// Keep active keys even when their last tagged resource disappears. Discard
/// obsolete inactive timestamps on successful writes, except for AppRegistry's
/// explicit opt-out which must survive rediscovery.
#[derive(Debug, Default)]
pub struct Allocation {
    changes: BTreeMap<String, Change>,
}

fn kind(key: &str) -> &'static str {
    if key.starts_with("aws:") {
        "AWSGenerated"
    } else {
        "UserDefined"
    }
}

impl Allocation {
    fn active(&self, key: &str) -> bool {
        self.changes
            .get(key)
            .map_or(key == APPLICATION, |c| c.active)
    }

    fn known(&self, key: &str, present: &BTreeSet<String>) -> bool {
        present.contains(key) || self.changes.get(key).is_some_and(|c| c.active)
    }

    /// Validate the complete batch and its final number of active keys before
    /// committing any change. An exchange at the limit is independent of order.
    pub fn update(
        &mut self,
        present: &BTreeSet<String>,
        entries: Vec<CostAllocationTagStatusEntry>,
    ) -> Result<UpdateCostAllocationTagsStatusOutput, &'static str> {
        if !(1..=20).contains(&entries.len()) {
            return Err("Supply between 1 and 20 cost allocation tags.");
        }
        let mut seen = BTreeSet::new();
        let mut errors = Vec::new();
        let mut changes = Vec::new();
        let mut count = self
            .changes
            .iter()
            .filter(|(key, c)| key.as_str() != APPLICATION && c.active)
            .count();
        for entry in entries {
            let key = entry.tag_key;
            if !seen.insert(key.clone()) {
                return Err("Each cost allocation tag key must occur only once.");
            }
            let active = match entry.status.as_str() {
                ACTIVE => true,
                INACTIVE => false,
                _ => return Err("Status must be Active or Inactive."),
            };
            if !self.known(&key, present) {
                errors.push(UpdateCostAllocationTagsStatusError2 {
                    tag_key: Some(key),
                    code: Some("404".into()),
                    message: Some("tag key missing".into()),
                });
                continue;
            }
            if self.active(&key) != active {
                if key != APPLICATION {
                    if active {
                        count += 1;
                    } else {
                        count -= 1;
                    }
                }
                changes.push((key, active));
            }
        }
        if errors.len() == seen.len() {
            return Err("None of the supplied cost allocation tag keys exist.");
        }
        if count > LIMIT {
            return Err("The number of active cost allocation tags exceeds the account quota.");
        }
        let updated = super::now_zoned_date_time();
        for (key, active) in changes {
            self.changes.insert(
                key,
                Change {
                    active,
                    updated: updated.clone(),
                },
            );
        }
        self.changes
            .retain(|key, c| c.active || key == APPLICATION || present.contains(key));
        Ok(UpdateCostAllocationTagsStatusOutput {
            errors: Some(errors),
        })
    }

    /// Apply all filters before pagination. Keep the output inside the modeled
    /// 100-element response limit even when MaxResults is larger.
    pub fn list(
        &self,
        mut present: BTreeSet<String>,
        input: ListCostAllocationTagsInput,
        cursor: Option<&str>,
    ) -> Result<ListCostAllocationTagsOutput, &'static str> {
        let size = input.max_results.unwrap_or(100);
        if !(1..=1000).contains(&size) {
            return Err("MaxResults must be between 1 and 1000.");
        }
        if !matches!(input.status.as_deref(), None | Some(ACTIVE | INACTIVE)) {
            return Err("Status must be Active or Inactive.");
        }
        if !matches!(
            input.r#type.as_deref(),
            None | Some("AWSGenerated" | "UserDefined")
        ) {
            return Err("Type must be AWSGenerated or UserDefined.");
        }
        present.extend(
            self.changes
                .iter()
                .filter(|(_, c)| c.active)
                .map(|(key, _)| key.clone()),
        );
        if let Some(keys) = input.tag_keys {
            let len = keys.len();
            let requested: BTreeSet<_> = keys.into_iter().collect();
            if !(1..=100).contains(&len) || len != requested.len() {
                return Err("Supply between 1 and 100 distinct cost allocation tag keys.");
            }
            present.retain(|key| requested.contains(key));
        }
        let status = |key: &str| if self.active(key) { ACTIVE } else { INACTIVE };
        let keys: Vec<_> = present
            .into_iter()
            .filter(|key| {
                input
                    .status
                    .as_deref()
                    .is_none_or(|value| value == status(key))
                    && input
                        .r#type
                        .as_deref()
                        .is_none_or(|value| value == kind(key))
            })
            .collect();
        let page = super::page_values(&keys, cursor, size.min(100) as usize);
        let tags = page
            .values
            .into_iter()
            .map(|key| CostAllocationTag {
                status: status(&key).into(),
                r#type: kind(&key).into(),
                last_updated_date: self.changes.get(&key).map(|c| c.updated.clone()),
                last_used_date: None,
                tag_key: key,
            })
            .collect();
        Ok(ListCostAllocationTagsOutput {
            cost_allocation_tags: Some(tags),
            next_token: page.next_token,
        })
    }
}
