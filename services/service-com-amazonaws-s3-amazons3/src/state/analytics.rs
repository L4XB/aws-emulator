// SPDX-License-Identifier: CC0-1.0

//! Engine-local daily boundaries for Storage Class Analysis, independent of lifecycle
//! and tiering. Only the embedding engine may move this clock.

use super::{ComAmazonawsS3Amazons3State as Store, Duration, Object, ObjectWrite, SystemTime};
use crate::ops::types::{AnalyticsFilter, Tag};
use chrono::{DateTime, Utc};
use std::io::Write;

const HEADER: &str = concat!(
    "Date,ConfigId,Filter,StorageClass,ObjectAge,ObjectCount,DataUploaded_MB,Storage_MB,",
    "DataRetrieved_MB,GetRequestCount,CumulativeAccessRatio,ObjectAgeForSIATransition,",
    "RecommendedObjectAgeForSIATransition\n"
);

fn selected(filter: Option<&AnalyticsFilter>, key: &str, object: &Object) -> bool {
    let matches_tag = |wanted: &Tag| {
        object
            .tags
            .iter()
            .any(|tag| tag.key == wanted.key && tag.value == wanted.value)
    };
    match filter {
        None => true,
        Some(AnalyticsFilter::Prefix(prefix)) => key.starts_with(prefix),
        Some(AnalyticsFilter::Tag(tag)) => matches_tag(tag),
        Some(AnalyticsFilter::And(f)) => {
            f.prefix.as_deref().is_none_or(|p| key.starts_with(p))
                && f.tags.iter().flatten().all(matches_tag)
        }
    }
}

const DAY: Duration = Duration::from_secs(86_400);

impl Store {
    /// Advance by at most one day to avoid silently filling in unsampled historical days.
    /// Each newly installed filter starts its own full observation period.
    pub fn advance_analytics_clock(&mut self, step: Duration) -> Option<SystemTime> {
        if step > DAY {
            return None;
        }
        let now = self
            .analytics_clock
            .unwrap_or_else(SystemTime::now)
            .checked_add(step)?;
        self.analytics_clock = Some(now);
        let mut due = Vec::new();
        for (name, bucket) in &mut self.buckets {
            for (id, elapsed) in &mut bucket.analytics_elapsed {
                *elapsed += step;
                if *elapsed >= DAY {
                    *elapsed -= DAY;
                    due.push((name.clone(), id.clone()));
                }
            }
        }
        for (name, id) in due {
            let _ = self.sample_analytics(&name, &id, now);
        }
        Some(now)
    }

