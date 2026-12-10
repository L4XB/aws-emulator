// SPDX-License-Identifier: CC0-1.0

//! The HOME EFS FILE SYSTEM a Studio domain is provisioned with, and the POSIX identities
//! its members hold in it.
//!
//! `DescribeDomain$HomeEfsFileSystemId` is "the ID of the Amazon Elastic File System managed
//! by this Domain" and `CreateDomain$HomeEfsFileSystemCreation` "indicates whether to create
//! a home EFS file system for the domain. Defaults to `Enabled`" — so a domain whose create
//! asked for one HAS a file system, and the id it reports addresses it.
//!
//! A file system is not a resource of this service: it is Amazon EFS's, created with
//! `elasticfilesystem:CreateFileSystem` and addressed by the id that service assigns. So the
//! domain's volume is created THERE, through that service's own API, and the id this crate
//! stores is the one it assigned — which is what makes the member a handle a client can use:
//! `DescribeFileSystems` resolves it, a policy can be put on it and `DeleteFileSystem` takes
//! it away. Amazon EFS is reached the way the rest of this emulator reaches another service —
//! the AWS SDK driven over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) — so no socket is opened and
//! nothing leaves this process.
//!
//! # A volume this emulator could not create is not reported
//!
//! Where Amazon EFS is not mounted beside this service, or would not take the create, the
//! domain carries NO file-system id and every reader reports none: the alternative is an id
//! that addresses nothing, which no client flow the member exists for could follow. The same
//! rule decides the uid below — a home directory exists only in a volume that exists.
//!
//! # The POSIX identity of a member
//!
//! `DescribeUserProfile$HomeEfsFileSystemUid` is "the ID of the user's profile in the Amazon
//! Elastic File System volume": the uid that owns that user's files. It is the service's to
//! allocate — no input member carries it — so each profile of a domain is given the next one
//! in that domain's volume ([`FIRST_HOME_EFS_UID`]) and keeps it for its whole life.

use super::*;

/// `RetentionPolicy$HomeEfsFileSystem`'s documented default: "The default is `Retain`, which
/// specifies to keep the data stored on the Amazon EFS volume." A `DeleteDomain` that names
/// no policy therefore leaves the domain's file system behind.
pub const HOME_EFS_RETENTION_RETAIN: &str = "Retain";

/// `RetentionPolicy$HomeEfsFileSystem`'s other value: "Specify `Delete` to delete the data
/// stored on the Amazon EFS volume." A `DeleteDomain` that names it takes the file system
/// away with the domain.
pub const HOME_EFS_RETENTION_DELETE: &str = "Delete";

/// The first POSIX uid allocated in a domain's home EFS volume, which is the identity the
/// first user profile of a domain holds in it.
///
/// The uid is the service's to pick — no input member carries it — and SageMaker AI's own
/// documented default POSIX identity for a Studio user profile's home directory starts here:
/// 200001, beside the group 1001. A caller that overrides it names its own value in
/// `CustomPosixUserConfig$Uid`, which the model bounds `range 10000..4000000`, and this floor
/// is inside that range, so a service-allocated identity and a caller-configured one are
/// values of one space.
///
/// A domain holds at most [`USER_PROFILE_QUOTA`] profiles, so the uids of one volume stay
/// well inside both that range and `EfsUid`'s modelled `length 0..10`.
pub const FIRST_HOME_EFS_UID: u32 = 200_001;

/// The `CreationToken` the domain `domain_id`'s home EFS file system is created under: the
/// domain's OWN id.
///
/// That member is "a string of up to 64 ASCII characters" Amazon EFS uses "to ensure
/// idempotent creation", so the volume of a domain has to be named by something stable and
/// the domain's own id is exactly that: it is server-minted
/// (`^d-(-*[a-z0-9]){1,61}$`), carries nothing of the caller's, never changes for the life of
/// the domain, and is unique across the account's domains — so the volume is created once
/// however many times the provisioning is attempted, and two domains can never be handed one
/// volume. `DomainId` is modelled `length 0..63`, which is inside `CreationToken`'s own
/// `length 1..64` for every id the member admits.
#[must_use]
pub fn home_efs_creation_token(domain_id: &str) -> String {
    domain_id.to_string()
}

