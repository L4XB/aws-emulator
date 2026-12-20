// SPDX-License-Identifier: CC0-1.0

//! Best-effort access records for successful whole-object GETs on general purpose buckets.
//! Deliver directly into the local store. Never issue nested requests or copy request headers.
//! This synchronous subset models neither log batching nor the AWS delivery delay.

use super::request_ids::RequestCorrelation;
use super::{canonical_user_id, ComAmazonawsS3Amazons3State, Object};
use crate::ops::types::LoggingEnabled;
use chrono::{DateTime, Utc};
use std::time::SystemTime;

const SERVICE: &str = "logging.s3.amazonaws.com";

/// EventTime partitions carry the event day and a literal 00-00-00. DeliveryTime and
/// unpartitioned keys use the actual delivery timestamp, even across a UTC day boundary.
fn log_key(
    config: &LoggingEnabled,
    account: &str,
    region: &str,
    source: &str,
    event: DateTime<Utc>,
    delivery: DateTime<Utc>,
    unique: &str,
) -> Option<String> {
    let prefix = &config.target_prefix;
    let partition = config
        .target_object_key_format
        .as_ref()
        .and_then(|f| f.partitioned_prefix.as_ref());
    let Some(partition) = partition else {
        return Some(format!(
            "{prefix}{}-{unique}",
            delivery.format("%Y-%m-%d-%H-%M-%S")
        ));
    };
    let date = match partition
        .partition_date_source
        .as_deref()
        .unwrap_or("EventTime")
    {
        "EventTime" => event.format("%Y/%m/%d/%Y-%m-%d-00-00-00"),
        "DeliveryTime" => delivery.format("%Y/%m/%d/%Y-%m-%d-%H-%M-%S"),
        _ => return None,
    };
    Some(format!(
        "{prefix}{account}/{region}/{source}/{date}-{unique}"
    ))
}

impl ComAmazonawsS3Amazons3State {
    /// Record a successful response only when the destination admits the logging service.
    /// Unsupported targets and delivery failures must not change the original GET.
    pub(crate) fn deliver_access_log(
        &mut self,
        source: &str,
        key: &str,
        bytes: usize,
        event: SystemTime,
        id: &RequestCorrelation,
    ) -> Option<()> {
        let bucket = self.bucket(source)?;
        let config = bucket.logging()?;
        let target = config.target_bucket.clone();
        let dest = self.bucket(&target)?;
        if bucket.is_directory()
            || dest.is_directory()
            || bucket.region != dest.region
            || dest.payer() == "Requester"
            || dest.object_lock_enabled()
            || config.target_grants.is_some()
        {
            return None;
        }
        let encryption = dest.default_object_encryption();
        if encryption.sse_algorithm.as_deref() != Some("AES256") {
            return None;
        }
        let account = engine::emulator_account_id().to_string();
        let event = DateTime::<Utc>::from(event);
        let path = log_key(
            config,
            &account,
            &bucket.region,
            source,
            event,
            SystemTime::now().into(),
            &id.request_id,
        )?;
        if dest.object(&path).is_some()
            || !super::service_delivery::permitted(
                SERVICE,
                dest.policy.as_deref()?,
                source,
                &account,
                &target,
                &path,
            )
        {
            return None;
        }

        // Retain the successful operation and byte counts. A synthetic router has no client IP,
        // TLS session or real network timings. Do not invent them or reflect signed query values.
        let key = percent_encoding::utf8_percent_encode(key, super::uploads::LISTING_KEY_LITERAL);
        let line = format!(
            "{} {source} [{}] - - {} REST.GET.OBJECT {key} \"GET /{key} HTTP/1.1\" 200 - {bytes} {bytes} - - \"-\" \"-\" - {} - - - - - - - -\n",
            canonical_user_id(), event.format("%d/%b/%Y:%H:%M:%S +0000"), id.request_id, id.extended_request_id
        );
        let mut object = Object::stored(line.into_bytes(), Some("text/plain".to_owned()));
        object.encryption = encryption;
        self.put_object(&target, &path, object)?;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{PartitionedPrefix, TargetObjectKeyFormat};

    #[test]
    fn partitioning_uses_the_selected_utc_clock() {
        let event = "2024-12-31T23:59:58Z".parse().unwrap();
        let delivery = "2025-01-01T00:01:02Z".parse().unwrap();
        let mut cfg = LoggingEnabled {
            target_prefix: "logs/".into(),
            ..Default::default()
        };
        let key = |config: &LoggingEnabled| {
            log_key(config, "acct", "region", "source", event, delivery, "id").unwrap()
        };
        assert_eq!(key(&cfg), "logs/2025-01-01-00-01-02-id");
        for (clock, suffix) in [
            (None, "2024/12/31/2024-12-31-00-00-00-id"),
            (Some("EventTime"), "2024/12/31/2024-12-31-00-00-00-id"),
            (Some("DeliveryTime"), "2025/01/01/2025-01-01-00-01-02-id"),
        ] {
            cfg.target_object_key_format = Some(TargetObjectKeyFormat {
                simple_prefix: None,
                partitioned_prefix: Some(PartitionedPrefix {
                    partition_date_source: clock.map(str::to_owned),
                }),
            });
            assert_eq!(key(&cfg), format!("logs/acct/region/source/{suffix}"));
        }
    }
}
