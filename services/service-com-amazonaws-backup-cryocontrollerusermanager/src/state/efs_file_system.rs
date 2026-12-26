// SPDX-License-Identifier: CC0-1.0

//! The Amazon EFS arm of a backup: what a backup of a FILE SYSTEM captures of it, and what a
//! restore of that recovery point creates.
//!
//! # The rule this module implements
//!
//! A recovery point "describes the original configuration of the backed-up resource" (the model
//! doc for `GetRecoveryPointRestoreMetadata$RestoreMetadata`) and a restore of it re-creates
//! that resource in the service that OWNS it. For an Amazon EFS file system both halves are
//! Amazon EFS's: the configuration is read from that service when the backup is taken, and the
//! file system a restore produces is one Amazon EFS created and answers reads for — so the ARN
//! the restore reports is the one that service minted, never a value composed here.
//!
//! The pairs captured are the ones AWS Backup publishes for an Amazon EFS recovery point (AWS
//! Backup, *Metadata for Amazon EFS*, which the model's doc for `StartRestoreJob$Metadata`
//! links): the file system the backup was taken of, whether it is encrypted and under which
//! key, its performance mode, the creation token it was created with, and whether the restore
//! lands in a new file system. A restore reads them back through the same case-insensitive
//! step every other restore reads its metadata with ([`super::metadata_value`]), so a client
//! that hands the metadata back unchanged restores the file system it was handed.
//!
//! The one value the restore does NOT take from the metadata is the creation token it creates
//! with: that token "ensures the uniqueness (idempotency) of the request" (Amazon EFS's doc for
//! `CreateFileSystem$CreationToken`), and the request here is THIS restore — every restore
//! creates a file system of its own, so two restores of one recovery point, and a restore of a
//! file system that still exists, each create their own rather than colliding on the token the
//! source carried. The source's token stays in the metadata, where it describes the resource the
//! backup was taken of.

use std::collections::BTreeMap;

use smithy_server_runtime::EmbeddedEmulator;

/// AWS Backup's `ResourceType` for an Amazon EFS file system, as this service's own catalogue
/// spells it (`super::SUPPORTED_RESOURCE_TYPES`).
pub const RESOURCE_TYPE_EFS: &str = "EFS";

/// The metadata key that names the file system a backup was taken of — and so the one a
/// restore is of.
///
/// SOURCE: the restore metadata AWS Backup reports for an Amazon EFS recovery point (AWS
/// Backup, *Metadata for Amazon EFS*): "`file-system-id` — The ID of the Amazon EFS file system
/// that is backed up by Backup."
pub const METADATA_FILE_SYSTEM_ID: &str = "file-system-id";

/// Whether that file system is encrypted, and the key it is encrypted under (same source).
const METADATA_ENCRYPTED: &str = "Encrypted";
const METADATA_KMS_KEY_ID: &str = "KmsKeyId";

/// Its performance mode (same source).
const METADATA_PERFORMANCE_MODE: &str = "PerformanceMode";

/// The creation token it was created with (same source).
const METADATA_CREATION_TOKEN: &str = "CreationToken";

/// Whether the restore lands in a NEW file system (same source). A restore this emulator
/// performs always creates one, so the pair a point reports says so.
const METADATA_NEW_FILE_SYSTEM: &str = "newFileSystem";

/// How a boolean pair of that metadata is spelled, which is how Amazon EFS's own reads report
/// one.
const METADATA_TRUE: &str = "true";
const METADATA_FALSE: &str = "false";

/// The file system id an Amazon EFS file system ARN names: the resource portion is
/// `file-system/` followed by that id.
///
/// The resource portion is read through the tree's one parse of an ARN
/// (`::service_common::arn::parse`, whose `resource` is "the sixth field and everything after
/// it, colons included"), the same step every other reading of one in this crate goes through.
#[must_use]
pub fn file_system_id_of(resource_arn: &str) -> Option<&str> {
    ::service_common::arn::parse(resource_arn)?
        .resource
        .strip_prefix(FILE_SYSTEM_RESOURCE_PREFIX)
        .filter(|id| !id.is_empty())
}

/// What the resource portion of a file system's ARN begins with.
const FILE_SYSTEM_RESOURCE_PREFIX: &str = "file-system/";

