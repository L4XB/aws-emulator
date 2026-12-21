// SPDX-License-Identifier: CC0-1.0

//! The MANAGED LAUNCH HOOK CodeDeploy keeps on each Auto Scaling group a
//! deployment group deploys to: the one place that hook is named, installed and
//! removed.
//!
//! # The rule this module implements
//!
//! A deployment group that names Auto Scaling groups deploys to the instances
//! those groups LAUNCH, and an instance that joins such a group has to receive the
//! group's current revision before it serves traffic. CodeDeploy arranges that by
//! installing a lifecycle hook of its own on the Auto Scaling group — the "launch
//! hook that CodeDeploy installed into the Auto Scaling group", which a read of the
//! deployment group reports back under `AutoScalingGroup$hook`
//! (`smithy_query(query="shape",shape="AutoScalingGroup")`) — so the Auto Scaling
//! group HOLDS a hook once a deployment group is wired to it, and holds none again
//! once it is not.
//!
//! The hook is a resource of Amazon EC2 Auto Scaling, so it is written where it
//! LIVES: that service's own group record ([`super::auto_scaling_groups`]), through
//! that service's own upsert, so `DescribeLifecycleHooks` reports the very hook
//! CodeDeploy installed and the group's own delete takes it with the group. Nothing
//! here holds a second copy of the hook; the deployment group keeps only the NAME
//! it installed per Auto Scaling group
//! ([`super::DeploymentGroup::auto_scaling_launch_hooks`]), which is what a read of
//! the deployment group reports and what the call that unwires the group removes.
//!
//! The hook is installed AS the deployment group's service role, so a role that may
//! not install it is refused the call that would
//! ([`super::auto_scaling_hook_permissions`]) and nothing here runs.
//!
//! The hook notifies CodeDeploy through a queue of CODEDEPLOY's own
//! ([`LAUNCH_HOOK_NOTIFICATION_QUEUE`]) rather than through anything of the calling
//! account: that target is a reference the hook carries so a reader of the Auto
//! Scaling group sees the hook as CodeDeploy configures it, and nothing here claims
//! the account holds such a queue or writes one into another service's store.
//!
//! Like every other reach into another service's store, this is done with THIS
//! service's store unlocked: the hooks are minted inside the write that stores the
//! deployment group and installed once that write has landed.

use std::collections::BTreeMap;

use ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::{
    LifecycleHookPut, TRANSITION_LAUNCHING,
};

use super::auto_scaling_groups::auto_scaling_state;

/// The fixed part of the name CodeDeploy gives its managed launch hook, which is
/// what tells a reader of an Auto Scaling group's hooks that CodeDeploy installed
/// this one rather than the account itself.
pub const LAUNCH_HOOK_NAME_PREFIX: &str = "CodeDeploy-managed-automatic-launch-deployment-hook";

/// How long the managed hook holds a launching instance for, in the seconds
/// `HeartbeatTimeout` counts: the window CodeDeploy gives itself to deploy the
/// group's current revision to an instance that has just joined, which is ten
/// minutes.
pub const LAUNCH_HOOK_HEARTBEAT_TIMEOUT: i32 = 600;

/// The queue CodeDeploy has the managed hook notify it through, as the resource
/// part of its ARN: the hook tells CodeDeploy an instance is waiting by putting a
/// message on a queue of CodeDeploy's own, in the Region the deployment group runs
/// in.
pub const LAUNCH_HOOK_NOTIFICATION_QUEUE: &str = "codedeploy-lifecycle-hook-notifications";

/// The result the managed hook defaults to when nothing completes the wait it
/// holds a launching instance at: the instance is ABANDONed rather than put into
/// service, because an instance that never received the revision is not one the
/// group may serve from. That is also Amazon EC2 Auto Scaling's own default for a
/// hook that states none
/// (`::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::DEFAULT_LIFECYCLE_ACTION_RESULT`).
pub const LAUNCH_HOOK_DEFAULT_RESULT: &str =
    ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::DEFAULT_LIFECYCLE_ACTION_RESULT;

