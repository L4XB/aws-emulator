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

use ::service_common::iam_authorization::{self as iam, Decision};

use crate::state::IamState;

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

/// The identity-based documents in force on ONE role, read ONCE: the two calls a mount is
/// decided by walk these rather than reading the store's documents again per call.
struct RolePolicies {
    /// The documents the role carries: its inline policies and the default version of each
    /// managed policy attached to it.
    documents: Vec<iam::PreparedDocument>,
    /// The permissions boundary that CAPS them, for a role carrying one this emulator holds
    /// the document of.
    boundary: Option<Vec<iam::PreparedDocument>>,
    /// Whether the role carries an attachment whose document this account does not hold.
    uncarried: bool,
}

impl RolePolicies {
    /// What `iam` holds in force on `role_arn`, and `None` when nothing of the kind can be
    /// shown: this account's IAM holds no role under that ARN (it may belong to another
    /// account), or the store holds no policies to read for it.
    fn read(iam: &IamState, role_arn: &str) -> Option<Self> {
        // The role itself first: a value this account's IAM holds no role under says nothing
        // about what that role may do.
        iam.roles.values().find(|role| role.arn == role_arn)?;
        let policies = iam.principal_policies(role_arn)?;
        // "A permissions boundary sets the maximum permissions that an identity-based policy
        // can grant to an entity": the boundary CAPS what those policies grant and grants
        // nothing itself. A role carrying none is capped by nothing.
        let boundary = iam
            .permissions_boundary_document(role_arn)
            .map(|document| iam::prepare_documents(::std::slice::from_ref(&document)));
        Some(Self {
            documents: iam::prepare_documents(&policies.documents),
            boundary,
            uncarried: !policies.uncarried.is_empty(),
        })
    }

    /// Whether the documents in force WITHHOLD `action` on `resource` in the condition context
    /// `context` states, read in IAM's own order: an explicit `Deny` wins, a request no
    /// readable statement allows falls to the default deny, and a grant the permissions
    /// boundary does not also allow is not a permission the role has.
    ///
    /// An attachment whose document this account does not hold is a grant this emulator cannot
    /// read, so it cannot be the basis of a refusal — but it cannot overturn one either.
    fn withholds(&self, action: &str, resource: &str, context: &[(String, String)]) -> bool {
        let request = iam::Request::new(action, resource, &[]).with_context(context);
        let stated = iam::identity_decision_prepared(&self.documents, &request);
        let granted =
            stated == Decision::Allowed || (stated != Decision::Denied && self.uncarried);
        // A call an identity-based policy explicitly DENIES is already withheld on that deny,
        // so no ceiling is read for it.
        let capped = if stated == Decision::Denied {
            Decision::Allowed
        } else {
            self.boundary.as_ref().map_or(Decision::Allowed, |boundary| {
                iam::identity_decision_prepared(boundary, &request)
            })
        };
        !granted || capped != Decision::Allowed
    }
}