/// Create the home EFS file system of the domain `domain_id` and answer the id Amazon EFS
/// assigned it, or `None` where this emulator could not create it (see the module
/// documentation).
///
/// Call it with NO state guard held — it awaits.
pub async fn create_home_efs_file_system(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    domain_id: &str,
) -> Option<String> {
    let client = efs(ctx, region)?;
    match client
        .create_file_system()
        .creation_token(home_efs_creation_token(domain_id))
        .send()
        .await
    {
        Ok(created) => Some(created.file_system_id.clone()),
        Err(error) => {
            // At `warn`: a deployment where this hop fails is one where no domain reports a
            // home file system at all, and it IS why none is reported.
            ::tracing::warn!(
                %region,
                domain = domain_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the home EFS file system of this domain could not be created in Amazon EFS, \
                 so the domain reports none"
            );
            None
        }
    }
}

/// Delete the home EFS file system `file_system_id`, i.e. take the volume away with the
/// domain a `DeleteDomain` asked to delete the data on ([`HOME_EFS_RETENTION_DELETE`]).
///
/// Best effort: the answer to the caller is already decided — the domain's teardown is in
/// flight — so an Amazon EFS call that fails here cannot change it, and is recorded instead.
/// Call it with NO state guard held — it awaits.
pub async fn delete_home_efs_file_system(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    file_system_id: &str,
) {
    let Some(client) = efs(ctx, region) else {
        return;
    };
    if let Err(error) = client
        .delete_file_system()
        .file_system_id(file_system_id)
        .send()
        .await
    {
        ::tracing::warn!(
            %region,
            file_system = file_system_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the home EFS file system of a deleted domain was not deleted in Amazon EFS"
        );
    }
}

impl Domain {
    /// Allocate the next POSIX uid in this domain's home EFS volume, i.e. the identity the
    /// home directory of a member created now is owned by — or `None` for a domain that has
    /// no volume at all, where there is no directory for a uid to own.
    ///
    /// Each call answers a value no earlier call answered for this domain, so two members
    /// never share one identity, and the counter is never rewound: a uid freed by a deleted
    /// member is not handed to the next one, the way a POSIX system does not recycle a uid
    /// while files it owns may still be on the volume.
    pub fn allocate_home_efs_uid(&mut self) -> Option<String> {
        self.home_efs_file_system_id.as_ref()?;
        let uid = FIRST_HOME_EFS_UID + self.home_efs_uids_allocated;
        self.home_efs_uids_allocated += 1;
        Some(uid.to_string())
    }
}

