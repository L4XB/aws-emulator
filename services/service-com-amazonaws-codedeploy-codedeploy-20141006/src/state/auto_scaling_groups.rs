// SPDX-License-Identifier: CC0-1.0

//! The AUTO SCALING GROUPS a deployment group deploys to, resolved against the
//! service that owns them.
//!
//! `autoScalingGroups` is "a list of associated Amazon EC2 Auto Scaling groups"
//! (`smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="autoScalingGroups")`),
//! so whether a group may name one at all is a question about a resource of ANOTHER
//! service: the group belongs to Amazon EC2 Auto Scaling, and that service is the
//! one answer to "does this name an Auto Scaling group of the account". CodeDeploy
//! deploys to the instances such a group holds and installs its lifecycle hooks on
//! them, so a name no group answers to names no fleet: the call is refused with the
//! modelled `InvalidAutoScalingGroupException` (HTTP 400,
//! [`missing_groups_message`]) before anything is stored, and no stored deployment
//! group points at nothing.
//!
//! The groups are read from the store the Auto Scaling service's OWN handlers write
//! ([`auto_scaling_state`]), through the SAME shared engine this service's store
//! lives in — the very records `CreateAutoScalingGroup` wrote — so a group created a
//! moment ago resolves at once, one that has been deleted stops resolving at once,
//! and nothing is cached or copied. That store is this emulator's authority on which
//! groups the account has, exactly as the IAM store is its authority on the role a
//! group runs as ([`super::service_role`]).
//!
//! Like [`super::s3_revision`], the question is asked with THIS store unlocked while
//! the other service's is locked: the two are never held at once.

/// The Auto Scaling store a deployment group resolves its `autoScalingGroups`
/// against: that service's OWN state struct, reached through the shared engine.
pub type AutoScalingState =
    ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::ComAmazonawsAutoscalingAutoscaling20110101State;

/// The Auto Scaling store in the SAME shared engine, which is where the account's
/// groups live.
///
/// That service's OWN accessor, called rather than copied. `None` has the same
/// meaning as for [`crate::state::service_state`]: the engine carries no such store
/// at all, and a question nothing can answer refuses nothing.
pub fn auto_scaling_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<AutoScalingState>> {
    ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::service_state(engine)
}

/// How many DISTINCT names one call resolves.
///
/// `AutoScalingGroupNameList` carries no modelled length
/// (`smithy_query(query="shape",shape="AutoScalingGroupNameList")`), so without this
/// the work one call costs would be bounded only by how large a body the caller
/// sends. It is THIS EMULATOR's own bound on that work, not an AWS quota, and it is
/// far above the handful of Auto Scaling groups a deployment group is wired with.
pub const MAX_AUTO_SCALING_GROUPS_RESOLVED: usize = 10;

/// `None` when every name in `named` answers to a group the account holds;
/// otherwise the `InvalidAutoScalingGroupException` message that refuses the call.
///
/// The names are resolved in ONE read of the owner's store and reported in the order
/// the request sent them, each once, so a caller reading the sentence sees the names
/// it has to fix in the positions it sent them in. A request naming no group at all
/// is no question.
///
/// Call it with the handler's `&*self.engine` and no store of this service locked:
/// it takes the Auto Scaling store's lock, and the two are never held at once.
pub fn missing_groups_message<Eng: Send + Sync + 'static>(
    engine: &Eng,
    named: &[String],
) -> Option<String> {
    let asked = distinct_names(named);
    if asked.is_empty() {
        return None;
    }
    let held = auto_scaling_state(engine)?;
    let missing: Vec<&str> = {
        let groups = held.lock();
        asked
            .into_iter()
            .filter(|name| !groups.groups.contains_key(*name))
            .collect()
    };
    (!missing.is_empty()).then(|| missing_groups_sentence(&missing))
}

/// The groups of `named` the account HOLDS, as `(name, ARN)` pairs, in the order the
/// request stated them and each once.
///
/// THE ONE resolution of a request's `autoScalingGroups` against the service that owns
/// them for a caller that needs the groups themselves rather than the refusal: the
/// permission question asked about the managed hook
/// ([`super::auto_scaling_hook_permissions`]) names those groups as the resources it
/// acts on, and the installation of that hook ([`super::managed_launch_hook`]) writes
/// to exactly the groups the account holds. A name no group answers to resolves to
/// nothing here and is refused for itself by [`missing_groups_message`].
///
/// Call it with the handler's `&*self.engine` and no store of this service locked: it
/// takes the Auto Scaling store's lock, and the two are never held at once.
pub fn held_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    named: &[String],
) -> Vec<(String, String)> {
    let asked = distinct_names(named);
    if asked.is_empty() {
        return Vec::new();
    }
    let Some(held) = auto_scaling_state(engine) else {
        return Vec::new();
    };
    let groups = held.lock();
    asked
        .into_iter()
        .filter_map(|name| {
            groups
                .groups
                .get(name)
                .map(|group| (name.to_string(), group.arn.clone()))
        })
        .collect()
}

