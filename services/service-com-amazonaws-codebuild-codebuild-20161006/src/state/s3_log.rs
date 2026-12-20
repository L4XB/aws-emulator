// SPDX-License-Identifier: CC0-1.0

//! Send the same masked build transcript to S3 independently of the CloudWatch stream.

use super::artifact_upload::{self, ArtifactDestination, UploadIdentity};
use super::build_run::ClaimedRun;
use ::smithy_server_runtime::EmbeddedEmulator;
use std::io::Write;

/// Links available only after the configured S3 destination accepted this build's log.
#[derive(Debug, Clone)]
pub(super) struct Delivered {
    pub arn: String,
    pub link: String,
}

fn destination(location: &str, build_id: &str) -> Option<ArtifactDestination> {
    let path = location.strip_prefix("arn:aws:s3:::").unwrap_or(location);
    let (bucket, prefix) = path.split_once('/').unwrap_or((path, ""));
    if bucket.is_empty()
        || !bucket
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return None;
    }
    let file = format!("{}.gz", super::uuid_half(build_id));
    let key = match prefix.trim_end_matches('/') {
        "" => file,
        path => format!("{path}/{file}"),
    };
    Some(ArtifactDestination {
        bucket: bucket.to_owned(),
        key,
        zipped: false,
        pipeline_managed: false,
    })
}

fn query_value(value: &str) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Use the role, bucket policy and effective key of this run. A failed PUT creates no link.
pub(super) async fn upload(
    callback: &EmbeddedEmulator,
    region: &str,
    claimed: &ClaimedRun,
    identity: Option<&UploadIdentity>,
    masked: &[String],
) -> Option<Delivered> {
    let config = claimed.build.logs.as_ref()?.s3_logs.as_ref()?;
    if config.status != super::LOGS_ENABLED || masked.is_empty() {
        return None;
    }
    let target = destination(config.location.as_deref()?, &claimed.id)?;
    if let Some(identity) = identity {
        if artifact_upload::withheld_upload(callback, region, &target, &[&target.key], identity)
            .await
            .is_some()
        {
            return None;
        }
    }
    let mut content = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    for line in masked {
        writeln!(content, "{line}").ok()?;
    }
    let body = content.finish().ok()?;
    let mut put = ::service_common::s3_client::s3_client(callback, region)
        .put_object()
        .bucket(&target.bucket)
        .key(&target.key)
        .content_type("application/gzip")
        .body(::aws_sdk_s3::primitives::ByteStream::from(body));
    if config.encryption_disabled != Some(true) {
        if let Some(key) = claimed
            .build
            .encryption_key
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            put = put
                .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
                .ssekms_key_id(key);
        } else {
            put = put.server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::Aes256);
        }
    }
    if put.send().await.is_err() {
        ::tracing::warn!("S3 did not accept the build log");
        return None;
    }
    Some(Delivered {
        arn: target.location(),
        link: format!(
            "https://s3.console.aws.amazon.com/s3/object/{}?region={}&prefix={}",
            target.bucket,
            query_value(region),
            query_value(&target.key)
        ),
    })
}
