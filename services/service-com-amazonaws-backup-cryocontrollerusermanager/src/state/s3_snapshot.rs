// SPDX-License-Identifier: CC0-1.0

//! A bounded S3 snapshot of current objects in a versioned bucket. Capture
//! immutable version IDs before reading bytes. Never use live source data
//! during a restore. Only the fresh, private SSE-S3 test destination is supported.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/restoring-s3.html

use super::{CapturedContents, RestoreOutcome, RestoreRequest};
use aws_sdk_s3::types::{
    BucketLocationConstraint, BucketVersioningStatus, CreateBucketConfiguration,
    ServerSideEncryption, VersioningConfiguration,
};
use smithy_server_runtime::EmbeddedEmulator;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(crate) struct Object {
    key: String,
    body: bytes::Bytes,
    media: Option<String>,
    metadata: std::collections::HashMap<String, String>,
}

fn failed(reason: &str) -> CapturedContents {
    CapturedContents {
        s3_error: Some(reason.to_owned()),
        ..Default::default()
    }
}

fn overflow() -> CapturedContents {
    CapturedContents {
        over_budget: true,
        ..Default::default()
    }
}

type Manifest = BTreeMap<String, (String, i64)>;

async fn latest(
    client: &aws_sdk_s3::Client,
    bucket: &str,
    budget: i64,
) -> Result<Manifest, CapturedContents> {
    let owner = engine::emulator_account_id();
    let mut keys = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut marker = None;
    let mut version = None;
    let mut size = 0i64;
    let error = || failed("Incomplete S3 version inventory");
    for _ in 0..=super::MAX_CAPTURED_ITEMS / 1000 {
        let page = client
            .list_object_versions()
            .bucket(bucket)
            .expected_bucket_owner(owner)
            .max_keys(1000)
            .set_key_marker(marker)
            .set_version_id_marker(version)
            .send()
            .await
            .map_err(|_| error())?;
        for entry in page.versions() {
            if !entry.is_latest().ok_or_else(error)? {
                continue;
            }
            let key = entry.key().ok_or_else(error)?;
            let id = entry.version_id().ok_or_else(error)?;
            let len = entry.size().filter(|n| *n >= 0).ok_or_else(error)?;
            size = size.saturating_add(len);
            if size > budget || keys.len() >= super::MAX_CAPTURED_ITEMS {
                return Err(overflow());
            }
            if !seen.insert(key.to_owned()) || id.is_empty() || id == "null" {
                return Err(error());
            }
            keys.insert(key.to_owned(), (id.to_owned(), len));
        }
        for entry in page.delete_markers() {
            if entry.is_latest().ok_or_else(error)?
                && !seen.insert(entry.key().ok_or_else(error)?.to_owned())
            {
                return Err(error());
            }
        }
        if !page.is_truncated().ok_or_else(error)? {
            return Ok(keys);
        }
        marker = Some(page.next_key_marker().ok_or_else(error)?.to_owned());
        version = page.next_version_id_marker().map(str::to_owned);
    }
    Err(overflow())
}