/// The name of the managed launch hook for the deployment group `deployment_group_name`,
/// made unique by `unique`.
///
/// Three parts: [`LAUNCH_HOOK_NAME_PREFIX`], the deployment group the hook belongs
/// to and a unique suffix, so two deployment groups wired to one Auto Scaling group
/// carry one hook each and a group wired again gets a new hook rather than
/// overwriting the one that is there.
#[must_use]
pub fn launch_hook_name(deployment_group_name: &str, unique: &str) -> String {
    format!(
        "{LAUNCH_HOOK_NAME_PREFIX}-{}-{unique}",
        without_separators(deployment_group_name)
    )
}

/// `name` with every separator dropped, keeping its letters and digits in order.
///
/// `DeploymentGroupName` admits the punctuation `+=,.@_-`
/// (`smithy_query(query="shape",shape="DeploymentGroupName")`), while the hook's
/// name states the group as ONE segment between two `-`-joined parts, so the
/// group's own separators are left out of it.
fn without_separators(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// The Auto Scaling groups of `named` the account HOLDS, in the order the request
/// stated them and each once: the groups a managed hook can be installed on at all.
///
/// Read through the one resolution of a request's `autoScalingGroups` against the
/// service that owns them ([`super::auto_scaling_groups::held_groups`]), so a name
/// no group answers to takes no hook — there is no group to install one on, and
/// that name is refused for itself.
///
/// Call it with no store of this service locked.
pub fn hookable_groups<Eng: Send + Sync + 'static>(engine: &Eng, named: &[String]) -> Vec<String> {
    super::auto_scaling_groups::held_groups(engine, named)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// One managed launch hook per Auto Scaling group of `named`, keyed by that group's
/// name: the names this write INSTALLS, minted before anything is stored.
///
/// `named` are the groups a hook can be installed on ([`hookable_groups`]).
/// `counter` is the store's own id counter ([`super::mint_uuid_from`]), so each
/// hook's unique part is minted exactly as every other id of this service is, and a
/// name stated twice costs one hook.
pub fn minted_launch_hooks(
    counter: &mut u64,
    deployment_group_name: &str,
    named: &[String],
) -> BTreeMap<String, String> {
    let mut hooks: BTreeMap<String, String> = BTreeMap::new();
    for name in named {
        let name = name.trim();
        if name.is_empty() || hooks.contains_key(name) {
            continue;
        }
        let unique = super::mint_uuid_from(counter, "auto-scaling-launch-hook");
        hooks.insert(
            name.to_string(),
            launch_hook_name(deployment_group_name, &unique),
        );
    }
    hooks
}

/// Install each hook of `hooks` on the Auto Scaling group it is keyed by, in that
/// service's own store.
///
/// `region` is the Region the deployment group runs in, which is where the queue the
/// hook notifies lives, and `role_arn` the group's service role, the role the hook
/// publishes to that queue under — the pair Amazon EC2 Auto Scaling requires a hook
/// with a notification target to carry
/// (`smithy_query(query="doc",shape="PutLifecycleHookType",member="RoleARN")`).
///
/// A group the account no longer holds takes no hook: the hook lives on the group,
/// so there is nothing to install it on. An engine carrying no Auto Scaling store
/// installs nothing.
///
/// Call it with no store of this service locked: it takes the Auto Scaling store's
/// lock.
pub fn install_launch_hooks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    role_arn: &str,
    hooks: &BTreeMap<String, String>,
) {
    if hooks.is_empty() {
        return;
    }
    let Some(held) = auto_scaling_state(engine) else {
        return;
    };
    let put = LifecycleHookPut {
        lifecycle_transition: Some(TRANSITION_LAUNCHING.to_string()),
        notification_target_arn: Some(notification_target_arn(region)),
        role_arn: Some(role_arn.to_string()),
        notification_metadata: None,
        heartbeat_timeout: Some(LAUNCH_HOOK_HEARTBEAT_TIMEOUT),
        default_result: Some(LAUNCH_HOOK_DEFAULT_RESULT.to_string()),
    };
    let mut groups = held.lock();
    for (group_name, hook_name) in hooks {
        let Some(group) = groups.groups.get_mut(group_name) else {
            continue;
        };
        if let Err(refusal) = group.put_lifecycle_hook(hook_name, &put) {
            // At `warn` because the deployment group is wired to a group whose hook
            // could not be installed, which is what `hooksNotCleanedUp` reports the
            // other way round.
            ::tracing::warn!(
                group = group_name,
                hook = hook_name,
                ?refusal,
                "the managed launch hook could not be installed on an Auto Scaling group"
            );
        }
    }
}

