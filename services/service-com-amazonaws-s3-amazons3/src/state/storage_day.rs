// SPDX-License-Identifier: CC0-1.0

//! Explicit, in-process storage jobs for non-versioned test buckets.
//! The caller supplies the source bucket and a completed age in days, never a
//! destination, payload, storage class, rule, or inventory row. All writes in
//! the fixture precede the first tick. This is a relative test clock, not a
//! wall-clock scheduler. No new HTTP operations are exposed.

use super::{bucket_arn, object_arn, ComAmazonawsS3Amazons3State as Store, Object};
use crate::ops::types::LifecycleRule;
use flate2::{write::GzEncoder, Compression};
use service_common::iam_authorization::{
    resource_outcome_prepared, Decision, PreparedDocument, Request,
};
use std::io::Write;

fn transition(rule: &LifecycleRule, key: &str, size: usize, day: i32) -> Option<String> {
    if rule.status != "Enabled"
        || size < 128 * 1024
        || !key.starts_with(rule.prefix.as_deref().unwrap_or(""))
    {
        return None;
    }
    if let Some(filter) = rule.filter.as_ref() {
        if filter.tag.is_some()
            || filter.and.is_some()
            || filter.object_size_greater_than.is_some()
            || filter.object_size_less_than.is_some()
            || !key.starts_with(filter.prefix.as_deref().unwrap_or(""))
        {
            return None;
        }
    }
    let [action] = rule.transitions.as_deref()? else {
        return None;
    };
    let class = action.storage_class.as_deref()?;
    (matches!(
        class,
        "GLACIER" | "GLACIER_IR" | "DEEP_ARCHIVE" | "STANDARD_IA"
    ) && action.date.is_none()
        && action.days? <= day)
        .then(|| class.to_owned())
}

fn inventory_sink(policy: &str, source: &str, account: &str, target: &str, path: &str) -> bool {
    let principal = ["s3.amazonaws.com".to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), bucket_arn(source)),
        ("aws:SourceAccount".to_owned(), account.to_string()),
        (
            "s3:x-amz-acl".to_owned(),
            "bucket-owner-full-control".to_owned(),
        ),
        ("aws:PrincipalIsAWSService".to_owned(), "true".to_owned()),
        ("aws:PrincipalServiceName".to_owned(), principal[0].clone()),
    ];
    let published = context.each_ref().map(|(key, _)| key.as_str());
    let resource = object_arn(target, path);
    let result = resource_outcome_prepared(
        &PreparedDocument::read(policy),
        &Request::new("s3:PutObject", &resource, &principal)
            .with_context(&context)
            .with_published_keys(&published),
    );
    result.decision == Decision::Allowed && result.required_context_keys.is_empty()
}

impl Store {
    /// Evaluate only whole-day transitions and current-version CSV inventory
    /// snapshots. Each requested day is an observation point, not a catch-up
    /// interval. Repeating the same day does not replace a delivered report.
    pub fn run_storage_day(&mut self, source: &str, day: i32) -> Option<()> {
        let bucket = self.bucket(source)?;
        if bucket.is_directory() || bucket.versioning_enabled() || !(1..=366).contains(&day) {
            return None;
        }
        if let Some(config) = bucket.lifecycle() {
            let [rule] = config.rules.as_slice() else {
                return None;
            };
            let edits: Vec<_> = bucket
                .objects()
                .filter(|(_, obj)| obj.storage_class == "STANDARD")
                .filter_map(|(key, obj)| {
                    transition(rule, key, obj.body.len(), day).map(|c| (key.to_owned(), c))
                })
                .collect();
            for (key, class) in edits {
                self.bucket_mut(source)?.object_mut(&key)?.storage_class = class;
            }
        }
        let bucket = self.bucket(source)?;
        let account = engine::emulator_account_id().to_string();
        let mut writes = Vec::new();
        for (id, inv) in bucket.inventory_configurations() {
            let export = &inv.destination.s3_bucket_destination;
            if !inv.is_enabled
                || inv.included_object_versions != "Current"
                || inv.filter.is_some()
                || inv.optional_fields.as_ref().is_some_and(|v| !v.is_empty())
                || export.format != "CSV"
                || export.encryption.is_some()
                || export.account_id.as_ref().is_some_and(|a| a != &account)
            {
                continue;
            }
            if !match inv.schedule.frequency.as_str() {
                "Daily" => true,
                "Weekly" => day % 7 == 0,
                _ => false,
            } {
                continue;
            }
            let Some(name) = export.bucket.strip_prefix("arn:aws:s3:::") else {
                continue;
            };
            let Some(dest) = self.bucket(name) else {
                continue;
            };
            let prefix = export
                .prefix
                .as_deref()
                .filter(|p| !p.is_empty())
                .map(|p| format!("{}/", p.trim_end_matches('/')))
                .unwrap_or_default();
            let key = format!("{prefix}{source}/{id}/data/day-{day:03}.csv.gz");
            if name == source
                || dest.is_directory()
                || bucket.region != dest.region
                || dest.object(&key).is_some()
                || dest.payer() == "Requester"
                || !dest
                    .policy
                    .as_deref()
                    .is_some_and(|p| inventory_sink(p, source, &account, name, &key))
            {
                continue;
            }
            let mut csv = GzEncoder::new(Vec::new(), Compression::fast());
            for (path, _) in bucket.objects() {
                let encoded = percent_encoding::utf8_percent_encode(
                    path,
                    super::uploads::LISTING_KEY_LITERAL,
                );
                writeln!(csv, "\"{source}\",\"{encoded}\"").ok()?;
            }
            let mut object =
                Object::stored(csv.finish().ok()?, Some("application/gzip".to_owned()));
            object.encryption = dest.default_object_encryption();
            if object.encryption.sse_algorithm.as_deref() == Some("AES256") {
                writes.push((name.to_owned(), key, object));
            }
        }
        for (name, key, object) in writes {
            self.put_object(&name, &key, object)?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Transition;
    #[test]
    fn current_transition_observes_size_age_prefix_and_status() {
        let mut rule = LifecycleRule {
            status: "Enabled".into(),
            prefix: Some("cold/".into()),
            transitions: Some(vec![Transition {
                days: Some(2),
                storage_class: Some("GLACIER".into()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        assert_eq!(
            transition(&rule, "cold/a", 131072, 2).as_deref(),
            Some("GLACIER")
        );
        assert_eq!(transition(&rule, "cold/a", 131071, 2), None);
        assert_eq!(transition(&rule, "cold/a", 131072, 1), None);
        assert_eq!(transition(&rule, "hot/a", 131072, 2), None);
        rule.status = "Disabled".into();
        assert_eq!(transition(&rule, "cold/a", 131072, 3), None);
    }
}
