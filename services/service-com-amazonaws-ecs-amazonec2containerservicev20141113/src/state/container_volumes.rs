// SPDX-License-Identifier: CC0-1.0

//! WHERE a mounted volume's files live: the task-definition `volumes` a launched container's
//! `mountPoints` name, resolved to the storage each of them is backed by.
//!
//! # The rule this module implements
//!
//! `TaskDefinition$volumes` is "the list of data volume definitions for the task", and each
//! entry "may only specify a `name` and one of either `configuredAtLaunch`,
//! `dockerVolumeConfiguration`, `efsVolumeConfiguration`, `s3filesVolumeConfiguration`,
//! `fsxWindowsFileServerVolumeConfiguration`, or `host`" — so WHICH files a container sees at
//! a mount point follows from the member the volume filled, never from the mount point:
//!
//! * `efsVolumeConfiguration` names an Amazon EFS FILE SYSTEM by its `fileSystemId`, so the
//!   files are that file system's and are held by the service that owns it
//!   ([`::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::mount_file_system`]).
//!   Every task that declares the same file system therefore mounts ONE namespace: what a
//!   container of one task writes, a container of a later task reads. The subtree it is
//!   rooted at is the volume's `rootDirectory` ("the directory within the Amazon EFS file
//!   system to mount as the root directory inside the host"), or — where the
//!   `authorizationConfig` names an access point — the path that access point enforces,
//!   because "the root directory parameter must either be omitted or set to `/` which will
//!   enforce the path set on the EFS access point". An access point that applies a `PosixUser`
//!   is also who the files there belong to. An access point is resolved as a client MOUNTING
//!   one resolves it ([`efs::mount_access_point`]) — the path, the identity and the files
//!   together, and only while it is `available` — so Amazon ECS mounts the same access point
//!   every other component of this emulator that mounts one does.
//!
//!   WHO the mount is made as follows from the same configuration:
//!   `EFSAuthorizationConfig$iam` "determines whether to use the Amazon ECS task role defined
//!   in a task definition when mounting the Amazon EFS file system", so a volume that turns it
//!   on is mounted as that role and what the container may do there is what the role's own
//!   grants allow ([`super::efs_volume_authorization`]): a role that may not make the call a
//!   client mounts the file system with mounts nothing, and one that may not make the call a
//!   client writes with has the volume mounted read-only — the same access a `readOnly` mount
//!   point gives.
//! * a `host` volume with a `sourcePath` is a bind mount of the CONTAINER INSTANCE's own
//!   storage, which "persists at the specified location on the host container instance until
//!   you delete it manually", so its files are held for that instance and that path: a later
//!   task placed on the same instance mounts what an earlier one left.
//! * every other volume — an empty `host` volume, a Docker volume — belongs to the TASK: "if
//!   the `host` parameter is empty, then the Docker daemon assigns a host path for your data
//!   volume. However, the data isn't guaranteed to persist after the containers that are
//!   associated with it stop running". Its files are held for that one task, which is what
//!   makes a volume the way two containers of one task hand data over.
//!
//! A `mountPoints` entry whose `sourceVolume` the revision declares no volume for mounts
//! nothing, and neither does one naming a file system this account does not hold: there is no
//! storage to show, so the path is left as the container's own
//! ([`super::container_filesystem`]) rather than given an invented volume. A volume the TASK
//! ROLE may not mount is not that case: there the launch itself is refused
//! ([`evaluate_efs_volume_setups`]), because Amazon ECS mounts a task's volumes before it
//! starts any container of it, so a mount it may not make is a task that never runs rather
//! than one running without the path it asked for.
//!
//! # Where each half happens
//!
//! The REQUESTS are read off the revision under this store's lock, with the launch
//! ([`super::container_runtime`]): they are the task definition's own members. RESOLVING one
//! is a read of ANOTHER service's store (the file system and its access point), so it happens
//! off this store's lock, in the same pass that starts the container's run.
//!
//! LOCK ORDER: [`mounted_volumes`] takes the Amazon EFS store's lock and then this store's,
//! and the IAM store's for a mount IAM authorization is on for, each holding no other while it
//! does, and hands back owned handles — so it is called with NO guard of this store held, the
//! contract every cross-service read here has.

