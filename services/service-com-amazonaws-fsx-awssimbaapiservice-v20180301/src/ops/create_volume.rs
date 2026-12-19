// SPDX-License-Identifier: CC0-1.0

//! @op CreateVolume
//!
//! Create an OpenZFS child in the store used by DescribeVolumes and snapshots.
//! This models lineage and configuration, without storing file contents.
//! ONTAP requires the storage virtual machine API and still reports 501.
//!
//! # Modeled contract for `CreateVolume`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json")
//! ```
//!
//! Creates an FSx for ONTAP or Amazon FSx for OpenZFS storage volume.
//!
//! ## Input
//!
//! * `ClientRequestToken` (ClientRequestToken, len 1..63, pattern ^[A-za-z0-9_.-]{0,63}$,
//!   @idempotencyToken) — (Optional) An idempotency token for resource creation, in a string
//!   of up to 63 ASCII characters. This token is automatically filled on your behalf when you
//!   use the Command Line Interface (CLI) or an Amazon Web Services SDK.
//! * `Name` (VolumeName, len 1..203, pattern ^[^\u0000\u0085\u2028\u2029\r\n]{1,203}$)
//!   **required** — Specifies the name of the volume that you're creating.
//! * `OntapConfiguration` (CreateOntapVolumeConfiguration) — Specifies the configuration to
//!   use when creating the ONTAP volume.
//! * `OpenZFSConfiguration` (CreateOpenZFSVolumeConfiguration) — Specifies the configuration
//!   to use when creating the OpenZFS volume.
//! * `Tags` (Tags, len 1..50) — A list of Tag values, with a maximum of 50 elements.
//! * `VolumeType` (VolumeType, one of: ONTAP | OPENZFS) **required** — Specifies the type of
//!   volume to create; ONTAP and OPENZFS are the only valid volume types.
//!
//! ## Output
//!
//! * `Volume` (Volume) — Returned after a successful CreateVolume API operation, describing
//!   the volume just created.
//!
//! ## Errors
//!
//! * `BadRequest` (HTTP 400) — A generic error indicating a failure with a client request.
//! * `FileSystemNotFound` (HTTP 400) — No Amazon FSx file systems were found based upon
//!   supplied parameters.
//! * `IncompatibleParameterError` (HTTP 400) — The error returned when a second request is
//!   received with the same client request token but different parameters settings. A client
//!   request token should always uniquely identify a single request.
//! * `InternalServerError` (HTTP 500) — A generic error indicating a server-side failure.
//! * `MissingVolumeConfiguration` (HTTP 400) — A volume configuration is required for this
//!   operation.
//! * `ServiceLimitExceeded` (HTTP 400) — An error indicating that a particular service limit
//!   was exceeded. You can increase some service limits by contacting Amazon Web Services
//!   Support.
//! * `StorageVirtualMachineNotFound` (HTTP 400) — No FSx for ONTAP SVMs were found based upon
//!   the supplied parameters.
//! * `UnsupportedOperation` (HTTP 400) — The requested operation is not supported for this
//!   resource or API.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{
    self, CreatedByToken, PendingTransition, TransitionTarget, VolumeRecord,
    VOLUME_LIFECYCLE_AVAILABLE, VOLUME_LIFECYCLE_CREATING, VOLUME_TYPE_OPENZFS,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateVolumeError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateVolumeError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.fsx#CreateVolume")]
