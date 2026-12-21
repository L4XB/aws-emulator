// SPDX-License-Identifier: CC0-1.0

//! Which INSTANCES still hold a security group.
//!
//! "The security groups for the instance" (`Instance$SecurityGroups`) are the groups applied to
//! that instance's PRIMARY network interface — the one reading of an instance's groups this
//! store has ([`ComAmazonawsEc2Amazonec2State::instance_security_groups`]), which is what
//! `DescribeInstances`, the `instance.group-id` filter and the attribute read all answer from.
//! So the question "is this group still held by an instance" is asked of that same reading and
//! never of the list the instance's LAUNCH named: a group swapped off the interface is a group
//! the instance no longer holds.
//!
//! In a file of its own rather than inline in `super::resource_dependencies_and_conversion_tasks`
//! because both the dependency index a delete consults and any other reader of "who holds this
//! group" have to ask it exactly once and the same way. Everything it declares is re-exported by
//! `crate::state`.

use super::{ComAmazonawsEc2Amazonec2State, InstanceStateName};

impl ComAmazonawsEc2Amazonec2State {
    /// The instances that still hold the security group `group_id`, as their `InstanceId`s,
    /// lowest first.
    ///
    /// A TERMINATED instance holds nothing: the interface that carried its groups went with it,
    /// which is why terminating an instance frees the groups it was launched with — the same
    /// reading [`Self::instance_security_groups`] makes of such an instance.
    pub fn instances_with_security_group(&self, group_id: &str) -> Vec<String> {
        let mut found: Vec<String> = self
            .instances
            .values()
            .filter(|instance| instance.state != InstanceStateName::Terminated)
            .filter(|instance| {
                self.instance_security_groups(instance)
                    .iter()
                    .any(|held| held.group_id.as_deref() == Some(group_id))
            })
            .map(|instance| instance.instance_id.clone())
            .collect();
        found.sort();
        found
    }
}