use ::service_com_amazonaws_efs_magnolioapiservice_v20150201::state as efs;

use super::*;

/// How many volumes this store holds storage for at once. THIS NUMBER IS THE EMULATOR'S, not
/// an AWS quota: each entry is memory of this process, and the entries are pruned as the tasks
/// and container instances they belong to go ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::prune_volume_storage`]),
/// so this is the ceiling a caller placing tasks without end runs into.
pub const MAX_VOLUME_STORAGE: usize = 256;

/// The filesystem a managed Amazon EBS volume is formatted with when the launch's
/// configuration names none: `TaskManagedEBSVolumeConfiguration$filesystemType` is "the Linux
/// filesystem type for the volume ... the available filesystem types are `ext3`, `ext4`, and
/// `xfs`. If no value is specified, the `xfs` filesystem type is used by default".
const DEFAULT_VOLUME_FILESYSTEM_TYPE: &str = "xfs";

/// Which storage of THIS store a volume's files are held in — what the volume's own
/// configuration says its data belongs to (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum VolumeKey {
    /// A volume whose data belongs to the TASK: an empty `host` volume, or a Docker volume.
    Task {
        /// The task the volume was declared for.
        task_arn: String,
        /// `Volume$name`, which is what a `mountPoints` entry names it by.
        name: String,
    },
    /// A bind mount of the CONTAINER INSTANCE's own storage, which outlives the task that
    /// wrote to it.
    Instance {
        /// The instance the path is on.
        container_instance_arn: String,
        /// `HostVolumeProperties$sourcePath`: "the path on the host container instance that's
        /// presented to the container".
        source_path: String,
    },
}

/// ONE mount a launched container needs, read off the revision under this store's lock: the
/// mount point the container declared and the volume it names.
#[derive(Debug, Clone)]
pub struct MountRequest {
    /// `MountPoint$containerPath`.
    container_path: String,
    /// `MountPoint$readOnly`.
    read_only: bool,
    /// Where the files are to come from.
    source: VolumeSource,
    /// What the mount SHOWS the container, as the side that attached the storage states it —
    /// the device, the filesystem type and the capacity its row of the container's mount table
    /// carries ([`super::container_procfs`]).
    filesystem: MountedFilesystem,
}

/// The storage one [`MountRequest`] is backed by.
#[derive(Debug, Clone)]
enum VolumeSource {
    /// An Amazon EFS file system, with the subtree and the access point the volume named.
    FileSystem(FileSystemVolume),
    /// Storage of this store's own, under the key the volume's configuration gives it.
    Held(VolumeKey),
}

/// The Amazon EFS file system one `efsVolumeConfiguration` volume names, with everything
/// resolving the mount of it needs: the subtree and the access point the volume named, and
/// — for a volume that turns IAM authorization on — who the mount is made as.
#[derive(Debug, Clone)]
struct FileSystemVolume {
    /// `EFSVolumeConfiguration$fileSystemId`.
    file_system_id: String,
    /// `EFSVolumeConfiguration$rootDirectory`, when the volume named one.
    root_directory: Option<String>,
    /// `EFSAuthorizationConfig$accessPointId`, when the volume named one.
    access_point_id: Option<String>,
    /// Whether `EFSAuthorizationConfig$iam` turns IAM authorization on for the mount, so it is
    /// made AS the task's own role ([`super::efs_volume_authorization`]).
    iam_authorization: bool,
    /// The role the task runs under, which such a mount is made as
    /// ([`super::resolved_task_role_arn`]) — `None` for a task that resolves none.
    task_role_arn: Option<String>,
    /// The Region the task was placed in, which is where the file system those calls are
    /// authorized against lives.
    region: String,
}