/// The original configuration of the file system `resource_arn` names, as Amazon EFS itself
/// reports it, for the recovery point a backup of it is about to store.
///
/// An empty map is "nothing was captured": a file system that service does not hold describes
/// no configuration, so the point reports only the pairs it can answer from its own stored
/// members (`super::restore_metadata_of`) rather than a configuration nobody read.
///
/// Asked with NO store guard held: it makes one in-process call and opens no socket.
pub async fn captured_file_system(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
) -> BTreeMap<String, String> {
    let Some(file_system_id) = file_system_id_of(resource_arn) else {
        return BTreeMap::new();
    };
    let described = efs_client(callback, region)
        .describe_file_systems()
        .file_system_id(file_system_id)
        .send()
        .await;
    let Some(file_system) = described
        .ok()
        .and_then(|answer| answer.file_systems.and_then(|held| held.into_iter().next()))
    else {
        return BTreeMap::new();
    };

    let mut metadata = BTreeMap::new();
    metadata.insert(
        METADATA_FILE_SYSTEM_ID.to_string(),
        file_system.file_system_id.clone(),
    );
    metadata.insert(
        METADATA_ENCRYPTED.to_string(),
        if file_system.encrypted.unwrap_or_default() {
            METADATA_TRUE.to_string()
        } else {
            METADATA_FALSE.to_string()
        },
    );
    // The key a file system its own service reports none for is not a key of the account: the
    // pair is reported empty rather than guessed, the way every other capture reports a member
    // the owning service left unset (`super::captured_restore_metadata`).
    metadata.insert(
        METADATA_KMS_KEY_ID.to_string(),
        file_system.kms_key_id.clone().unwrap_or_default(),
    );
    metadata.insert(
        METADATA_PERFORMANCE_MODE.to_string(),
        file_system.performance_mode.as_str().to_string(),
    );
    metadata.insert(
        METADATA_CREATION_TOKEN.to_string(),
        file_system.creation_token.clone(),
    );
    // A restore of this point creates a file system of its own, so the pair the point reports
    // is the one that says so.
    metadata.insert(
        METADATA_NEW_FILE_SYSTEM.to_string(),
        METADATA_TRUE.to_string(),
    );
    metadata
}

