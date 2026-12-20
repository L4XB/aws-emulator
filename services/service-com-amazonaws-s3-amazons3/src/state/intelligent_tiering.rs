// SPDX-License-Identifier: CC0-1.0

//! Eligibility for the two optional, asynchronous-access tiers. Evaluate the current
//! rules on demand. This models inactivity, not billing or an AWS background sweep.
//! https://docs.aws.amazon.com/AmazonS3/latest/userguide/intelligent-tiering-overview.html
use super::{ComAmazonawsS3Amazons3State as Store, Object};
use crate::ops::types::{IntelligentTieringFilter, Tag};

fn monitored(obj: &Object) -> bool {
    obj.storage_class == "INTELLIGENT_TIERING" && obj.body.len() >= 128 * 1024
}

fn matches(filter: &IntelligentTieringFilter, key: &str, obj: &Object) -> bool {
    let has_tag = |wanted: &Tag| {
        obj.tags
            .iter()
            .any(|tag| tag.key == wanted.key && tag.value == wanted.value)
    };
    let prefix = |p: &str| key.starts_with(p);
    filter.prefix.as_deref().is_none_or(prefix)
        && filter.tag.as_ref().is_none_or(has_tag)
        && filter.and.as_ref().is_none_or(|group| {
            group.prefix.as_deref().is_none_or(prefix) && group.tags.iter().flatten().all(has_tag)
        })
}

impl Store {
    /// Every successful write, including a copy, starts its own inactivity interval.
    pub(super) fn start_tiering(&self, object: &mut Object) {
        object.tiering_last_access = monitored(object).then(|| self.tiering_now());
    }

    /// The deepest eligible archive, independent of rule ID or transmission order.
    pub(crate) fn archive_status(
        &self,
        bucket: &str,
        key: &str,
        object: &Object,
    ) -> Option<String> {
        if !monitored(object) {
            return None;
        }
        let since = object.tiering_last_access.unwrap_or(object.last_modified);
        let days = self.tiering_now().duration_since(since).ok()?.as_secs() / 86_400;
        let mut archive = None;
        for (_, config) in self.bucket(bucket)?.intelligent_tiering_configurations() {
            if config.status != "Enabled"
                || config
                    .filter
                    .as_ref()
                    .is_some_and(|f| !matches(f, key, object))
            {
                continue;
            }
            for tier in &config.tierings {
                if tier.days < 1 || days < tier.days as u64 {
                    continue;
                }
                match tier.access_tier.as_str() {
                    "DEEP_ARCHIVE_ACCESS" => return Some(tier.access_tier.clone()),
                    "ARCHIVE_ACCESS" => archive = Some(tier.access_tier.clone()),
                    _ => {}
                }
            }
        }
        archive
    }

    /// Called only on a successful data read. A concurrent replacement must not
    /// inherit a read of an older version while a cross-service lock was released.
    pub(crate) fn record_tiering_read(&mut self, bucket: &str, key: &str, read: &Object) {
        if !monitored(read) {
            return;
        }
        let now = self.tiering_now();
        let Some(current) = self
            .bucket_mut(bucket)
            .and_then(|b| b.addressed_object_mut(key, read.version_id.as_deref()))
        else {
            return;
        };
        if current.version_id == read.version_id
            && current.last_modified == read.last_modified
            && current.etag == read.etag
            && monitored(current)
        {
            current.tiering_last_access = Some(now);
        }
    }
}
