// SPDX-License-Identifier: CC0-1.0

//! Whether the SERVICE ROLE a deployment group names may manage the MANAGED
//! LIFECYCLE HOOK CodeDeploy keeps on each Auto Scaling group that group deploys
//! to.
//!
//! # The rule this module implements
//!
//! A deployment group that names Auto Scaling groups is one CodeDeploy wires a
//! lifecycle hook onto: it installs the hook that holds each launching instance
//! while the current revision is deployed to it, and removes it when the group
//! stops deploying to that Auto Scaling group. Both calls are made AS the group's
//! `serviceRoleArn`, "a service role Amazon Resource Name (ARN) that allows
//! CodeDeploy to act on the user's behalf when interacting with Amazon Web Services
//! services"
//! (`smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="serviceRoleArn")`),
//! so a role that is not granted them cannot wire the group at all — and the model
//! carries exactly that refusal: `InvalidRoleException` (client, HTTP 400) is "the
//! service role ARN was specified in an invalid format. Or, if an Auto Scaling group
//! was specified, the specified service role does not grant the appropriate
//! permissions to Amazon EC2 Auto Scaling"
//! (`smithy_query(query="shape",shape="InvalidRoleException")`).
//!
//! The verdict is therefore a REFUSAL OF THE CALL, not an in-band deployment
//! failure the way the calls a deployment makes are
//! ([`super::service_role_permissions`]): the hook is installed by the call that
//! wires the group, so a role that cannot install it leaves nothing to be created,
//! and the refusal is raised before anything is stored.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **which calls** — [`MANAGED_HOOK_ACTIONS`], the Amazon EC2 Auto Scaling
//!    actions CodeDeploy performs on a named group to keep its managed hook;
//! 2. **which resources** — the Auto Scaling groups the request names, read as the
//!    ARNs the service that OWNS them holds for them
//!    ([`super::auto_scaling_groups`]), so a role granted an action on exactly
//!    those groups is allowed it exactly as one granted it on everything;
//! 3. **what the role may do, and the decision** —
//!    [`super::service_role::first_ungranted_call`], this crate's ONE reading of
//!    what the documents in force on a service role allow: the identity-based
//!    documents the IAM store holds for the role, the permissions boundary that
//!    caps them, and [`::service_common::iam_authorization`]'s evaluation of them
//!    against `(action, resource)`.
//!
//! Nothing is refused on evidence this emulator does not have, exactly as in
//! [`super::service_role_permissions`]: an engine carrying no IAM store, a
//! `serviceRoleArn` the store holds no role for, a role carrying no readable policy
//! document, and a role carrying an attachment whose document this account does not
//! hold all show nothing about the role and let the call go ahead. A name the
//! account holds no Auto Scaling group for shows nothing either — that name is
//! refused for itself ([`super::auto_scaling_groups`]).
//!
//! Each store is read with the others unlocked: the Auto Scaling store, then the
//! IAM store, and never either while this service's own store is held.

use super::service_role::{first_ungranted_call, iam_state, IamState};

/// The Amazon EC2 Auto Scaling actions a deployment group's service role has to be
/// granted on every Auto Scaling group the group names, in the order they are asked
/// about.
///
/// CodeDeploy keeps ONE managed lifecycle hook per Auto Scaling group a deployment
/// group deploys to: it is PUT when the group is wired to that Auto Scaling group
/// and DELETED when it stops being, which are the two calls named here (the
/// operations Amazon EC2 Auto Scaling names `PutLifecycleHook` and
/// `DeleteLifecycleHook`). A role missing either cannot keep the hook, so each is
/// asked about; the refusal names the first one the role is not granted.
pub const MANAGED_HOOK_ACTIONS: &[&str] = &[
    "autoscaling:PutLifecycleHook",
    "autoscaling:DeleteLifecycleHook",
];

/// `None` when this emulator has no reason to think the role `role_arn` could not
/// keep the managed hook on every Auto Scaling group of `named`; otherwise the
/// `InvalidRoleException` message that refuses the call.
///
/// `named` is the `autoScalingGroups` list the request states: a call naming none
/// wires no hook and so asks nothing of the role here.
///
/// Call it with the handler's `&*self.engine` and no store of this service locked:
/// it takes the Auto Scaling store's lock and then the IAM store's, one at a time.
pub fn missing_hook_permission_message<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
    named: &[String],
) -> Option<String> {
    // The groups the hook calls would act on, read from the store the service that
    // OWNS them writes: a name no group answers to names no resource to ask about,
    // and is refused for itself ([`super::auto_scaling_groups`]).
    let groups: Vec<String> = super::auto_scaling_groups::held_groups(engine, named)
        .into_iter()
        .map(|(_, arn)| arn)
        .collect();
    if groups.is_empty() {
        return None;
    }
    let iam = iam_state(engine)?;
    let held = iam.lock();
    let action = ungranted_action(&held, role_arn, &groups)?;
    Some(missing_permission_sentence(role_arn, action))
}