/// The sentence a call naming groups the account does not hold is refused with.
///
/// The variable part is the NAMES themselves — what the caller has to fix — and
/// nothing else of the request stands in it.
fn missing_groups_sentence(missing: &[&str]) -> String {
    format!("AutoScaling Groups do not exist: {}", missing.join(", "))
}

/// The names one call resolves: the ones the request states, in order, without
/// repeats, each naming something, at most [`MAX_AUTO_SCALING_GROUPS_RESOLVED`] of
/// them.
fn distinct_names(named: &[String]) -> Vec<&str> {
    let mut asked: Vec<&str> = Vec::new();
    for name in named {
        let name = name.trim();
        if name.is_empty() || asked.contains(&name) {
            continue;
        }
        asked.push(name);
        if asked.len() == MAX_AUTO_SCALING_GROUPS_RESOLVED {
            // At `warn` because past this bound a name is not resolved at all, so a
            // group may be stored naming a fleet nothing was asked about.
            ::tracing::warn!(
                named = named.len(),
                resolved = MAX_AUTO_SCALING_GROUPS_RESOLVED,
                "a deployment group names more Auto Scaling groups than one call resolves, so the \
                 rest are not read"
            );
            break;
        }
    }
    asked
}

#[cfg(test)]
mod tests {
    //! Which names one read asks about, and how the refusal is worded. Which groups
    //! the account holds is asserted end to end, against the Auto Scaling service's
    //! own records, in `tests/all/auto_scaling_group_resolution.rs`.

    use super::*;

    #[test]
    fn the_names_resolved_are_the_distinct_stated_ones_in_order() {
        let many: Vec<String> = (0..MAX_AUTO_SCALING_GROUPS_RESOLVED + 5)
            .map(|index| format!("asg-{index}"))
            .collect();
        let rows: Vec<(&str, Vec<String>, Vec<&str>)> = vec![
            ("no name at all", vec![], vec![]),
            ("one name", vec!["asg-web".to_string()], vec!["asg-web"]),
            (
                "the same name twice",
                vec!["asg-web".to_string(), "asg-web".to_string()],
                vec!["asg-web"],
            ),
            (
                "two names, in the order stated",
                vec!["asg-web".to_string(), "asg-api".to_string()],
                vec!["asg-web", "asg-api"],
            ),
            (
                "a name written with surrounding space",
                vec![" asg-web ".to_string()],
                vec!["asg-web"],
            ),
            ("a blank name", vec!["  ".to_string()], vec![]),
            ("an empty name", vec![String::new()], vec![]),
        ];

        for (case, named, expected) in rows {
            let resolved = distinct_names(&named);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
        let bounded = distinct_names(&many);
        assert_eq!(
            bounded.len(),
            MAX_AUTO_SCALING_GROUPS_RESOLVED,
            "case \"more names than one call resolves\": expected the bound \
             {MAX_AUTO_SCALING_GROUPS_RESOLVED}, got {}",
            bounded.len()
        );
    }

    #[test]
    fn the_sentence_names_every_group_the_account_does_not_hold() {
        // Rows differ along HOW MANY names are missing and along the form of the
        // name (`AutoScalingGroupName` is a bare string,
        // `smithy_query(query="shape",shape="AutoScalingGroupName")`).
        let cases: &[(&str, &[&str], &str)] = &[
            (
                "one missing group",
                &["asg-web"],
                "AutoScaling Groups do not exist: asg-web",
            ),
            (
                "two missing groups, in the order they were sent",
                &["asg-web", "asg-api"],
                "AutoScaling Groups do not exist: asg-web, asg-api",
            ),
            (
                "a name of punctuation",
                &["asg/with-slash"],
                "AutoScaling Groups do not exist: asg/with-slash",
            ),
        ];

        for (case, missing, expected) in cases {
            let answered = missing_groups_sentence(missing);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
