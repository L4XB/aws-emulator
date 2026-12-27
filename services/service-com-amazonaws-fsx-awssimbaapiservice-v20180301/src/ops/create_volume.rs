// SPDX-License-Identifier: CC0-1.0

//! @op CreateVolume
//!
//! Store OpenZFS children and snapshot origins alongside the file system's root.
//! This operation models the control plane. It does not copy file contents or mount NFS.
//! ONTAP still requires a storage virtual machine and remains unimplemented.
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

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::types::*;
use crate::state::{
    fsx_arn, root_volume_tags, volume_count_limit_message, CreatedByToken, PendingTransition,
    TransitionTarget, VolumeRecord, DEFAULT_COPY_TAGS_TO_SNAPSHOTS, DEFAULT_DATA_COMPRESSION_TYPE,
    DEFAULT_RECORD_SIZE_KIB, LIFECYCLE_AVAILABLE, SERVICE_LIMIT_VOLUMES_PER_FILE_SYSTEM,
    SNAPSHOT_LIFECYCLE_AVAILABLE, VOLUME_LIFECYCLE_AVAILABLE, VOLUME_LIFECYCLE_CREATING,
    VOLUME_RESOURCE_TYPE, VOLUME_TYPE_OPENZFS,
};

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
        if input.volume_type != VOLUME_TYPE_OPENZFS {
            // ONTAP requires a storage virtual machine, which the emulator cannot create yet.
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "CreateVolume",
            ));
        }
        let Some(config) = input.open_zfs_configuration.as_ref() else {
            return Err(CreateVolumeErrorModeled::MissingVolumeConfiguration(
                MissingVolumeConfiguration {
                    message: Some("An OpenZFS volume requires OpenZFSConfiguration.".into()),
                },
            )
            .into());
        };
        if input.ontap_configuration.is_some() {
            return Err(invalid(
                "An OpenZFS volume cannot specify OntapConfiguration.",
            ));
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                CreateVolumeErrorModeled::InternalServerError(InternalServerError {
                    message: Some("The FSx volume store is unavailable.".into()),
                })
                .into(),
            );
        };
        let region = crate::state::request_region(&ctx.parts().headers);
        let mut tags = BTreeMap::new();
        for tag in input.tags.iter().flatten() {
            if tags.insert(tag.key.clone(), tag.value.clone()).is_some() {
                return Err(invalid("Tag keys must be unique."));
            }
        }
        let fingerprint = volume_fingerprint(&region, &input.name, config, &tags);
        let mut store = state.lock();
        store.settle_due_transitions();
        if let Some(token) = input.client_request_token.as_deref() {
            if let Some(prior) = store.volume_tokens.get(token).cloned() {
                if let Some(record) = store.volumes.get(&prior.resource_id) {
                    if prior.fingerprint != fingerprint {
                        return Err(CreateVolumeErrorModeled::IncompatibleParameterError(
                            IncompatibleParameterError {
                                parameter: "ClientRequestToken".into(),
                                message: Some(
                                    "The token already identifies a different volume request."
                                        .into(),
                                ),
                            },
                        )
                        .into());
                    }
                    return Ok(CreateVolumeOutput {
                        volume: Some(record.to_volume()),
                    });
                }
                store.volume_tokens.forget(token);
            }
        }

        let Some(parent) = store.volumes.get(&config.parent_volume_id) else {
            return Err(CreateVolumeErrorModeled::VolumeNotFound(VolumeNotFound {
                message: Some("The requested parent volume does not exist.".into()),
            })
            .into());
        };
        let Some(parent_config) = parent.open_zfs_configuration.as_ref() else {
            return Err(invalid("The parent must be an OpenZFS volume."));
        };
        let Some(system) = store.file_systems.get(&parent.file_system_id) else {
            return Err(
                CreateVolumeErrorModeled::FileSystemNotFound(FileSystemNotFound {
                    message: Some("The parent file system does not exist.".into()),
                })
                .into(),
            );
        };
        if parent.lifecycle != VOLUME_LIFECYCLE_AVAILABLE || system.lifecycle != LIFECYCLE_AVAILABLE
        {
            return Err(invalid(
                "The parent volume and file system must be available.",
            ));
        }
        let Some(parent_path) = parent_config.volume_path.as_deref() else {
            return Err(invalid("The parent has no volume path."));
        };
        if input.name.contains('/') || matches!(input.name.as_str(), "." | "..") {
            return Err(invalid("The volume name must be a single path component."));
        }
        // A reservation consumes the shared file-system pool even when the new
        // volume is below a different branch. A quota alone allocates no space.
        let mut system_reserved = 0_i64;
        let mut siblings_reserved = 0_i64;
        for existing in store.volumes.values() {
            if existing.file_system_id != parent.file_system_id {
                continue;
            }
            let Some(other) = existing.open_zfs_configuration.as_ref() else {
                continue;
            };
            let amount = i64::from(
                other
                    .storage_capacity_reservation_gi_b
                    .unwrap_or_default()
                    .max(0),
            );
            system_reserved += amount;
            if other.parent_volume_id.as_deref() == Some(config.parent_volume_id.as_str()) {
                if existing.name == input.name {
                    return Err(invalid("This parent already has a volume with that name."));
                }
                siblings_reserved += amount;
            }
        }
        let intelligent = system.storage_type == "INTELLIGENT_TIERING";
        let record_size = config.record_size_ki_b.unwrap_or(if intelligent {
            1024
        } else {
            DEFAULT_RECORD_SIZE_KIB
        });
        let allowed = if intelligent {
            matches!(record_size, 128 | 256 | 512 | 1024 | 2048 | 4096)
        } else {
            matches!(record_size, 4 | 8 | 16 | 32 | 64 | 128 | 256 | 512 | 1024)
        };
        if !allowed {
            return Err(invalid("RecordSizeKiB is invalid for this storage class."));
        }
        let reservation = config
            .storage_capacity_reservation_gi_b
            .unwrap_or_default()
            .max(0);
        let quota = config.storage_capacity_quota_gi_b.unwrap_or(-1);
        if quota >= 0 && reservation > quota {
            return Err(invalid("The reservation exceeds the volume quota."));
        }
        if let Some(cap) = parent_config
            .storage_capacity_quota_gi_b
            .filter(|v| *v >= 0)
        {
            if quota > cap || siblings_reserved + i64::from(reservation) > i64::from(cap) {
                return Err(invalid("The child would exceed the parent quota."));
            }
        }
        if system.storage_capacity.is_some_and(|available| {
            system_reserved + i64::from(reservation) > i64::from(available)
        }) {
            return Err(invalid(
                "Insufficient unreserved capacity on the file system.",
            ));
        }
        let origin = if let Some(source) = config.origin_snapshot.as_ref() {
            let snapshot = store
                .snapshots
                .values()
                .find(|s| s.resource_arn == source.snapshot_arn);
            let Some(snapshot) = snapshot else {
                return Err(invalid("The origin snapshot was not found."));
            };
            if snapshot.file_system_id != parent.file_system_id
                || snapshot.lifecycle != SNAPSHOT_LIFECYCLE_AVAILABLE
            {
                return Err(invalid(
                    "The origin must be an available snapshot on the destination file system.",
                ));
            }
            if !matches!(source.copy_strategy.as_str(), "CLONE" | "FULL_COPY") {
                return Err(invalid("Creating a volume requires CLONE or FULL_COPY."));
            }
            Some(OpenZFSOriginSnapshotConfiguration {
                snapshot_arn: Some(snapshot.resource_arn.clone()),
                copy_strategy: Some(source.copy_strategy.clone()),
            })
        } else {
            None
        };
        let settings = OpenZFSVolumeConfiguration {
            parent_volume_id: Some(parent.volume_id.clone()),
            volume_path: Some(format!("{parent_path}/{}", input.name)),
            storage_capacity_reservation_gi_b: config.storage_capacity_reservation_gi_b,
            storage_capacity_quota_gi_b: config.storage_capacity_quota_gi_b,
            record_size_ki_b: Some(record_size),
            data_compression_type: Some(
                config
                    .data_compression_type
                    .clone()
                    .unwrap_or_else(|| DEFAULT_DATA_COMPRESSION_TYPE.into()),
            ),
            copy_tags_to_snapshots: Some(
                config
                    .copy_tags_to_snapshots
                    .unwrap_or(DEFAULT_COPY_TAGS_TO_SNAPSHOTS),
            ),
            read_only: Some(config.read_only.unwrap_or(false)),
            origin_snapshot: origin,
            nfs_exports: config.nfs_exports.clone(),
            user_and_group_quotas: config.user_and_group_quotas.clone(),
            ..Default::default()
        };
        let file_system_id = parent.file_system_id.clone();
        if tags.is_empty() {
            tags = root_volume_tags(system);
        }
        let id = store.mint_volume_id();
        let record = VolumeRecord {
            resource_arn: fsx_arn(&region, VOLUME_RESOURCE_TYPE, &id),
            volume_id: id.clone(),
            volume_type: input.volume_type,
            name: input.name,
            file_system_id,
            lifecycle: VOLUME_LIFECYCLE_CREATING.into(),
            creation_time: SystemTime::now(),
            tags,
            open_zfs_configuration: Some(settings),
            pending: Some(PendingTransition::due_now_plus_span(
                TransitionTarget::Available,
            )),
        };
        if let Err(limit) = store.insert_volume(record.clone()) {
            return Err(
                CreateVolumeErrorModeled::ServiceLimitExceeded(ServiceLimitExceeded {
                    limit: SERVICE_LIMIT_VOLUMES_PER_FILE_SYSTEM.into(),
                    message: Some(volume_count_limit_message(limit)),
                })
                .into(),
            );
        }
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
            volume: Some(record.to_volume()),
        })
    }
}

fn invalid(message: &str) -> CreateVolumeError {
    CreateVolumeErrorModeled::BadRequest(BadRequest {
        message: Some(message.into()),
    })
    .into()
}

/// As for snapshot creation, store a fixed-size digest and ignore the order of tag keys.
fn volume_fingerprint(
    region: &str,
    name: &str,
    config: &CreateOpenZFSVolumeConfiguration,
    tags: &BTreeMap<String, String>,
) -> String {
    let params = format!("{region:?}|{name:?}|{config:?}|{tags:?}");
    ::hex::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(
        params.as_bytes(),
    ))
}