pub(super) async fn capture(
    callback: &EmbeddedEmulator,
    region: &str,
    arn: &str,
    budget: i64,
) -> CapturedContents {
    let Some(bucket) = arn
        .strip_prefix("arn:aws:s3:::")
        .filter(|b| !b.is_empty() && !b.contains('/'))
    else {
        return CapturedContents::default();
    };
    let client = service_common::s3_client::s3_client(callback, region);
    let owner = engine::emulator_account_id();
    match client
        .get_bucket_versioning()
        .bucket(bucket)
        .expected_bucket_owner(owner)
        .send()
        .await
    {
        Ok(status) if status.status() == Some(&BucketVersioningStatus::Enabled) => {}
        Ok(_) => return failed("S3 backup requires bucket versioning"),
        // A service assembly without an S3 endpoint cannot establish a snapshot.
        // Leave the original metadata-only behavior in that assembly.
        Err(err)
            if err
                .raw_response()
                .is_some_and(|r| r.status().as_u16() == 404)
                && err.as_service_error().is_some_and(|s| {
                    aws_sdk_s3::error::ProvideErrorMetadata::code(s) == Some("NoSuchBucket")
                }) =>
        {
            return failed("Source bucket is missing")
        }
        Err(_) => return CapturedContents::default(),
    }
    // Do not infer the Region from an S3 ARN. Restore tests use regional
    // Backup vaults even though bucket names have a global namespace.
    match client
        .head_bucket()
        .bucket(bucket)
        .expected_bucket_owner(owner)
        .send()
        .await
    {
        Ok(info) if info.bucket_region() == Some(region) => {}
        _ => return failed("S3 source Region does not match the backup vault"),
    }
    let manifest = match latest(&client, bucket, budget).await {
        Ok(m) => m,
        Err(e) => return e,
    };
    let mut items = Vec::new();
    let mut size = 0;
    for (key, (id, len)) in &manifest {
        let Ok(read) = client
            .get_object()
            .bucket(bucket)
            .key(key)
            .expected_bucket_owner(owner)
            .version_id(id)
            .send()
            .await
        else {
            return failed("S3 snapshot object is unreadable");
        };
        if read.version_id() != Some(id.as_str()) || read.content_length() != Some(*len) {
            return failed("S3 version does not match the inventory");
        }
        let media = read.content_type;
        let metadata = read.metadata.unwrap_or_default();
        let Ok(stream) = read.body.collect().await else {
            return failed("S3 snapshot stream interrupted");
        };
        let body = stream.into_bytes();
        if body.len() as i64 != *len {
            return failed("Incomplete S3 snapshot object");
        }
        size += *len;
        items.push(Object {
            key: key.clone(),
            body,
            media,
            metadata,
        });
    }
    if latest(&client, bucket, budget).await.ok().as_ref() != Some(&manifest) {
        return failed("S3 inventory changed during capture");
    }
    CapturedContents {
        s3: Some(std::sync::Arc::new(items)),
        size_in_bytes: size,
        ..Default::default()
    }
}

pub(super) async fn restore(
    callback: &EmbeddedEmulator,
    req: &RestoreRequest<'_>,
) -> RestoreOutcome {
    restore_tracked(callback, req, &mut BTreeMap::new()).await
}

pub(super) async fn restore_tracked(
    callback: &EmbeddedEmulator,
    req: &RestoreRequest<'_>,
    versions: &mut BTreeMap<String, String>,
) -> RestoreOutcome {
    let fail = |reason: &str| RestoreOutcome::Failed(reason.to_owned());
    let Some(items) = &req.contents.s3 else {
        return fail("No captured S3 object versions");
    };
    let field = |key: &str| req.metadata.get(key).map(String::as_str);
    let Some(bucket) = field("destinationBucketName") else {
        return fail("Missing S3 destination");
    };
    if field("newBucket") != Some("true")
        || field("encrypted") != Some("true")
        || field("encryptionType") != Some("SSE-S3")
        || !matches!(field("restoreACLs"), Some("false" | "true"))
        || !bucket.starts_with("awsbackup-restore-test-")
        || bucket.len() > 63
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || req.source_resource_arn == format!("arn:aws:s3:::{bucket}")
        || req.metadata.keys().any(|k| {
            !matches!(
                k.as_str(),
                "destinationBucketName"
                    | "newBucket"
                    | "encrypted"
                    | "encryptionType"
                    | "restoreACLs"
            )
        })
    {
        return fail("Only fresh SSE-S3 restore test buckets are supported");
    }
    let client = service_common::s3_client::s3_client(callback, req.region);
    let owner = engine::emulator_account_id();
    // Never call CreateBucket on an existing destination, including in us-east-1.
    match client.head_bucket().bucket(bucket).send().await {
        Err(err)
            if err
                .raw_response()
                .is_some_and(|r| r.status().as_u16() == 404) => {}
        _ => return fail("The restore test destination must be absent"),
    }
    let mut create = client.create_bucket().bucket(bucket);
    if req.region != "us-east-1" {
        create = create.create_bucket_configuration(
            CreateBucketConfiguration::builder()
                .location_constraint(BucketLocationConstraint::from(req.region))
                .build(),
        );
    }
    if create.send().await.is_err() {
        return fail("Could not create the restore test bucket");
    }
    let enable = VersioningConfiguration::builder()
        .status(BucketVersioningStatus::Enabled)
        .build();
    if client
        .put_bucket_versioning()
        .bucket(bucket)
        .expected_bucket_owner(owner)
        .versioning_configuration(enable)
        .send()
        .await
        .is_err()
    {
        return fail("Could not enable versioning");
    }
    for item in items.iter() {
        let response = client
            .put_object()
            .bucket(bucket)
            .key(&item.key)
            .expected_bucket_owner(owner)
            .if_none_match("*")
            .server_side_encryption(ServerSideEncryption::Aes256)
            .set_content_type(item.media.clone())
            .set_metadata(Some(item.metadata.clone()))
            .body(item.body.clone().into())
            .send()
            .await;
        let Some(version) = response.ok().and_then(|r| r.version_id) else {
            return fail("Could not restore a new S3 object version");
        };
        versions.insert(item.key.clone(), version);
    }
    RestoreOutcome::Created(format!("arn:aws:s3:::{bucket}"))
}