/// An AWS SDK client for Amazon EFS over the in-process callback into this same emulator,
/// built the way this crate builds the client for every other service it asks
/// ([`crate::state::domain_network`]).
///
/// `region` is the request's own signing region, so the domain's volume is created where the
/// domain lives. The endpoint URL is only the address the callback's transport routes on IN
/// PROCESS: no socket is opened, no name is resolved and nothing leaves this process. The
/// credentials are the callback's, which sign this in-process hop and never appear in a
/// response.
///
/// The Region a request is signed for is CALLER-SUPPLIED text and here it would end up in an
/// endpoint URL's authority, so it is read as a Region LABEL
/// (`service_common::arn::region_label`, the one place this tree states that grammar): `None`
/// for a value that would name an authority the caller chose rather than the peer service
/// this emulator asks.
///
/// There is nothing to retry, time out or watch for a stalled stream on an in-process
/// transport, and each of those would need a sleep implementation this client is not given;
/// the identity is likewise used directly rather than cached.
fn efs(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_efs::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_efs::Config::builder()
        .behavior_version(::aws_sdk_efs::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_efs::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://elasticfilesystem.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_efs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_efs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_efs::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_efs::config::StalledStreamProtectionConfig::disabled())
        .build();
    Some(::aws_sdk_efs::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the creation token of a domain's volume is derived from that domain's own id, so
    /// it is idempotent per domain, distinct between domains, and inside `CreationToken`'s
    /// modelled `length 1..64`.
    #[test]
    fn one_domain_names_one_creation_token() {
        // The id widths `DomainId`'s own pattern admits (`^d-(-*[a-z0-9]){1,61}$`): the
        // shortest, the width this crate mints, and the longest.
        let domain_ids = [
            "d-a".to_string(),
            "d-0123456789ab".to_string(),
            format!("d-{}", "a".repeat(61)),
        ];
        let mut seen: Vec<String> = Vec::new();
        for domain_id in &domain_ids {
            let token = home_efs_creation_token(domain_id);
            assert!(
                token == home_efs_creation_token(domain_id),
                "case {domain_id:?}: the token is not stable, got {token:?}"
            );
            assert!(
                !token.is_empty() && token.len() <= 64,
                "case {domain_id:?}: expected a token of 1..64 characters, got {} in {token:?}",
                token.len()
            );
            assert!(
                !seen.contains(&token),
                "case {domain_id:?}: expected a token no other domain uses, got {token:?} \
                 among {seen:?}"
            );
            seen.push(token);
        }
    }

    /// A domain record whose home volume is `file_system_id`, for driving the allocation
    /// below. Every other member is the smallest value its type admits: nothing here reads
    /// them.
    fn domain_holding(file_system_id: Option<&str>) -> Domain {
        Domain {
            id: "d-0123456789ab".to_string(),
            arn: String::new(),
            name: String::new(),
            url: String::new(),
            auth_mode: AUTH_MODE_IAM.to_string(),
            default_user_settings: crate::ops::types::UserSettings::default(),
            domain_settings: None,
            default_space_settings: None,
            subnet_ids: None,
            vpc_id: None,
            kms_key_id: None,
            home_efs_file_system_kms_key_id: None,
            app_network_access_type: DEFAULT_APP_NETWORK_ACCESS_TYPE.to_string(),
            app_security_group_management: None,
            home_efs_file_system_creation: DEFAULT_HOME_EFS_FILE_SYSTEM_CREATION.to_string(),
            home_efs_file_system_id: file_system_id.map(str::to_string),
            home_efs_uids_allocated: 0,
            tag_propagation: DEFAULT_TAG_PROPAGATION.to_string(),
            status: DOMAIN_STATUS_IN_SERVICE.to_string(),
            failure_reason: None,
            creation_failure_reason: None,
            tags: Vec::new(),
            creation_time: SystemTime::UNIX_EPOCH,
            last_modified_time: SystemTime::UNIX_EPOCH,
            in_service_due_at: SystemTime::UNIX_EPOCH,
            removal_due_at: None,
        }
    }

    /// RULE: a domain that HAS a volume allocates one numeric identity per member — distinct,
    /// never handed out twice, inside `EfsUid`'s modelled shape (`^\d+$`, `length 0..10`) and
    /// inside the range a POSIX identity of this service takes — and a domain with no volume
    /// allocates none at all.
    #[test]
    fn a_volume_allocates_one_identity_per_member() {
        let mut without = domain_holding(None);
        assert!(
            without.allocate_home_efs_uid().is_none(),
            "case \"no volume\": expected no identity, got {:?}",
            without.home_efs_file_system_id
        );

        let mut domain = domain_holding(Some("fs-0123456789abcdef0"));
        // One allocation per profile the quota admits, which is the most one domain can hold.
        let allocated: Vec<String> = (0..USER_PROFILE_QUOTA)
            .map(|ordinal| {
                domain
                    .allocate_home_efs_uid()
                    .unwrap_or_else(|| panic!("case {ordinal}: expected an allocated identity"))
            })
            .collect();
        for (ordinal, uid) in allocated.iter().enumerate() {
            assert!(
                uid.chars().all(|character| character.is_ascii_digit()) && uid.len() <= 10,
                "case {ordinal}: expected a uid `EfsUid` admits, got {uid:?}"
            );
            let value: u32 = uid.parse().expect("the uid is decimal");
            let ceiling = FIRST_HOME_EFS_UID + USER_PROFILE_QUOTA as u32;
            assert!(
                (FIRST_HOME_EFS_UID..ceiling).contains(&value),
                "case {ordinal}: expected a uid in {FIRST_HOME_EFS_UID}..{ceiling}, got {value}"
            );
        }
        let distinct: BTreeSet<&String> = allocated.iter().collect();
        assert!(
            distinct.len() == allocated.len(),
            "expected {} distinct uids, got {}",
            allocated.len(),
            distinct.len()
        );
    }
}
