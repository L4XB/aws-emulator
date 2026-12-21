// SPDX-License-Identifier: CC0-1.0

//! Whether the ROLE an Amazon EC2 instance runs as lets the container agent on it register the
//! instance into a cluster.
//!
//! # The rule this module implements
//!
//! `RegisterContainerInstance` — "this action is only used by the Amazon ECS agent, and it is not
//! intended for use outside of the agent" — is an Amazon ECS API call like any other, and the
//! agent makes it with the credentials of the instance profile its machine runs as. So the same
//! IAM question every client's call to this service is decided by ([`super::super::service::
//! authorization`]) decides the agent's: does the identity-based policy in force on the calling
//! principal allow `ecs:RegisterContainerInstance` on the cluster the call addresses? A host
//! whose role does not never becomes capacity — the registration is refused, so the cluster
//! never reports it and nothing is placed on it — exactly as a client's call with such a
//! credential is refused `AccessDeniedException`.
//!
//! The action and the resource are the gate's own, so one statement is read one way whoever made
//! the call: `ecs:<OperationName>` with this service's prefix, on the ARN of the CLUSTER the
//! registration addresses — the resource a call addressed to a cluster is judged against. A
//! registration states no condition key of this service's: the cluster is the resource the action
//! is taken on, which a statement's `Resource` element is what narrows.
//!
//! The PRINCIPAL is the role the instance profile associated with the machine carries ("an
//! instance profile can contain only one role"), resolved through Amazon EC2's own record of
//! which profile an instance runs as and IAM's own record of which role that profile carries, so
//! this module keeps no second copy of either.
//!
//! Nothing is withheld on evidence this emulator does not have, which is the reading every
//! question this crate asks of a role takes ([`super::role_withholds_assumption`],
//! [`super::role_identity_policies`]): an engine carrying no IAM store, a machine running as no
//! instance profile at all, a profile or role the account's records hold nothing for, and a role
//! carrying a grant this emulator cannot read each say nothing about what that role may do, so
//! the registration is left to it.
//!
//! LOCK ORDER: read under the IAM store's own lock with no guard of this service's store held
//! (the contract [`super::ec2_capacity`] states).

use crate::state::role_identity_policies::RolePolicies;
use crate::state::IamState;

/// The operation the agent registers an instance with, as IAM publishes its action name.
const REGISTER_CONTAINER_INSTANCE: &str = "RegisterContainerInstance";

/// Whether the account's IAM shows that the agent on a machine running as the instance profile
/// `instance_profile_arn` may NOT register it into the cluster `cluster_arn`.
///
/// `false` for everything that is not such an answer (see the module docs), so a host this
/// emulator can show nothing about registers exactly as it did before.
pub(super) fn registration_withheld(
    iam: &IamState,
    instance_profile_arn: &str,
    cluster_arn: &str,
) -> bool {
    let Some(role_arn) = profile_role_arn(iam, instance_profile_arn) else {
        return false;
    };
    let Some(policies) = RolePolicies::read(iam, &role_arn) else {
        return false;
    };
    // A registration determines no condition key of this service's: the cluster is the resource
    // the action is taken on (see the module docs).
    policies.withholds(&registration_action(), cluster_arn, &[])
}

/// The action the decision is about: `ecs:RegisterContainerInstance`, built from this service's
/// own IAM prefix through the tree's one spelling of an action name.
fn registration_action() -> String {
    ::service_common::iam_authorization::iam_action(
        crate::service::authorization::ACTION_PREFIX,
        REGISTER_CONTAINER_INSTANCE,
    )
}

/// The ARN of the role the instance profile `instance_profile_arn` carries, read out of IAM's OWN
/// record of the profile — the same reading Amazon EC2 takes to decide which role a machine runs
/// as — or `None` when the account holds no such profile or the profile carries no role.
///
/// "An instance profile can contain only one role" (`AddRoleToInstanceProfile`), so the profile
/// names exactly one.
fn profile_role_arn(iam: &IamState, instance_profile_arn: &str) -> Option<String> {
    let name = ::service_common::iam_role::instance_profile_name(instance_profile_arn)?;
    let held = iam.instance_profile_report(
        &::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::name_key(name),
    )?;
    held.roles.first().map(|role| role.arn.clone())
}
