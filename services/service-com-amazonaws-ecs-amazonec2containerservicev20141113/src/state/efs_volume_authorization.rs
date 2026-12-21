// SPDX-License-Identifier: CC0-1.0

//! What the TASK ROLE lets a container do at an Amazon EFS volume mounted with IAM
//! authorization turned on.
//!
//! # The rule this module implements
//!
//! `EFSAuthorizationConfig$iam` "determines whether to use the Amazon ECS task role defined in
//! a task definition when mounting the Amazon EFS file system. If it is turned on, transit
//! encryption must be turned on in the `EFSVolumeConfiguration`. If this parameter is omitted,
//! the default value of `DISABLED` is used." So a volume that turns it ON is mounted AS the
//! role the task runs under ([`crate::state::resolved_task_role_arn`]), and an NFS client
//! mounting an Amazon EFS file system is authorized the way any other client of it is (Amazon
//! EFS User Guide, "Using IAM to control file system data access"):
//!
//! * mounting the file system is [`CLIENT_MOUNT_ACTION`], so a task role the account's IAM
//!   shows does not hold that grant reaches NOTHING behind the volume — the file system is not
//!   mounted into the container at all;
//! * writing through the mount is [`CLIENT_WRITE_ACTION`], so a task role short of THAT grant
//!   has the volume mounted READ-ONLY, exactly as a `mountPoints` entry whose `readOnly` is
//!   `true` does ([`super`]).
//!
//! Both grants are decided on the FILE SYSTEM — the resource those calls are made on — and in
//! the condition context the mount itself publishes: a request made through an access point
//! carries that access point's ARN ([`ACCESS_POINT_ARN_CONDITION_KEY`]), which is what a grant
//! scoped to one access point is written against, so a grant conditioned on ANOTHER access
//! point does not cover this mount. A volume that leaves `iam` at its default is mounted
//! without asking: the task role is not what such a mount is made as.
//!
//! Nothing is withheld on evidence this emulator does not have, which is the reading every
//! question this crate asks of a launch's roles takes
//! ([`crate::state::role_withholds_assumption`]): an engine carrying no IAM store, a task that
//! resolves no task role, and a role ARN this account's IAM holds no role under say nothing
//! about what that role may do, so the mount is left to it.
//!
//! LOCK ORDER: the IAM store's lock is taken with no guard of this service's store held, and
//! only owned values leave it — the contract every cross-store read of a mount has ([`super`]).

use crate::state::role_identity_policies::RolePolicies;

/// The IAM action namespace the calls an NFS client makes on a file system are published in,
/// which is Amazon EFS's own.
const ELASTIC_FILE_SYSTEM_NAMESPACE: &str = "elasticfilesystem";

/// The call a client makes to MOUNT a file system, which a task role short of it reaches
/// nothing behind the volume with.
const CLIENT_MOUNT_ACTION: &str = "elasticfilesystem:ClientMount";

/// The call a client makes to WRITE through a mount of one, which a task role short of it has
/// the volume read-only under.
const CLIENT_WRITE_ACTION: &str = "elasticfilesystem:ClientWrite";

/// The condition key a request made through an access point publishes about itself: the ARN of
/// that access point, which is how a grant is scoped to one of them (Amazon EFS User Guide,
/// "Using IAM to control file system data access").
const ACCESS_POINT_ARN_CONDITION_KEY: &str = "elasticfilesystem:AccessPointArn";

/// The `EFSAuthorizationConfigIAM` value that turns IAM authorization ON, from that enum
/// (`smithy_query(query="shape",shape="EFSAuthorizationConfigIAM")` -> `ENABLED`, `DISABLED`).
const IAM_AUTHORIZATION_ENABLED: &str = "ENABLED";

/// What the task role lets ONE mount of an Amazon EFS volume do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MountAuthorization {
    /// Whether the file system is mounted into the container at all: a role that may not make
    /// the call a client mounts one with reaches nothing behind the volume.
    pub mounted: bool,
    /// Whether the container may WRITE through the mount: a role that may not make the call a
    /// client writes with has it mounted read-only.
    pub writable: bool,
}

impl MountAuthorization {
    /// What a mount that is NOT made as the task role is authorized to do: everything the
    /// volume and the mount point themselves allow. This is the answer for a volume that
    /// leaves `iam` at its default, and for every question nothing can be shown about.
    pub const UNRESTRICTED: Self = Self {
        mounted: true,
        writable: true,
    };
}

/// Whether `iam` — `EFSAuthorizationConfig$iam` as a revision wrote it — turns IAM
/// authorization ON for the mount.
///
/// "If this parameter is omitted, the default value of `DISABLED` is used", and the member's
/// values are the `EFSAuthorizationConfigIAM` enum's, so anything that is not `ENABLED` leaves
/// the mount un-authorized. Read case-insensitively, as every enum value this store reads back
/// is.
pub(super) fn iam_authorization_enabled(iam: Option<&str>) -> bool {
    iam.is_some_and(|value| value.trim().eq_ignore_ascii_case(IAM_AUTHORIZATION_ENABLED))
}

/// What the task role `role_arn` lets a mount of the Amazon EFS file system `file_system_id`
/// do, for a mount made through `access_point_arn` where the volume names an access point.
///
/// [`MountAuthorization::UNRESTRICTED`] for everything that is not an answer about the role
/// (see the module docs): no IAM store, no resolved task role, a role this account's IAM holds
/// no record of.
///
/// Called with NO guard of this service's store held.
pub(super) fn mount_authorization<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    role_arn: Option<&str>,
    file_system_id: &str,
    access_point_arn: Option<&str>,
) -> MountAuthorization {
    let Some(role_arn) = role_arn.map(str::trim).filter(|arn| !arn.is_empty()) else {
        return MountAuthorization::UNRESTRICTED;
    };
    let Some(iam_state) =
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)
    else {
        return MountAuthorization::UNRESTRICTED;
    };
    // Bound to its own statement, so the IAM store's lock is released before the verdict is
    // used: only owned values leave it.
    let held = {
        let store = iam_state.lock();
        RolePolicies::read(&store, role_arn)
    };
    let Some(policies) = held else {
        return MountAuthorization::UNRESTRICTED;
    };
    let resource = file_system_resource(region, file_system_id);
    // The condition context the mount publishes about itself: the access point it goes
    // through, for a volume that names one. A mount made without an access point publishes no
    // value for the key, so a grant conditioned on one is left undecided rather than read as
    // covering a mount that goes through none.
    let context: Vec<(String, String)> = access_point_arn
        .map(|arn| {
            vec![(
                ACCESS_POINT_ARN_CONDITION_KEY.to_string(),
                arn.to_string(),
            )]
        })
        .unwrap_or_default();
    let mounted = !policies.withholds(CLIENT_MOUNT_ACTION, &resource, &context);
    let writable = mounted && !policies.withholds(CLIENT_WRITE_ACTION, &resource, &context);
    MountAuthorization { mounted, writable }
}

/// The resource those calls are made on: the file system itself, in this account and the
/// Region the task was placed in, which is how a policy scoped to one file system names it.
fn file_system_resource(region: &str, file_system_id: &str) -> String {
    ::engine::emulator_arn(
        ELASTIC_FILE_SYSTEM_NAMESPACE,
        region,
        &format!("file-system/{file_system_id}"),
    )
}

