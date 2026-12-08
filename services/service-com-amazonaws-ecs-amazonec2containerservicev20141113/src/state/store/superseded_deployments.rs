// SPDX-License-Identifier: CC0-1.0

//! When a deployment a newer one SUPERSEDED stops being one of the service's.
//!
//! `Deployment$status` says which of a service's deployments are reported and for how long:
//! `PRIMARY` is "the most recent deployment of a service", `ACTIVE` "a service deployment that
//! still has running tasks, but are in the process of being replaced with a new `PRIMARY`
//! deployment", and `INACTIVE` "a deployment that has been completely replaced". So a
//! deployment the service reports as replaced is one it holds while that replacement is under
//! way, and the replacement is DONE — for THAT deployment — the instant it holds no task of
//! its own: the tasks that were being replaced are gone.
//!
//! Nothing about the rollout that replaced it is part of that question. A rollout that cannot
//! place a task at all — nowhere to put it, or a capacity-provider strategy with no capacity
//! behind it — never puts the task set the service wants in place and never reaches a terminal
//! rollout state, and the deployment it superseded has still been completely replaced. Waiting
//! for the replacing rollout would leave such a service reporting a completely-replaced
//! deployment, and the revision that deployment rolled out, as one of its current ones for
//! ever.
//!
//! The retirement is the CLOCK's, not the call's: the recorded responses of the real service
//! have the call that supersedes a deployment answer with that deployment beside the rollout
//! replacing it — a deployment holding no task included, which is what a service that wanted no
//! task when it was redeployed reports, with both entries' requested counts at zero — and the
//! next read of the same service report the new rollout alone. So the entry is reported by the
//! response of the call that made it and retired a span later, rather than never being reported
//! at all.
//!
//! The two steps the clock takes over such an entry live here: the pass that first finds its
//! tasks gone stamps the instant it falls due ([`SupersededDeployment::replaced_due_at`], one
//! [`SupersededDeployment::reporting_span`] out), and the pass that finds that instant past
//! drops it. Both are stored and compared, never slept on, so the transition happens on the
//! clock whether or not anybody calls.

use super::*;

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The ids of `service`'s superseded deployments that have just been COMPLETELY REPLACED:
    /// they hold no task of their own and have not been given their due instant yet.
    ///
    /// The tasks each one holds are counted off the task map
    /// ([`Self::deployment_tally`] counts the tasks it placed that have not stopped), so this
    /// cannot drift from the tasks that exist.
    pub(super) fn completely_replaced_deployments(&self, service: &ServiceRecord) -> Vec<String> {
        service
            .superseded_deployments
            .iter()
            .filter(|superseded| {
                let tally = self.deployment_tally(&service.cluster_name, &superseded.id);
                superseded.replaced_due_at.is_none() && tally.running == 0 && tally.pending == 0
            })
            .map(|superseded| superseded.id.clone())
            .collect()
    }

    /// The ids of `service`'s superseded deployments whose due instant has passed, and which
    /// the service therefore stops reporting at all.
    pub(super) fn replaced_deployments_due(
        &self,
        service: &ServiceRecord,
        now: SystemTime,
    ) -> Vec<String> {
        service
            .superseded_deployments
            .iter()
            .filter(|superseded| superseded.replaced_due_at.is_some_and(|due| due <= now))
            .map(|superseded| superseded.id.clone())
            .collect()
    }
}