/// Perform the restore of an Amazon EFS recovery point: create the file system its metadata
/// describes, in Amazon EFS itself, and answer what that came to.
///
/// The ARN reported is the one Amazon EFS answered with, so the resource this restore reports
/// created is one that service holds and answers reads for.
pub async fn restore_file_system(
    callback: &EmbeddedEmulator,
    restore: &super::RestoreRequest<'_>,
) -> super::RestoreOutcome {
    let file_system_id = super::metadata_value(restore.metadata, METADATA_FILE_SYSTEM_ID)
        .or_else(|| file_system_id_of(restore.source_resource_arn));
    let Some(file_system_id) = file_system_id else {
        // A point whose capture read nothing off Amazon EFS describes no file system, and a
        // resource ARN that names none leaves nothing to restore either.
        return super::RestoreOutcome::Failed(format!(
            "the restore metadata names no {METADATA_FILE_SYSTEM_ID}, so there is no file system \
             to restore"
        ));
    };
    let client = efs_client(callback, restore.region);
    let mut create = client
        .create_file_system()
        // Unique to THIS restore, for the reason given in the module docs.
        .creation_token(restore_creation_token(restore.restore_job_id))
        .encrypted(
            super::metadata_value(restore.metadata, METADATA_ENCRYPTED)
                .is_some_and(|encrypted| encrypted.eq_ignore_ascii_case(METADATA_TRUE)),
        );
    if let Some(kms_key_id) = super::metadata_value(restore.metadata, METADATA_KMS_KEY_ID) {
        create = create.kms_key_id(kms_key_id);
    }
    if let Some(performance_mode) = super::metadata_value(restore.metadata, METADATA_PERFORMANCE_MODE)
    {
        create = create.performance_mode(::aws_sdk_efs::types::PerformanceMode::from(
            performance_mode,
        ));
    }
    // "If this equals True, tags included in the backup will be copied to the restored resource"
    // (model doc for `StartRestoreJob$CopySourceTagsToRestoredResource`) — the tags included in
    // the backup are the ones the recovery point carries, and a restore that was not asked for
    // them creates the file system with none.
    if restore.copy_source_tags {
        for (key, value) in restore.source_tags {
            create = create.tags(
                ::aws_sdk_efs::types::Tag::builder()
                    .key(key)
                    .value(value)
                    .build()
                    .expect("a tag with both members set"),
            );
        }
    }
    match create.send().await {
        Ok(created) => super::RestoreOutcome::Created(created.file_system_arn.unwrap_or_default())
            .named_or_failed(file_system_id),
        Err(error) => super::RestoreOutcome::Failed(format!(
            "the file system the recovery point was taken of could not be restored: {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        )),
    }
}

/// The `CreationToken` a restore creates its file system with: this restore's own identifier,
/// which is unique to it — see the module docs for why it is not the source's.
fn restore_creation_token(restore_job_id: &str) -> String {
    format!("aws-backup-restore-{restore_job_id}")
}

impl super::RestoreOutcome {
    /// The same outcome, unless the owning service answered a created resource with NO ARN:
    /// a restore reports a resource only when that service names one, so an empty ARN is the
    /// failure it is rather than a resource nothing can be read by.
    fn named_or_failed(self, file_system_id: &str) -> Self {
        match self {
            Self::Created(arn) if arn.is_empty() => Self::Failed(format!(
                "the file system restored from the backup of {file_system_id} was created but \
                 its own service reported no ARN for it"
            )),
            other => other,
        }
    }
}

/// The Amazon EFS client this module's two halves reach that service through — ONE
/// construction of the hop for both directions of the same question.
///
/// Configured as every other in-process client in this tree is
/// (`::service_common::eventbridge_client`): the callback routes IN PROCESS to this emulator's
/// own inbound listener, so the endpoint URL is addressing for that transport rather than a
/// host anything connects to; `region` is the Region the backup or the restore runs in; and the
/// credentials are the callback's, which sign this hop and never appear in a response. There is
/// nothing to retry, time out or watch for a stalled stream over an in-process transport, and
/// each of those would need a sleep implementation this client is not given.
fn efs_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_efs::Client {
    let config = ::aws_sdk_efs::Config::builder()
        .behavior_version(::aws_sdk_efs::config::BehaviorVersion::latest())
        .region(::aws_sdk_efs::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://elasticfilesystem.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_efs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_efs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_efs::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_efs::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_efs::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file system id is read off the ARN's resource field, and nothing else is.
    ///
    /// The rows span the ARN forms this service meets: the one Amazon EFS mints, one of another
    /// partition, an ARN of another service, and the malformed values a request can carry.
    #[test]
    fn the_file_system_id_is_the_resource_field_of_an_efs_arn() {
        let cases: [(&str, Option<&str>); 6] = [
            (
                "arn:aws:elasticfilesystem:us-west-2:000000000000:file-system/fs-0123456789abcdef0",
                Some("fs-0123456789abcdef0"),
            ),
            (
                "arn:aws-cn:elasticfilesystem:cn-north-1:000000000000:file-system/fs-01",
                Some("fs-01"),
            ),
            (
                "arn:aws:elasticfilesystem:us-west-2:000000000000:file-system/",
                None,
            ),
            (
                "arn:aws:elasticfilesystem:us-west-2:000000000000:access-point/fsap-01",
                None,
            ),
            ("arn:aws:dynamodb:us-west-2:000000000000:table/orders", None),
            ("fs-0123456789abcdef0", None),
        ];
        for (resource_arn, expected) in cases {
            assert_eq!(
                file_system_id_of(resource_arn),
                expected,
                "case {resource_arn:?}: expected {expected:?}, got {:?}",
                file_system_id_of(resource_arn)
            );
        }
    }

    /// Two restores never create with one token, and the token is not the source's: a token is
    /// derived from the restore that uses it.
    #[test]
    fn each_restore_creates_with_a_token_of_its_own() {
        let first = restore_creation_token("18f4b000-0000-4000-8000-000000000001");
        let second = restore_creation_token("18f4b000-0000-4000-8000-000000000002");
        assert_ne!(
            first, second,
            "case two restores: expected a token per restore, got {first:?} twice"
        );
        for (case, token) in [("the first", &first), ("the second", &second)] {
            assert!(
                !token.is_empty(),
                "case {case}: a restore creates with a token, got {token:?}"
            );
        }
    }
}
