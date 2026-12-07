// SPDX-License-Identifier: CC0-1.0

//! The rollout a call STARTS, and whether that rollout is one of the service's own service
//! deployments.
//!
//! Two different things happen when a caller deploys a service, and they do not always happen
//! together:
//!
//! * the service scheduler starts a ROLLOUT — a `Deployment` of its own
//!   ([`ServiceRecord::deployment_id`]), which replaces the task set the rollout before it
//!   placed and is announced on the account's event bus as it starts
//!   ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::announce_started_rollout`]);
//! * Amazon ECS records a SERVICE DEPLOYMENT, the history entry
//!   `ListServiceDeployments` reports
//!   ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::start_service_deployment`]).
//!
//! A service deployment is what Amazon ECS records for a rollout that DEPLOYS a service
//! revision: "A service deployment happens when you release a software update for the service.
//! You route traffic from the running service revisions to the new service revison"
//! (`ListServiceDeployments`), and the revision is "a record of the workload configuration
//! Amazon ECS is attempting to deploy" captured "whenever you create or deploy a service"
//! (`ServiceRevision`). So a release — the first revision a create captures, or the new one an
//! update that changes the service definition captures — is always recorded as one.
//!
//! A FORCED redeployment releases nothing: `UpdateService$forceNewDeployment` is there to
//! "start a new deployment with no service definition changes. For example, you can update a
//! service's tasks to use a newer Docker image with the same image/tag combination
//! (`my_image:latest`) or to roll Fargate tasks onto a newer platform version" — what it
//! deploys is the service's TASKS, onto the configuration the service already runs. Where the
//! service WANTS no task, such a rollout has nothing to deploy, so Amazon ECS records no
//! service deployment for it and the service's history goes on reporting exactly the releases
//! it had; where the service wants tasks, the rollout replaces them and is recorded like any
//! other.

use super::*;

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Announce that `key`'s service has STARTED the rollout it now carries, without recording
    /// a service deployment for it.
    ///
    /// The rollout's first state is the first `ECS Deployment State Change` a client watching
    /// the bus receives ([`super::super::deployment_events`]), and it is announced for every
    /// rollout the scheduler starts — the releases
    /// ([`Self::start_service_deployment`], which announces its own) and the forced
    /// redeployments this is for. Called AFTER the service record carries the new deployment's
    /// id, so the transition names the rollout that was just started.
    ///
    /// Only the ECS scheduler's own rollout is announced: the other deployment controllers'
    /// tasks come from a task set ([`ServiceRecord::places_tasks`]), so no rollout of a
    /// service revision was started here.
    pub fn announce_started_rollout(
        &mut self,
        key: &(String, String),
        at: DateTime,
        now: SystemTime,
    ) {
        let Some(service) = self.services.get(key) else {
            return;
        };
        if !service.places_tasks() {
            return;
        }
        let service_arn = service.arn.clone();
        let deployment_id = service.deployment_id.clone();
        self.record_deployment_state_change(
            &service_arn,
            &deployment_id,
            ROLLOUT_IN_PROGRESS,
            &rollout_state_reason(&deployment_id, false),
            SystemTime::try_from(at).unwrap_or(now),
        );
    }
}