/// The mounts a container of `task` running `definition` under the container definition
/// `container_name` needs, in the order the container declared them.
///
/// Read off the revision's `volumes` and that container definition's `mountPoints`: a mount
/// point naming no declared volume, or a volume with no configuration this emulator holds
/// storage for, is left out — such a path is the container's own rather than a mount of
/// nothing.
pub(super) fn mount_requests(
    definition: &TaskDefinitionRecord,
    container: &ContainerDefinition,
    task: &TaskRecord,
) -> Vec<MountRequest> {
    let mut requests = Vec::new();
    // The Region the task was placed in, which is where the endpoint of a file system another
    // service holds is published ([`file_system_mount_source`]) and where the file system an
    // IAM-authorized mount is decided against lives
    // ([`super::efs_volume_authorization::mount_authorization`]).
    let region = ::service_common::arn::parse(&task.task_arn)
        .map(|arn| arn.region.to_string())
        .unwrap_or_default();
    // The role the task runs under, read once for every volume of it: a mount an
    // `efsVolumeConfiguration` turns IAM authorization on for is made AS this role.
    let task_role_arn =
        resolved_task_role_arn(task.overrides.as_ref(), definition).map(ToString::to_string);
    for mount_point in container.mount_points.iter().flatten() {
        let Some(container_path) = mount_point.container_path.as_deref() else {
            continue;
        };
        let Some(source_volume) = mount_point.source_volume.as_deref() else {
            continue;
        };
        let Some(volume) = definition
            .volumes
            .iter()
            .find(|volume| volume.name.as_deref() == Some(source_volume))
        else {
            // "Must be a volume name referenced in the `name` parameter of task definition
            // `volume`": a name no volume of the revision carries names no storage.
            continue;
        };
        let Some(source) = volume_source(volume, task, task_role_arn.as_deref(), &region) else {
            continue;
        };
        requests.push(MountRequest {
            container_path: container_path.to_string(),
            // "If this value is `false`, then the container can write to the volume. The
            // default value is `false`."
            read_only: mount_point.read_only.unwrap_or(false),
            filesystem: mounted_filesystem(volume, task, &source, &region),
            source,
        });
    }
    requests
}

/// Which storage one declared volume is backed by (see the module docs), and `None` for a
/// volume this emulator holds no storage for — one configured at launch, and the file systems
/// of the services this one does not reach.
fn volume_source(
    volume: &Volume,
    task: &TaskRecord,
    task_role_arn: Option<&str>,
    region: &str,
) -> Option<VolumeSource> {
    let name = volume.name.clone()?;
    if volume.configured_at_launch == Some(true) {
        // A volume the LAUNCH configures: "the configuration for the Amazon EBS volume that
        // Amazon ECS creates and manages on your behalf ... with one volume created for each
        // task" (`TaskManagedEBSVolumeConfiguration`), matched to the revision's volume by name
        // (`RunTaskRequest$volumeConfigurations`). The volume Amazon ECS created for the task
        // is attached to that task, so its files belong to it — and a launch that configured
        // the volume as anything this emulator attaches no storage for mounts nothing.
        managed_ebs_configuration(&name, task)?;
        return Some(VolumeSource::Held(VolumeKey::Task {
            task_arn: task.task_arn.clone(),
            name,
        }));
    }
    if let Some(configuration) = volume.efs_volume_configuration.as_ref() {
        let authorization = configuration.authorization_config.as_ref();
        return Some(VolumeSource::FileSystem(FileSystemVolume {
            file_system_id: configuration.file_system_id.clone(),
            root_directory: configuration.root_directory.clone(),
            access_point_id: authorization
                .and_then(|authorization| authorization.access_point_id.clone()),
            iam_authorization: iam_authorization_enabled(
                authorization.and_then(|authorization| authorization.iam.as_deref()),
            ),
            task_role_arn: task_role_arn.map(ToString::to_string),
            region: region.to_string(),
        }));
    }
    if volume.s3files_volume_configuration.is_some()
        || volume.fsx_windows_file_server_volume_configuration.is_some()
    {
        // The storage of another service this one does not reach: not held here, so the mount
        // point is not given storage this emulator invented for it.
        return None;
    }
    let source_path = volume
        .host
        .as_ref()
        .and_then(|host| host.source_path.as_deref())
        .map(str::trim)
        .filter(|path| !path.is_empty());
    match (source_path, task.container_instance_arn.as_deref()) {
        (Some(source_path), Some(container_instance_arn)) => {
            Some(VolumeSource::Held(VolumeKey::Instance {
                container_instance_arn: container_instance_arn.to_string(),
                source_path: source_path.to_string(),
            }))
        }
        _ => Some(VolumeSource::Held(VolumeKey::Task {
            task_arn: task.task_arn.clone(),
            name,
        })),
    }
}