pub(crate) fn inferred(
    store: &super::ComAmazonawsBackupCryocontrollerusermanagerState,
    point: &super::RecoveryPoint,
) -> std::collections::HashMap<String, String> {
    let acls = store
        .backup_jobs
        .get(&point.created_by_job_id)
        .and_then(|job| job.backup_options.get("BackupACLs"))
        .is_none_or(|value| !matches!(value.to_ascii_lowercase().as_str(), "disabled" | "false"));
    let target = format!("awsbackup-restore-test-{}", uuid::Uuid::new_v4().simple());
    [
        ("destinationBucketName".to_owned(), target),
        ("newBucket".to_owned(), "true".to_owned()),
        ("encrypted".to_owned(), "true".to_owned()),
        ("encryptionType".to_owned(), "SSE-S3".to_owned()),
        ("restoreACLs".to_owned(), acls.to_string()),
    ]
    .into_iter()
    .collect()
}

pub(super) async fn retire(
    callback: &EmbeddedEmulator,
    region: &str,
    bucket: &str,
    versions: &BTreeMap<String, String>,
) -> bool {
    // An empty manifest cannot distinguish an empty replacement bucket.
    if versions.is_empty() || !bucket.starts_with("awsbackup-restore-test-") || region.is_empty() {
        return false;
    }
    let client = service_common::s3_client::s3_client(callback, region);
    let account = engine::emulator_account_id();
    // Require an exact inventory before removing anything. A name match alone
    // must never remove unrelated writes or a replacement resource.
    let mut actual = BTreeMap::new();
    let mut marker = None;
    let mut version = None;
    for _ in 0..=super::MAX_CAPTURED_ITEMS / 1000 {
        let Ok(page) = client
            .list_object_versions()
            .bucket(bucket)
            .expected_bucket_owner(account)
            .max_keys(1000)
            .set_key_marker(marker)
            .set_version_id_marker(version)
            .send()
            .await
        else {
            return false;
        };
        if !page.delete_markers().is_empty() {
            return false;
        }
        for entry in page.versions() {
            let (Some(key), Some(id)) = (entry.key(), entry.version_id()) else {
                return false;
            };
            if actual.insert(key.to_owned(), id.to_owned()).is_some()
                || !versions.get(key).is_some_and(|v| v == id)
            {
                return false;
            }
        }
        if page.is_truncated() == Some(false) {
            if actual != *versions {
                return false;
            }
            for (key, id) in versions {
                if client
                    .delete_object()
                    .bucket(bucket)
                    .key(key)
                    .version_id(id)
                    .expected_bucket_owner(account)
                    .send()
                    .await
                    .is_err()
                {
                    return false;
                }
            }
            return client
                .delete_bucket()
                .bucket(bucket)
                .expected_bucket_owner(account)
                .send()
                .await
                .is_ok();
        }
        let Some(next) = page.next_key_marker() else {
            return false;
        };
        marker = Some(next.to_owned());
        version = page.next_version_id_marker().map(str::to_owned);
    }
    false
}
