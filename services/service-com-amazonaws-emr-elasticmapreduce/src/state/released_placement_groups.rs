// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 PLACEMENT GROUPS a cluster gives back when it shuts down.
//!
//! One concern of this service's state, and the other half of the mirror beside
//! [`super::released_instances`]: Amazon EMR created these groups for the cluster
//! ([`super::LaunchPlacement::placement_group_name_for`]), so nothing of the cluster is left
//! behind in Amazon EC2 once it is gone.
//!
//! A group is only deletable once it holds no member: "you must terminate all instances in the
//! placement group before you can delete the placement group" (`DeletePlacementGroup`). The
//! cluster's instances are released as the shutdown BEGINS ([`super::released_instances`]) and
//! Amazon EC2 takes its own span to carry each termination out, so the delete this service owes
//! cannot be made in that same call: it is OWED from the moment the cluster leaves its active
//! states and asked for again until Amazon EC2 takes it. That is what this module records —
//! which groups Amazon EC2 has already taken back, so a release still owed is recognised
//! against it, a group is deleted once, and a call Amazon EC2 refused is asked for again by the
//! next settling.
//!
//! The group is Amazon EC2's resource, so the release is made THERE, over the in-process
//! callback, with no guard of this store held.

use super::*;

impl ComAmazonawsEmrElasticmapreduceState {
    /// The placement groups this store's clusters still owe Amazon EC2, by name.
    ///
    /// A cluster owes them from the moment it is no longer ACTIVE — it "is shutting down"
    /// (`ClusterState`), and the groups it created are part of what it is shutting down — so
    /// the release is owed whoever moved the cluster there: a cluster the clock took down owes
    /// exactly what one a `TerminateJobFlows` took down owes.
    ///
    /// A group already taken back is not owed again, which is what makes the settling below
    /// idempotent; the names are the ones this service derives for the cluster's roles, so the
    /// set is bounded by the cluster map itself.
    fn placement_group_releases_due(&self) -> Vec<String> {
        let mut owed: Vec<String> = Vec::new();
        for cluster in self.clusters.values() {
            if cluster_state::ACTIVE.contains(&cluster.status.state.as_str()) {
                continue;
            }
            let placement = LaunchPlacement::of(cluster);
            for (role, _) in &placement.placement_groups {
                let group_name = placement.placement_group_name_for(role);
                if self.released_placement_groups.contains(&group_name) {
                    continue;
                }
                owed.push(group_name);
            }
        }
        owed.sort();
        owed.dedup();
        owed
    }

    /// Record that Amazon EC2 has taken `group_name` back, so it is not asked for again.
    ///
    /// The ONE place that mark is set, and it is read only by
    /// [`Self::placement_group_releases_due`] — so a group Amazon EC2 did NOT take is still
    /// owed and the next settling asks again.
    fn record_released_placement_group(&mut self, group_name: &str) {
        self.released_placement_groups
            .insert(group_name.to_string());
    }
}

/// Release in Amazon EC2 every placement group this store's clusters have made due.
///
/// Called with NO guard held: what is owed is read in one critical section and the Amazon EC2
/// calls are made with the guard released — a call into another service is never made while
/// this service's store is locked.
///
/// A delete Amazon EC2 refused — which is what it answers while the group still holds an
/// instance the termination has not finished with — leaves the release OWED: it is logged, the
/// group is not marked, and the next settling asks again, so a caller that waits for its
/// cluster to end finds the group gone rather than left behind for ever. The cluster's own
/// lifecycle is this service's to move either way and does not depend on the answer.
pub async fn settle_released_cluster_placement_groups<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let owed = state.lock().placement_group_releases_due();
    if owed.is_empty() {
        return;
    }
    let client = studio_network::ec2_client_over(callback, region);
    for group_name in owed {
        let answer = client
            .delete_placement_group()
            .group_name(&group_name)
            .send()
            .await;
        match answer {
            Ok(_) => state.lock().record_released_placement_group(&group_name),
            Err(error) => ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                group_name = %group_name,
                "Amazon EC2 did not delete this cluster's placement group, so the release \
                 stays owed"
            ),
        }
    }
}