/// The managed Amazon EBS volume the LAUNCH of `task` configured for the volume `name`, and
/// `None` for a launch that configured that name as anything else — a volume configuration
/// carries one member, and only this one describes a volume Amazon ECS creates and attaches.
fn managed_ebs_configuration<'a>(
    name: &str,
    task: &'a TaskRecord,
) -> Option<&'a TaskManagedEBSVolumeConfiguration> {
    task.volume_configurations
        .iter()
        .find(|configuration| configuration.name == name)
        .and_then(|configuration| configuration.managed_ebs_volume.as_ref())
}

/// What the mount of `volume` SHOWS the container, which is what its row of the container's
/// own mount table carries ([`super::container_procfs`]).
///
/// It follows from the member the volume filled, exactly as the storage behind it does: a
/// volume the launch configured as a managed Amazon EBS volume is a BLOCK DEVICE the task is
/// attached, formatted with the `filesystemType` the configuration asked for — "the available
/// filesystem types are `ext3`, `ext4`, and `xfs`. If no value is specified, the `xfs`
/// filesystem type is used by default" — and sized by its `sizeInGiB`; a volume backed by
/// another component's file system is reached over the network; and every other volume is a
/// bind of storage the container's own root filesystem is on.
fn mounted_filesystem(
    volume: &Volume,
    task: &TaskRecord,
    source: &VolumeSource,
    region: &str,
) -> MountedFilesystem {
    if let VolumeSource::FileSystem(file_system) = source {
        return MountedFilesystem::Network {
            source: file_system_mount_source(
                &file_system.file_system_id,
                file_system.root_directory.as_deref(),
                region,
            ),
            file_system_type: efs::NFS4_FILE_SYSTEM_TYPE.to_string(),
        };
    }
    let name = volume.name.clone().unwrap_or_default();
    match managed_ebs_configuration(&name, task) {
        Some(managed) => MountedFilesystem::BlockDevice {
            volume: name,
            file_system_type: managed
                .filesystem_type
                .clone()
                .unwrap_or_else(|| DEFAULT_VOLUME_FILESYSTEM_TYPE.to_string()),
            // "The size of the volume in GiB", which is the capacity of the device the task is
            // attached — and `None` for a volume sized from a snapshot instead, whose size is
            // that snapshot's and not stated here.
            blocks: managed
                .size_in_gi_b
                .and_then(|gib| u64::try_from(gib).ok())
                .map(|gib| gib.saturating_mul(BLOCKS_PER_GIB)),
        },
        None => MountedFilesystem::HostPath,
    }
}

