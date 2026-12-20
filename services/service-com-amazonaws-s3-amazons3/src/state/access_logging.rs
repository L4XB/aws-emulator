// SPDX-License-Identifier: CC0-1.0

//! Best-effort access records for successful whole-object GETs on general purpose buckets.
//! Deliver directly into the local store. Never issue nested requests or copy request headers.
//! This synchronous subset models neither log batching nor the AWS delivery delay.

use super::request_ids::RequestCorrelation;
use super::{bucket_arn, canonical_user_id, object_arn, ComAmazonawsS3Amazons3State, Object};
use crate::ops::types::LoggingEnabled;
use chrono::{DateTime, Utc};
use service_common::iam_authorization::{
    resource_outcome_prepared, Decision, PreparedDocument, Request,
};
use std::time::SystemTime;

const SERVICE: &str = "logging.s3.amazonaws.com";

fn permitted(policy: &str, source: &str, account: &str, target: &str, path: &str) -> bool {
    let principal = [SERVICE.to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), bucket_arn(source)),
        ("aws:SourceAccount".to_owned(), account.to_owned()),
        ("aws:SecureTransport".to_owned(), "true".to_owned()),
        ("aws:PrincipalIsAWSService".to_owned(), "true".to_owned()),
        ("aws:PrincipalServiceName".to_owned(), SERVICE.to_owned()),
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
            || !permitted(dest.policy.as_deref()?, source, &account, &target, &path)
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