    /// One STANDARD/ALL row per sample. Only object counts and current decimal MB are
    /// available from a snapshot. Leave usage, transition and recommendation fields empty.
    fn sample_analytics(&mut self, source: &str, id: &str, now: SystemTime) -> Option<()> {
        let bucket = self.bucket(source)?;
        let config = bucket.analytics_configuration(id)?;
        let export = config.storage_class_analysis.data_export.as_ref()?;
        let location = &export.destination.s3_bucket_destination;
        let account = engine::emulator_account_id();
        if export.output_schema_version != "V_1"
            || location.format != "CSV"
            || location
                .bucket_account_id
                .as_deref()
                .is_some_and(|owner| owner != account)
            || config.id != id
            || id.is_empty()
            || id.contains([',', '"', '\r', '\n'])
        {
            return None;
        }
        let target = location.bucket.strip_prefix("arn:aws:s3:::")?.to_owned();
        let dest = self.bucket(&target)?;
        let encryption = dest.default_object_encryption();
        if bucket.is_directory()
            || dest.is_directory()
            || bucket.region != dest.region
            || dest.payer() == "Requester"
            || dest.object_lock_enabled()
            || encryption.sse_algorithm.as_deref() != Some("AES256")
        {
            return None;
        }
        let mut path = location.prefix.clone().unwrap_or_default();
        if !path.is_empty() && !path.ends_with('/') {
            path.push('/');
        }
        path.push_str(&format!(
            "{source}/{}/analysis.csv",
            super::url_encoded_key(id)
        ));
        if !super::service_delivery::permitted(
            "s3.amazonaws.com",
            dest.policy.as_deref()?,
            source,
            account,
            &target,
            &path,
        ) {
            return None;
        }

        // Never adopt an unrelated CSV or append to customer-replaced data.
        let mut body = match dest.object(&path) {
            Some(old) if Some(&old.etag) == bucket.analytics_reports.get(id) => {
                old.body.read_whole()?
            }
            Some(_) => return None,
            None => HEADER.as_bytes().to_vec(),
        };
        let mut count = 0_u64;
        let mut bytes = 0_u64;
        for (key, object) in bucket.objects() {
            if object.storage_class == "STANDARD" && selected(config.filter.as_ref(), key, object) {
                count += 1;
                bytes = bytes.checked_add(object.body.len() as u64)?;
            }
        }
        let date = DateTime::<Utc>::from(now);
        writeln!(
            &mut body,
            "{},{id},,STANDARD,ALL,{count},,{}.{:06},,,,,",
            date.format("%m-%d-%Y"),
            bytes / 1_000_000,
            bytes % 1_000_000
        )
        .ok()?;
        let mut object = Object::stored(body, Some("text/csv".to_owned()));
        object.encryption = encryption;
        if matches!(
            self.put_object(&target, &path, object)?,
            ObjectWrite::Created | ObjectWrite::Replaced
        ) {
            let etag = self.bucket(&target)?.object(&path)?.etag.clone();
            self.bucket_mut(source)?
                .analytics_reports
                .insert(id.to_owned(), etag);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{AnalyticsConfiguration, StorageClassAnalysisDataExport};

    fn install(store: &mut Store, id: &str) {
        let mut config = AnalyticsConfiguration {
            id: id.into(),
            ..Default::default()
        };
        let mut export = StorageClassAnalysisDataExport {
            output_schema_version: "V_1".into(),
            ..Default::default()
        };
        let destination = &mut export.destination.s3_bucket_destination;
        destination.bucket = "arn:aws:s3:::reports".into();
        destination.format = "CSV".into();
        config.storage_class_analysis.data_export = Some(export);
        let _ = store
            .bucket_mut("images")
            .unwrap()
            .put_analytics_configuration(id.into(), config);
    }

    fn fixture() -> Store {
        let mut store = Store::default();
        for name in ["images", "reports"] {
            let _ = store.create_bucket(name, "us-east-1");
        }
        store.bucket_mut("reports").unwrap().policy = Some(
            serde_json::json!({
                "Version":"2012-10-17","Statement":[{
                    "Effect":"Allow","Principal":{"Service":"s3.amazonaws.com"},
                    "Action":"s3:PutObject","Resource":"arn:aws:s3:::reports/images/*"
                }]
            })
            .to_string(),
        );
        install(&mut store, "a");
        store
    }

    #[test]
    fn filters_keep_separate_start_times_and_replacement_resets_the_period() {
        let mut store = fixture();
        assert!(store.advance_analytics_clock(DAY * 2).is_none());
        store.advance_analytics_clock(DAY / 2).unwrap();
        install(&mut store, "b");
        store.advance_analytics_clock(DAY / 2).unwrap();
        assert!(store
            .bucket("reports")
            .unwrap()
            .object("images/a/analysis.csv")
            .is_some());
        assert!(store
            .bucket("reports")
            .unwrap()
            .object("images/b/analysis.csv")
            .is_none());
        install(&mut store, "b");
        store.advance_analytics_clock(DAY / 2).unwrap();
        assert!(store
            .bucket("reports")
            .unwrap()
            .object("images/b/analysis.csv")
            .is_none());
        store.advance_analytics_clock(DAY / 2).unwrap();
        assert!(store
            .bucket("reports")
            .unwrap()
            .object("images/b/analysis.csv")
            .is_some());
    }

    #[test]
    fn a_customer_file_at_the_report_key_is_never_used_as_history() {
        let mut store = fixture();
        let key = "images/a/analysis.csv";
        store.advance_analytics_clock(DAY).unwrap();
        assert!(store.bucket("reports").unwrap().object(key).is_some());
        store
            .put_object("reports", key, Object::stored(b"customer".to_vec(), None))
            .unwrap();
        store.advance_analytics_clock(DAY).unwrap();
        assert_eq!(
            store
                .bucket("reports")
                .unwrap()
                .object(key)
                .unwrap()
                .body
                .read_whole()
                .unwrap(),
            b"customer"
        );
    }
}