/// What a client mounting the Amazon EFS file system `file_system_id` names as the source: the
/// DNS name Amazon EFS publishes for a file system, read through that service's own derivation
/// of it ([`efs::file_system_dns_name`]), and the directory of it the volume mounts as the root.
fn file_system_mount_source(
    file_system_id: &str,
    root_directory: Option<&str>,
    region: &str,
) -> String {
    let root = root_directory
        .map(str::trim)
        .filter(|directory| !directory.is_empty())
        .unwrap_or(efs::ROOT_DIRECTORY);
    format!(
        "{}:{root}",
        efs::file_system_dns_name(file_system_id, region)
    )
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The storage this store holds under `key`, minted on the first mount of it and kept from
    /// then on — which is what makes two containers mounting the same volume share one
    /// namespace.
    ///
    /// `None` once this store already holds [`MAX_VOLUME_STORAGE`] volumes and `key` is not
    /// one of them: the mount is then not attached at all rather than given storage that is
    /// dropped.
    pub(super) fn volume_storage(&mut self, key: VolumeKey) -> Option<VolumeFiles> {
        if !self.volume_storage.contains_key(&key) && self.volume_storage.len() >= MAX_VOLUME_STORAGE
        {
            ::tracing::warn!(
                limit = MAX_VOLUME_STORAGE,
                "this emulator is already holding as many task volumes as it holds at once, \
                 so this volume is not mounted"
            );
            return None;
        }
        Some(
            self.volume_storage
                .entry(key)
                .or_insert_with(VolumeFiles::new)
                .clone(),
        )
    }

    /// Forget the storage of every volume whose task or container instance this store no
    /// longer holds: a task's volume goes with the task, and an instance's bind mount with the
    /// instance.
    pub(super) fn prune_volume_storage(&mut self) {
        let tasks = &self.tasks;
        let instances = &self.container_instances;
        self.volume_storage.retain(|key, _| match key {
            VolumeKey::Task { task_arn, .. } => tasks.contains_key(task_arn),
            VolumeKey::Instance {
                container_instance_arn,
                ..
            } => instances.contains_key(container_instance_arn),
        });
    }

    /// Every launch whose Amazon EFS volumes have to be SET UP — one still on its way up,
    /// whose roles Amazon ECS has assumed and whose images it has fetched, that no step has
    /// already refused — with the volumes its containers mount
    /// ([`mounted_file_system_volumes`]).
    ///
    /// The order is the step's: the mount of a volume that turns IAM authorization on is made
    /// as the task role, so a launch whose roles Amazon ECS has not assumed has nothing to
    /// mount as; and a launch another step has refused is stopping for that refusal rather
    /// than for anything a volume could add. A launch whose revision this store no longer
    /// holds mounts nothing, so there is nothing to judge for it.
    fn launches_awaiting_volume_setup(&self) -> Vec<(String, Vec<FileSystemVolume>)> {
        self.tasks
            .values()
            .filter(|task| {
                task.launch_failure.is_none()
                    && task.launch_roles_assumed
                    && task.pull_started_at.is_some()
                    && task.desired_status == STATUS_RUNNING
                    && task.is_pending()
            })
            .filter_map(|task| {
                let definition = self.revision_of_arn(&task.task_definition_arn)?;
                let volumes = mounted_file_system_volumes(definition, task);
                (!volumes.is_empty()).then(|| (task.task_arn.clone(), volumes))
            })
            .collect()
    }

    /// Record why the volumes of one launch could not be set up — the `stoppedReason` the stop
    /// the clock then owes carries ([`TaskRecord::fail_launch`]), the same stop a launch whose
    /// execution resources could not be retrieved earns
    /// ([`Self::record_secret_retrieval`]).
    ///
    /// Only a task that is still on its way UP takes it: one that has started has its
    /// containers already, and one that is stopping is on its way out either way. Nothing
    /// overwrites a failure already recorded.
    pub(super) fn record_volume_setup(&mut self, task_arn: &str, failure: Option<String>) {
        let Some(failure) = failure else {
            return;
        };
        if let Some(task) = self.tasks.get_mut(task_arn) {
            if task.launch_failure.is_none()
                && task.desired_status == STATUS_RUNNING
                && task.is_pending()
            {
                task.launch_failure = Some(failure);
            }
        }
    }
}

/// The mounts `requests` resolve to, each with the storage its volume is backed by.
///
/// A request whose file system this account does not hold, or whose access point it does not
/// hold, resolves to NO mount: there is nothing to show at that path, and nothing is invented
/// for it. See the module docs for the lock order this is called under.
pub(super) fn mounted_volumes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
    requests: &[MountRequest],
) -> Vec<ContainerMount> {
    let mut mounts = Vec::new();
    for request in requests {
        let attached = match &request.source {
            VolumeSource::FileSystem(volume) => mounted_file_system(engine, request, volume),
            VolumeSource::Held(key) => {
                // Bound to its own statement, so this store's lock is released before the
                // mount is attached — attaching takes the VOLUME's own lock, and the contract
                // this module states is that neither is held while the other is taken.
                let files = state.lock().volume_storage(key.clone());
                files.and_then(|files| {
                    ContainerMount::attach(
                        &request.container_path,
                        efs::ROOT_DIRECTORY,
                        request.read_only,
                        FileOwner::default(),
                        MountedFiles::Volume(files),
                    )
                })
            }
        }
        // What the mount SHOWS is the attaching side's statement about the storage, carried
        // from where the volume was read ([`mounted_filesystem`]).
        .map(|mount| mount.showing(request.filesystem.clone()));
        match attached {
            Some(mount) => mounts.push(mount),
            None => ::tracing::warn!(
                container_path = %request.container_path,
                "the volume a mount point names has no storage this emulator holds, so \
                 nothing is mounted at that path"
            ),
        }
    }
    mounts
}