#[derive(Debug)]
pub enum CreateVolumeErrorModeled {
    BadRequest(BadRequest),
    FileSystemNotFound(FileSystemNotFound),
    IncompatibleParameterError(IncompatibleParameterError),
    InternalServerError(InternalServerError),
    MissingVolumeConfiguration(MissingVolumeConfiguration),
    ServiceLimitExceeded(ServiceLimitExceeded),
    StorageVirtualMachineNotFound(StorageVirtualMachineNotFound),
    UnsupportedOperation(UnsupportedOperation),
    VolumeNotFound(VolumeNotFound),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_volume::CreateVolumeError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateVolumeError = crate::scaffolded::Scaffolded<CreateVolumeErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateVolumeErrorModeled> for CreateVolumeError {
    fn from(modeled: CreateVolumeErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateVolume` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateVolume<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateVolume<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateVolume<Eng>
{
    type Input = CreateVolumeInput;
    type Output = CreateVolumeOutput;
    type Error = CreateVolumeError;

    const NAME: &'static str = "CreateVolume";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_VOLUME_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_VOLUME_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        if input.volume_type == "ONTAP" {
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "CreateVolume",
            ));
        }
        if input.volume_type != VOLUME_TYPE_OPENZFS || input.ontap_configuration.is_some() {
            return Err(bad_request(
                "Use only OpenZFSConfiguration for an OPENZFS volume.",
            ));
        }
        let requested = input.open_zfs_configuration.as_ref().ok_or_else(|| {
            CreateVolumeErrorModeled::MissingVolumeConfiguration(MissingVolumeConfiguration {
                message: Some("Specify OpenZFSConfiguration for an OPENZFS volume.".to_string()),
            })
        })?;
        let region = state::request_region(&ctx.parts().headers);
        let mut tags: BTreeMap<String, String> = input
            .tags
            .iter()
            .flatten()
            .map(|t| (t.key.clone(), t.value.clone()))
            .collect();
        if tags.len() != input.tags.as_ref().map_or(0, Vec::len) {
            return Err(bad_request("Volume tag keys must be unique."));
        }

        // Match the request, independent of tag order or any defaults inherited later.
        let parameters = format!("{:?}", (&region, &input.name, requested, &tags));
        let fingerprint = ::hex::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(
            parameters.as_bytes(),
        ));
        let state = state::service_state(&*self.engine).ok_or_else(|| {
            CreateVolumeErrorModeled::InternalServerError(InternalServerError {
                message: Some("The FSx volume store is unavailable.".to_string()),
            })
        })?;
        let mut store = state.lock();
        store.settle_due_transitions();
        if let Some(token) = input.client_request_token.as_deref() {
            if let Some(prior) = store.volume_tokens.get(token) {
                if let Some(volume) = store.volumes.get(&prior.resource_id) {
                    if prior.fingerprint != fingerprint {
                        return Err(CreateVolumeErrorModeled::IncompatibleParameterError(
                            IncompatibleParameterError {
                                parameter: "ClientRequestToken".to_string(),
                                message: Some(
                                    "The token already identifies a different volume request."
                                        .to_string(),
                                ),
                            },
                        )
                        .into());
                    }
                    return Ok(CreateVolumeOutput {
                        volume: Some(volume.to_volume()),
                    });
                }
                store.volume_tokens.forget(token);
            }
        }

        let parent_id = &requested.parent_volume_id;
        let parent = store
            .volumes
            .get(parent_id)
            .filter(|v| {
                v.resource_arn == state::fsx_arn(&region, state::VOLUME_RESOURCE_TYPE, parent_id)
            })
            .ok_or_else(|| {
                CreateVolumeErrorModeled::VolumeNotFound(VolumeNotFound {
                    message: Some(state::volume_not_found_message(parent_id)),
                })
            })?;
        let fs = store
            .file_systems
            .get(&parent.file_system_id)
            .ok_or_else(|| {
                CreateVolumeErrorModeled::FileSystemNotFound(FileSystemNotFound {
                    message: Some("The parent file system no longer exists.".to_string()),
                })
            })?;
        if parent.lifecycle != VOLUME_LIFECYCLE_AVAILABLE
            || fs.lifecycle != state::LIFECYCLE_AVAILABLE
        {
            return Err(bad_request(
                "The parent volume and its file system must be available.",
            ));
        }
        let parent_config = parent
            .open_zfs_configuration
            .as_ref()
            .ok_or_else(|| bad_request("The parent must be an OpenZFS volume."))?;
        let path = child_path(parent_config, &input.name)?;
        let record_size = validate_configuration(requested, &fs.storage_type)?;
        // Fold from leaves to root. A branch needs at least its own guarantee,
        // or the sum promised to its children if that is greater. Adding both
        // would charge the same space twice. No file bytes are modeled.
        let mut branch = BTreeMap::<&str, i64>::new();
        branch.insert(
            parent_id,
            i64::from(
                requested
                    .storage_capacity_reservation_gi_b
                    .unwrap_or(0)
                    .max(0),
            ),
        );
        let mut volumes = Vec::new();
        for other in store
            .volumes
            .values()
            .filter(|v| v.file_system_id == parent.file_system_id)
        {
            let Some(cfg) = &other.open_zfs_configuration else {
                continue;
            };
            if cfg.parent_volume_id.as_ref() == Some(parent_id) && other.name == input.name {
                return Err(bad_request(
                    "A volume with this name already exists under the parent.",
                ));
            }
            volumes.push((other.volume_id.as_str(), cfg));
        }
        volumes.sort_unstable_by_key(|(_, cfg)| {
            std::cmp::Reverse(cfg.volume_path.as_deref().unwrap_or("").len())
        });
        for (id, cfg) in volumes {
            let children = branch.remove(id).unwrap_or(0);
            let budget = cfg.storage_capacity_quota_gi_b.filter(|&quota| quota >= 0);
            if budget.is_some_and(|limit| children > i64::from(limit)) {
                return Err(bad_request("Volume reservations exceed the parent quota."));
            }
            let need = children.max(i64::from(
                cfg.storage_capacity_reservation_gi_b.unwrap_or(0),
            ));
            if let Some(ancestor) = cfg.parent_volume_id.as_deref() {
                *branch.entry(ancestor).or_default() += need;
            } else if fs
                .storage_capacity
                .is_some_and(|limit| need > i64::from(limit))
            {
                return Err(bad_request(
                    "Volume reservations exceed the file system capacity.",
                ));
            }
        }
        let origin = if let Some(source) = &requested.origin_snapshot {
            let arn = &source.snapshot_arn;
            let snapshot = arn
                .rsplit('/')
                .next()
                .and_then(|id| store.snapshots.get(id))
                .filter(|s| {
                    s.resource_arn == *arn
                        && s.snapshot_type == state::SNAPSHOT_TYPE_OPENZFS
                        && s.resource_arn
                            == state::snapshot_arn(&region, &s.volume_id, &s.snapshot_id)
                        && s.lifecycle == state::SNAPSHOT_LIFECYCLE_AVAILABLE
                })
                .ok_or_else(|| bad_request("Specify the ARN of an available OpenZFS snapshot."))?;
            match source.copy_strategy.as_str() {
                "CLONE" if snapshot.file_system_id != parent.file_system_id => {
                    return Err(bad_request(
                        "A clone must be on the file system of its origin snapshot.",
                    ));
                }
                "CLONE" | "FULL_COPY" => (),
                _ => {
                    return Err(bad_request(
                        "Use CLONE or FULL_COPY when creating a volume.",
                    ))
                }
            }
            Some(OpenZFSOriginSnapshotConfiguration {
                snapshot_arn: Some(arn.clone()),
                copy_strategy: Some(source.copy_strategy.clone()),
            })
        } else {
            None
        };
        if tags.is_empty() {
            tags = state::root_volume_tags(fs);
        }
        let file_system_id = parent.file_system_id.clone();
        let config = OpenZFSVolumeConfiguration {
            parent_volume_id: Some(parent_id.clone()),
            volume_path: Some(path),
            storage_capacity_quota_gi_b: requested.storage_capacity_quota_gi_b,
            storage_capacity_reservation_gi_b: requested.storage_capacity_reservation_gi_b,
            data_compression_type: Some(
                requested
                    .data_compression_type
                    .clone()
                    .unwrap_or_else(|| state::DEFAULT_DATA_COMPRESSION_TYPE.to_string()),
            ),
            record_size_ki_b: Some(record_size),
            copy_tags_to_snapshots: Some(
                requested
                    .copy_tags_to_snapshots
                    .unwrap_or(state::DEFAULT_COPY_TAGS_TO_SNAPSHOTS),
            ),
            read_only: Some(requested.read_only.unwrap_or(false)),
            user_and_group_quotas: requested.user_and_group_quotas.clone(),
            nfs_exports: requested.nfs_exports.clone(),
            origin_snapshot: origin,
            ..Default::default()
        };
        let id = store.mint_volume_id();
        let record = VolumeRecord {
            volume_id: id.clone(),
            file_system_id,
            name: input.name,
            lifecycle: VOLUME_LIFECYCLE_CREATING.to_string(),
            volume_type: input.volume_type,
            tags,
            creation_time: SystemTime::now(),
            resource_arn: state::fsx_arn(&region, state::VOLUME_RESOURCE_TYPE, &id),
            open_zfs_configuration: Some(config),
            pending: Some(PendingTransition::due_now_plus_span(
                TransitionTarget::Available,
            )),
        };
        let volume = record.to_volume();
        store.insert_volume(record).map_err(|limit| {
            CreateVolumeErrorModeled::ServiceLimitExceeded(ServiceLimitExceeded {
                limit: state::SERVICE_LIMIT_VOLUMES_PER_FILE_SYSTEM.to_string(),
                message: Some(state::volume_count_limit_message(limit)),
            })
        })?;
        if let Some(token) = input.client_request_token {
            store.volume_tokens.remember(
                token,
                CreatedByToken {
                    resource_id: id,
                    fingerprint,
                },
            );
        }
        Ok(CreateVolumeOutput {
            volume: Some(volume),
        })
    }
}

fn bad_request(message: &str) -> CreateVolumeError {
    CreateVolumeErrorModeled::BadRequest(BadRequest {
        message: Some(message.to_string()),
    })
    .into()
}

fn child_path(
    parent: &OpenZFSVolumeConfiguration,
    name: &str,
) -> Result<String, CreateVolumeError> {
    let path = parent
        .volume_path
        .as_deref()
        .ok_or_else(|| bad_request("Parent path missing."))?;
    if name.is_empty()
        || matches!(name, "." | "..")
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'-'))
    {
        return Err(bad_request(
            "The name must be a single OpenZFS volume path component.",
        ));
    }
    let full = format!("{path}/{name}");
    if full.len() > 2048 {
        return Err(bad_request(
            "The OpenZFS volume path exceeds 2048 characters.",
        ));
    }
    Ok(full)
}

fn validate_configuration(
    requested: &CreateOpenZFSVolumeConfiguration,
    storage: &str,
) -> Result<i32, CreateVolumeError> {
    let tiered = storage == "INTELLIGENT_TIERING";
    let size = requested.record_size_ki_b.unwrap_or(if tiered {
        1024
    } else {
        state::DEFAULT_RECORD_SIZE_KIB
    });
    let bounds = if tiered { 128..=4096 } else { 4..=1024 };
    if !bounds.contains(&size) || !(size as u32).is_power_of_two() {
        return Err(bad_request("Invalid RecordSizeKiB for this storage type."));
    }
    if let (Some(limit), Some(reservation)) = (
        requested.storage_capacity_quota_gi_b,
        requested.storage_capacity_reservation_gi_b,
    ) {
        if limit >= 0 && reservation > limit {
            return Err(bad_request("A reservation cannot exceed the volume quota."));
        }
    }
    if !matches!(
        requested.data_compression_type.as_deref(),
        None | Some("NONE" | "LZ4" | "ZSTD")
    ) {
        return Err(bad_request("Invalid OpenZFS volume compression type."));
    }
    let mut subjects = BTreeSet::new();
    for q in requested.user_and_group_quotas.iter().flatten() {
        if !matches!(q.r#type.as_str(), "USER" | "GROUP") || !subjects.insert((&q.r#type, q.id)) {
            return Err(bad_request("Specify a single quota per user or group."));
        }
    }
    Ok(size)
}