/// The first action of [`MANAGED_HOOK_ACTIONS`] the role `role_arn` is not granted
/// on every resource of `resources`, or `None` when it is granted all of them — and
/// `None` whenever the store shows nothing about the role at all (see this module's
/// own documentation).
///
/// Each action is asked about on its own, over every group the hook is kept on: a
/// role granted the action on only some of them cannot keep them all, so one
/// ungranted group is enough to name that action. The reading of the role's
/// documents is the crate's one reading of them
/// ([`super::service_role::first_ungranted_call`]).
fn ungranted_action(iam: &IamState, role_arn: &str, resources: &[String]) -> Option<&'static str> {
    MANAGED_HOOK_ACTIONS.iter().copied().find(|action| {
        let calls: Vec<(&str, &str)> = resources
            .iter()
            .map(|resource| (*action, resource.as_str()))
            .collect();
        first_ungranted_call(iam, role_arn, &calls).is_some()
    })
}

/// `InvalidRoleException`'s message as CodeDeploy words a service role that is not
/// granted an Auto Scaling operation it has to perform for the group.
///
/// The sentence is fixed; its variable parts are the role the REQUEST named and the
/// operation that role is not granted — what has to change, and where.
#[must_use]
pub fn missing_permission_sentence(role_arn: &str, action: &str) -> String {
    format!(
        "The service role {role_arn} doesn't have permission to perform the following \
         operation: {action}"
    )
}

/// The `serviceRoleArn` and the `autoScalingGroups` the deployment group
/// `group_name` of `application_name` carries RIGHT NOW, or `None` when this store
/// holds no such group.
///
/// A call that re-wires a group's Auto Scaling groups or moves it onto another
/// service role still leaves it deploying through the managed hook, under the role
/// and to the groups it would have AFTER the call: the member the request states, or
/// the one the group already carries. That is the pair the question above is asked
/// about. Read from this service's own store with no other store locked, so both are
/// what a read of the group would report; the store is released before the other
/// stores are consulted.
pub fn stored_hook_wiring<Eng: Send + Sync + 'static>(
    engine: &Eng,
    application_name: &str,
    group_name: &str,
) -> Option<(String, Vec<String>)> {
    let state = super::service_state(engine)?;
    let store = state.lock();
    let group = store
        .applications
        .get(application_name)?
        .deployment_groups
        .get(group_name)?;
    Some((
        group.service_role_arn.clone(),
        group.auto_scaling_groups.clone(),
    ))
}

#[cfg(test)]
mod tests {
    //! How the refusal is worded. WHICH role the account holds, what its documents
    //! grant and which operation the refusal then names is asserted end to end
    //! against IAM's and Auto Scaling's own records in
    //! `tests/all/auto_scaling_managed_launch_hook.rs`.

    use super::*;

    #[test]
    fn the_sentence_names_the_role_and_the_operation_it_is_not_granted() {
        // Rows differ along the action asked about and along the form of the role
        // ARN (`Role` is a bare string,
        // `smithy_query(query="shape",shape="Role")`): the sentence interpolates
        // both and fixes everything around them.
        let cases: &[(&str, &str, &str, &str)] = &[
            (
                "the hook install, a role at the account root",
                "arn:aws:iam::123456789012:role/CodeDeployRole",
                "autoscaling:PutLifecycleHook",
                "The service role arn:aws:iam::123456789012:role/CodeDeployRole doesn't have \
                 permission to perform the following operation: autoscaling:PutLifecycleHook",
            ),
            (
                "the hook removal, a role under a path in another partition",
                "arn:aws-cn:iam::111122223333:role/deploy/CodeDeployRole",
                "autoscaling:DeleteLifecycleHook",
                "The service role arn:aws-cn:iam::111122223333:role/deploy/CodeDeployRole doesn't \
                 have permission to perform the following operation: \
                 autoscaling:DeleteLifecycleHook",
            ),
        ];

        for (case, role_arn, action, expected) in cases {
            let answered = missing_permission_sentence(role_arn, action);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