/// [`mounted_volumes`] for one `efsVolumeConfiguration` request: the file system's own files,
/// rooted where the configuration or its access point says, owned by the access point's
/// `PosixUser` where it enforces one, and bounded by what the TASK ROLE may do there when the
/// volume turns IAM authorization on ([`super::efs_volume_authorization`]).
///
/// `None` when there is nothing to mount: a file system this account does not hold, an access
/// point it does not hold or that is not `available` yet, an access point belonging to ANOTHER
/// file system than the volume names — "the root directory parameter must either be omitted or
/// set to `/` which will enforce the path set on the EFS access point", so an access point of
/// another file system is not a view into this volume at all — and a mount the task role may
/// not make.
fn mounted_file_system<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request: &MountRequest,
    volume: &FileSystemVolume,
) -> Option<ContainerMount> {
    let file_system_id = volume.file_system_id.as_str();
    let (root, owner, files, access_point_arn) = match volume.access_point_id.as_deref() {
        // An access point "enforce[s] the path set on the EFS access point" whatever the
        // volume's own `rootDirectory` says, and applies its own identity to every request
        // made through it — the three readings Amazon EFS hands every client that mounts one
        // over together, so Amazon ECS resolves one the way every other mounting component
        // does ([`efs::mount_access_point`]).
        Some(access_point_id) => {
            let access_point =
                efs::mount_access_point(engine, access_point_id, SystemTime::now())?;
            if access_point.file_system_id != file_system_id {
                return None;
            }
            (
                access_point.root_directory.clone(),
                access_point
                    .posix_user
                    .map(|(uid, gid)| FileOwner::of_ids(uid, gid))
                    .unwrap_or_default(),
                access_point.files.clone(),
                Some(access_point.access_point_arn.clone()),
            )
        }
        None => (
            volume
                .root_directory
                .as_deref()
                .map(str::trim)
                .filter(|directory| !directory.is_empty())
                .unwrap_or(efs::ROOT_DIRECTORY)
                .to_string(),
            FileOwner::default(),
            efs::mount_file_system(engine, file_system_id)?,
            None,
        ),
    };
    // What the TASK ROLE may do at the mount, for a volume that turns IAM authorization on:
    // one it may not mount at all is not mounted, and one it may not write through is mounted
    // read-only, exactly as a `readOnly` mount point is.
    let authorization = if volume.iam_authorization {
        mount_authorization(
            engine,
            &volume.region,
            volume.task_role_arn.as_deref(),
            file_system_id,
            access_point_arn.as_deref(),
        )
    } else {
        MountAuthorization::UNRESTRICTED
    };
    if !authorization.mounted {
        // Such a launch is STOPPED before any container of it starts
        // ([`evaluate_efs_volume_setups`]), so this is only reached where the grant went away
        // between that step and the start: nothing is mounted at the path either way, because
        // a mount the role may not make reaches nothing behind the volume.
        ::tracing::info!(
            container_path = %request.container_path,
            %file_system_id,
            "the task role does not authorize the call a client mounts this file system with, \
             so nothing is mounted at that path"
        );
        return None;
    }
    ContainerMount::attach(
        &request.container_path,
        &root,
        request.read_only || !authorization.writable,
        owner,
        MountedFiles::FileSystem(files),
    )
}

/// The Amazon EFS volumes the containers of `task` running `definition` MOUNT, in the order
/// they are declared: what Amazon ECS has to set up before any container of the task starts.
///
/// Read off the same `volumes` and `mountPoints` the mounts themselves are
/// ([`mount_requests`]), so the volumes a launch is judged on are exactly the volumes its
/// containers would be given.
fn mounted_file_system_volumes(
    definition: &TaskDefinitionRecord,
    task: &TaskRecord,
) -> Vec<FileSystemVolume> {
    definition
        .container_definitions
        .iter()
        .flat_map(|container| mount_requests(definition, container, task))
        .filter_map(|request| match request.source {
            VolumeSource::FileSystem(volume) => Some(volume),
            VolumeSource::Held(_) => None,
        })
        .collect()
}

/// The exit status `mount.nfs4` ends with when the SERVER refused the mount, which is the
/// status the account of a refused Amazon EFS mount carries. It is the mount helper's own, not
/// anything AWS publishes.
const MOUNT_ACCESS_DENIED_STATUS: i32 = 32;