/// Remove each hook of `hooks` from the Auto Scaling group it is keyed by.
///
/// A group the account no longer holds carries no hook of this deployment group
/// either — the group's own delete took its hooks with it — and neither does one
/// something already removed the hook from, so both are nothing to do. Called when
/// a deployment group stops deploying to an Auto Scaling group: the group's delete,
/// and an update that re-wires it.
///
/// Call it with no store of this service locked.
pub fn remove_launch_hooks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    hooks: &BTreeMap<String, String>,
) {
    if hooks.is_empty() {
        return;
    }
    let Some(held) = auto_scaling_state(engine) else {
        return;
    };
    let mut groups = held.lock();
    for (group_name, hook_name) in hooks {
        if let Some(group) = groups.groups.get_mut(group_name) {
            group.delete_lifecycle_hook(hook_name);
        }
    }
}

/// The ARN of the queue the managed hook notifies CodeDeploy through
/// ([`LAUNCH_HOOK_NOTIFICATION_QUEUE`]), in `region`: the Amazon SQS form
/// `arn:<partition>:sqs:<region>:<account>:<queue-name>`, with the account segment
/// from the engine rather than a literal.
fn notification_target_arn(region: &str) -> String {
    ::engine::emulator_arn("sqs", region, LAUNCH_HOOK_NOTIFICATION_QUEUE)
}

#[cfg(test)]
mod tests {
    //! How the hook is NAMED and which groups one write mints a hook for. That the
    //! hook is installed on the Auto Scaling group, and removed again, is asserted
    //! end to end against that service's own records in
    //! `tests/all/auto_scaling_managed_launch_hook.rs`.

    use super::*;

    #[test]
    fn the_hook_name_states_the_prefix_the_group_without_separators_and_the_unique_part() {
        // Rows differ along the separators the deployment group's name carries;
        // `DeploymentGroupName` admits `+=,.@_-`
        // (`smithy_query(query="shape",shape="DeploymentGroupName")`).
        let cases: &[(&str, &str, &str)] = &[
            ("a name of letters alone", "web", "web"),
            ("a hyphenated name", "web-fleet", "webfleet"),
            ("an underscored name", "web_fleet", "webfleet"),
            ("a name of every admitted separator", "a+b=c,d.e@f_g-h", "abcdefgh"),
            ("a name carrying digits", "web-2", "web2"),
        ];

        for (case, group, compacted) in cases {
            let name = launch_hook_name(group, "0f1e2d3c");
            let expected = format!("{LAUNCH_HOOK_NAME_PREFIX}-{compacted}-0f1e2d3c");
            assert_eq!(
                name, expected,
                "case {case:?}: expected {expected:?}, got {name:?}"
            );
        }
    }

    #[test]
    fn one_hook_is_minted_per_distinct_group_named() {
        let mut counter = 0;
        let named = vec![
            "asg-web".to_string(),
            " asg-api ".to_string(),
            "asg-web".to_string(),
            "  ".to_string(),
        ];
        let hooks = minted_launch_hooks(&mut counter, "web-fleet", &named);
        let keys: Vec<&str> = hooks.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec!["asg-api", "asg-web"],
            "case \"a repeated name, a padded one and a blank one\": expected one hook per \
             distinct group, got {hooks:?}"
        );
        let unique: ::std::collections::HashSet<&String> = hooks.values().collect();
        assert_eq!(
            unique.len(),
            hooks.len(),
            "case \"two groups\": expected a hook name of its own per group, got {hooks:?}"
        );
        for (group, hook) in &hooks {
            assert!(
                hook.starts_with(&format!("{LAUNCH_HOOK_NAME_PREFIX}-webfleet-")),
                "case {group:?}: expected the managed hook name, got {hook:?}"
            );
        }
    }
}