/// The `Task$stoppedReason` of a task whose Amazon EFS volume could not be mounted because the
/// task role an IAM-authorized mount is made as may not make the call a client mounts the file
/// system with.
///
/// The error CLASS is the agent's `ResourceInitializationError`, which is what Amazon ECS
/// surfaces for a resource it could not stand up before starting a container
/// ([`super::container_secrets::unable_to_retrieve_resource_message`] is the same stop worded
/// for an execution resource it could not fetch), worded for the step that failed: the mount
/// helper Amazon ECS invokes to set the task's Amazon EFS volumes up, whose own account of a
/// mount the server refused is what the clause carries. `source` is what the client mounted —
/// the file system's published name and the directory it is rooted at
/// ([`file_system_mount_source`]) — so every value in the sentence comes from the volume and
/// from the Region the task was placed in.
fn unable_to_mount_file_system_message(source: &str) -> String {
    format!(
        "ResourceInitializationError: failed to invoke EFS utils commands to set up EFS \
         volumes: stderr: mount.nfs4: access denied by server while mounting {source} : \
         unsuccessful EFS utils command execution; code: {MOUNT_ACCESS_DENIED_STATUS}"
    )
}

/// Set up the Amazon EFS volumes of every launch that is still coming up, and record the
/// launch failure of each launch whose volumes could not be set up.
///
/// Amazon ECS mounts a task's volumes BEFORE it starts the task's containers, so a volume it
/// cannot mount is a task that never runs: no container of it starts, and the task is stopped
/// at the instant it would otherwise have started with the stop code of a task that never ran
/// ([`TaskRecord::fail_launch`], the same exit a launch whose execution resources could not be
/// retrieved takes). A volume whose mount the task role may not make is exactly that case —
/// there is nothing behind the volume for the container to be given — so the launch is refused
/// rather than run with the mount missing.
///
/// Only a launch that is still on its way UP is judged, and only one no step has already
/// refused: the FIRST failure a launch carries is the one it stops with.
///
/// Call it with NO guard of this store held, from the pass that takes a launch's steps
/// ([`super::settle_task_launches`]): the verdict reads the Amazon EFS and IAM stores under
/// those stores' own locks (see the module docs' LOCK ORDER).
pub fn evaluate_efs_volume_setups<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // Bound to its own statement, so this store's lock is released before the stores the
    // verdict reads are asked.
    let launches = {
        let store = state.lock();
        store.launches_awaiting_volume_setup()
    };
    if launches.is_empty() {
        return;
    }
    let verdicts: Vec<(String, Option<String>)> = launches
        .into_iter()
        .map(|(task_arn, volumes)| {
            let failure = volumes
                .iter()
                .find_map(|volume| unmountable_volume(engine, volume));
            (task_arn, failure)
        })
        .collect();
    let mut store = state.lock();
    for (task_arn, failure) in verdicts {
        store.record_volume_setup(&task_arn, failure);
    }
}

/// Why ONE Amazon EFS volume could not be mounted, and `None` for a volume whose mount is
/// authorized — including every volume that does not turn IAM authorization on, which is not
/// mounted as the task role at all, and every question nothing can be shown about
/// ([`super::efs_volume_authorization`]).
fn unmountable_volume<Eng: Send + Sync + 'static>(
    engine: &Eng,
    volume: &FileSystemVolume,
) -> Option<String> {
    if !volume.iam_authorization {
        return None;
    }
    // The access point the mount goes through, which is what the grant is decided in the
    // condition context of — and `None` for a volume that names none, or one whose access
    // point this emulator holds nothing available under, where the mount reaches nothing for a
    // reason of its own ([`mounted_file_system`]).
    let access_point_arn = volume.access_point_id.as_deref().and_then(|named| {
        efs::mount_access_point(engine, named, SystemTime::now())
            .filter(|access_point| access_point.file_system_id == volume.file_system_id)
            .map(|access_point| access_point.access_point_arn)
    });
    let authorization = mount_authorization(
        engine,
        &volume.region,
        volume.task_role_arn.as_deref(),
        &volume.file_system_id,
        access_point_arn.as_deref(),
    );
    (!authorization.mounted).then(|| {
        unable_to_mount_file_system_message(&file_system_mount_source(
            &volume.file_system_id,
            volume.root_directory.as_deref(),
            &volume.region,
        ))
    })
}
