// SPDX-License-Identifier: CC0-1.0

//! Whether the capacity behind a job's queue can LAUNCH a machine the job's own requirements
//! need — and what a job no capacity can be launched for reports while it waits.
//!
//! # The rule
//!
//! A job is placed on compute capacity that can hold it: `JobStatus$RUNNABLE` is where "the job
//! is ready to be scheduled to a host", and WHICH hosts a managed Amazon EC2 compute environment
//! can put under it is what `ComputeResource$instanceTypes` states — "the instances types that
//! can be launched. You can specify instance families to launch any instance type within those
//! families (for example, `c5` or `p3`), or you can specify specific sizes within a family (such
//! as `c5.8xlarge`)". A job's own body can DEMAND a host: `ContainerProperties$instanceType` is
//! "the instance type to use for a multi-node parallel job. All node groups in a multi-node
//! parallel job must use the same instance type", and `NodeRangeProperty$instanceTypes` is "the
//! instance types of the underlying host infrastructure of a multi-node parallel job"
//! (`smithy_query(query="shape", shape="NodeRangeProperty,ContainerProperties")`).
//!
//! So a job demanding a host none of the compute environments behind its queue can launch can
//! never be scheduled to one: it is never placed, no capacity is launched for it, and it WAITS
//! in `RUNNABLE` — the documented troubleshooting path for a job that stays there — reporting
//! the misconfiguration its requirements are ([`JOB_RESOURCE_REQUIREMENT_REASON`], the reason a
//! queue's `jobStateTimeLimitActions` matches a stuck job on). The hold is lifted by whatever
//! makes the demand satisfiable — a compute environment that can launch the host, reached
//! through `UpdateComputeEnvironment` or `UpdateJobQueue` — so the reason is recomputed wherever
//! the placement is armed and never written by a read.
//!
//! A job demanding no host at all is held to nothing here, and neither is one whose queue offers
//! no capacity YET (an environment still `CREATING`, or one that is `DISABLED`): that job is
//! waiting for capacity rather than asking for a host nothing can launch, which is a different
//! state and carries no reason.

use super::*;

/// What AWS Batch reports on a job held in `RUNNABLE` because the compute environments behind
/// its queue cannot launch a host its resource requirements need.
///
/// The reason a job queue's `jobStateTimeLimitActions` names to act on such a job
/// (`JobStateTimeLimitAction$reason`, "the reason to log for the action being taken") is
/// `MISCONFIGURATION:JOB_RESOURCE_REQUIREMENT`, which is the classification this service writes
/// on the job itself, beside the sentence AWS states it with. It carries nothing of any one call:
/// the job, the queue and the type it asked for are the caller's and are reported in the members
/// that hold them.
pub const JOB_RESOURCE_REQUIREMENT_REASON: &str = "MISCONFIGURATION:JOB_RESOURCE_REQUIREMENT - \
     The job resource requirement (vCPU/memory/GPU) is higher than that can be met by the CE(s) \
     attached to the job queue.";

/// How many `nodeRangeProperties` entries a job's host demand is read over, and how many types
/// that demand may name between them.
///
/// This emulator's OWN bounds on caller-filled lists the model bounds nowhere: the demand is read
/// on every placement decision, so what one registration may make those decisions cost is capped
/// here. `NodeRangeProperty$instanceTypes` is "currently limited to one element", so a body
/// stating what the member is for reaches neither.
const MAX_DEMANDED_NODE_RANGES: usize = 64;
const MAX_DEMANDED_INSTANCE_TYPES: usize = 16;

impl ComputeEnvironment {
    /// Whether this environment is capacity the scheduler may place a job on at all: a `MANAGED`
    /// environment (the one whose capacity this service provisions and schedules onto) that is
    /// `ENABLED` and past its own creation.
    ///
    /// An `UNMANAGED` environment holds whatever instances the caller registered, a `DISABLED`
    /// one takes no job, and one still `CREATING` or `DELETING` offers nothing — so a queue with
    /// only those leaves its jobs waiting in `RUNNABLE`. The ONE reading of "this queue has
    /// capacity", so what the scheduler places a job on
    /// ([`ComAmazonawsBatchAwsbatchv20160810State::placement_environment`]) and what a held job
    /// is judged against ([`ComAmazonawsBatchAwsbatchv20160810State::job_resource_requirement_unmet`])
    /// cannot disagree.
    pub(super) fn offers_placement_capacity(&self) -> bool {
        self.ce_type == CE_TYPE_MANAGED
            && self.state == STATE_ENABLED
            && matches!(self.status.as_str(), STATUS_VALID | STATUS_UPDATING)
    }

    /// Whether this environment can launch a machine of the instance type `wanted`.
    ///
    /// Read off the same `instanceTypes` entries a launch of this environment's own capacity
    /// chooses a size from ([`super::candidate_instance_types`]), so an entry naming a size
    /// offers that size, an entry naming a family offers every size of it and an entry naming one
    /// of the documented bundles offers every size of the families it names — and a type that
    /// Amazon EC2's catalog does not publish is offered by nothing.
    ///
    /// An environment that states NO instance types constrains nothing a job's demand could fall
    /// outside, so it is not judged here: what such an environment launches is decided where the
    /// launch is composed, and a job is not held against a member its environment never stated.
    fn launches_instance_type(&self, wanted: &str) -> bool {
        let Some(resources) = self.compute_resources.as_ref() else {
            return true;
        };
        let stated: Vec<String> = resources
            .instance_types
            .iter()
            .flatten()
            .filter(|entry| !entry.trim().is_empty())
            .cloned()
            .collect();
        if stated.is_empty() {
            return true;
        }
        super::candidate_instance_types(&stated)
            .iter()
            .any(|offered| {
                offered.eq_ignore_ascii_case(wanted)
                    || offered
                        .split_once('.')
                        .is_some_and(|(family, _)| family.eq_ignore_ascii_case(wanted))
            })
    }
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The host instance types the job `id` DEMANDS, each named once, in the order its body
    /// states them — and the empty list for a job that demands no particular host.
    ///
    /// Both members a body can demand one with are read, wherever the body carries them: the
    /// container's own `instanceType` — the definition's own container and the one each node
    /// range declares — and the `instanceTypes` of every node range, since "all node groups in a
    /// multi-node parallel job must use the same instance type" and each range names the hosts
    /// the nodes it covers run on. Bounded by [`MAX_DEMANDED_NODE_RANGES`] and
    /// [`MAX_DEMANDED_INSTANCE_TYPES`].
    pub(super) fn job_demanded_instance_types(&self, id: &str) -> Vec<String> {
        let Some(job) = self.jobs.get(id) else {
            return Vec::new();
        };
        let container = job
            .container
            .as_ref()
            .and_then(|container| container.instance_type.as_deref())
            .into_iter();
        let ranges = job
            .node_properties
            .iter()
            .flat_map(|properties| properties.node_range_properties.iter())
            .take(MAX_DEMANDED_NODE_RANGES);
        let node_containers = ranges
            .clone()
            .filter_map(|range| range.container.as_ref())
            .filter_map(|container| container.instance_type.as_deref());
        let node_types = ranges
            .flat_map(|range| range.instance_types.iter().flatten())
            .map(String::as_str);
        let mut demanded: Vec<String> = Vec::new();
        for stated in container.chain(node_containers).chain(node_types) {
            let stated = stated.trim();
            if stated.is_empty() || demanded.iter().any(|held| held == stated) {
                continue;
            }
            if demanded.len() >= MAX_DEMANDED_INSTANCE_TYPES {
                break;
            }
            demanded.push(stated.to_string());
        }
        demanded
    }

    /// Whether `environment` can launch every host the job `id` demands.
    ///
    /// Only an environment whose capacity is machines this service launches is judged: Fargate
    /// capacity is no instance of this account's ([`ComputeEnvironment::provisions_instances`]),
    /// so an environment that launches none states no `instanceTypes` a demand could fall
    /// outside. Every type the body demands has to be launchable, because each of them is the
    /// host of nodes the job runs on.
    pub(super) fn environment_launches_for_job(
        &self,
        environment: &ComputeEnvironment,
        demanded: &[String],
    ) -> bool {
        if demanded.is_empty() || !environment.provisions_instances() {
            return true;
        }
        demanded
            .iter()
            .all(|wanted| environment.launches_instance_type(wanted))
    }

    /// Whether the job `id` is asking for a host NONE of the capacity behind its queue can
    /// launch: the queue offers capacity ([`ComputeEnvironment::offers_placement_capacity`]) and
    /// no environment of it can launch what the job's body demands.
    ///
    /// `false` for a job demanding nothing, for one whose queue offers no capacity at all (it is
    /// waiting for capacity, not asking for an impossible host) and for an array PARENT, which
    /// runs no container of its own.
    pub(super) fn job_resource_requirement_unmet(&self, id: &str) -> bool {
        let Some(job) = self.jobs.get(id) else {
            return false;
        };
        if job.array_size.is_some() {
            return false;
        }
        let demanded = self.job_demanded_instance_types(id);
        if demanded.is_empty() {
            return false;
        }
        let Some(queue) = self.job_queue(&job.job_queue_arn) else {
            return false;
        };
        let mut offered = false;
        for entry in &queue.compute_environment_order {
            let Some(environment) = self.compute_environment(&entry.compute_environment) else {
                continue;
            };
            if !environment.offers_placement_capacity() {
                continue;
            }
            offered = true;
            if self.environment_launches_for_job(environment, &demanded) {
                return false;
            }
        }
        offered
    }

    /// Record, on the job `id` waiting in `RUNNABLE`, whether the capacity behind its queue can
    /// launch the host it demands ([`Self::job_resource_requirement_unmet`]).
    ///
    /// Called wherever a job's placement is armed — the instant it enters `RUNNABLE`, and the
    /// instant capacity is published to the jobs resting there — so what the job reports follows
    /// the capacity that exists at that instant and is never decided by a read. The reason is
    /// WITHDRAWN the same way: an environment that can launch the host clears it, leaving the job
    /// reporting nothing while it waits for the scheduler. Nothing else the job may be reporting
    /// is touched, and a job past `RUNNABLE` is left exactly as it is.
    pub(super) fn record_resource_requirement_hold(&mut self, id: &str) {
        let unmet = self.job_resource_requirement_unmet(id);
        let Some(job) = self.jobs.get_mut(id) else {
            return;
        };
        if job.status != JOB_RUNNABLE {
            return;
        }
        if unmet {
            job.status_reason = Some(JOB_RESOURCE_REQUIREMENT_REASON.to_string());
        } else if job.status_reason.as_deref() == Some(JOB_RESOURCE_REQUIREMENT_REASON) {
            job.status_reason = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A MANAGED, ENABLED, VALID Amazon EC2 environment offering `instance_types`.
    fn environment(instance_types: &[&str]) -> ComputeEnvironment {
        ComputeEnvironment {
            name: "ce".to_string(),
            arn: "arn:aws:batch:us-east-1:000000000000:compute-environment/ce".to_string(),
            ce_type: CE_TYPE_MANAGED.to_string(),
            state: STATE_ENABLED.to_string(),
            status: STATUS_VALID.to_string(),
            status_reason: None,
            status_due_at: None,
            capacity_ready_at: None,
            capacity_release_due_at: None,
            uuid: "ce-uuid".to_string(),
            ecs_cluster_name: None,
            ecs_cluster_arn: None,
            unmanagedv_cpus: None,
            compute_resources: Some(ComputeResource {
                r#type: "EC2".to_string(),
                instance_types: Some(
                    instance_types
                        .iter()
                        .map(|entry| (*entry).to_string())
                        .collect(),
                ),
                ..ComputeResource::default()
            }),
            update_policy: None,
            service_role: None,
            eks_configuration: None,
            eks_authentication_mode: None,
            eks_access_entry_status: None,
            ecs_settings: None,
            context: None,
            tags: None,
            managed_instances: Vec::new(),
            managed_instances_requested: 0,
            refused_instance_launches: 0,
        }
    }

    /// RULE: an environment can launch the type a job demands when its own `instanceTypes`
    /// offer it — a size as itself, a family as every size of it, a bundle as every size of the
    /// families it names — and cannot when they offer none of it.
    ///
    /// The rows differ along the form the environment states its types in (a size, a family, the
    /// two documented bundles, several entries, none at all) and along the type demanded,
    /// including types no entry of the environment covers.
    #[test]
    fn an_environment_launches_only_the_types_its_own_entries_offer() {
        // (case, the environment's instanceTypes, the demanded type, whether it can be launched)
        let rows: &[(&str, &[&str], &str, bool)] = &[
            ("the size it states", &["c6i.large"], "c6i.large", true),
            (
                "another size of the family it states",
                &["c6i.large"],
                "c6i.xlarge",
                false,
            ),
            ("a size of the family", &["c6i"], "c6i.large", true),
            ("a size outside the family", &["c6i"], "m5.large", false),
            // `optimal` is "semantically equivalent to `default_x86_64`", which chooses "from
            // the m6i, c6i, r6i, and c7i instance families" (`ComputeResource$instanceTypes`).
            ("a size the x86 bundle covers", &["optimal"], "c6i.large", true),
            (
                "a size outside the x86 bundle",
                &["optimal"],
                "c6g.large",
                false,
            ),
            (
                "a size the ARM bundle covers",
                &["default_arm64"],
                "c6g.large",
                true,
            ),
            (
                "one of several entries",
                &["m5.large", "c6i"],
                "c6i.2xlarge",
                true,
            ),
            (
                "a type no entry covers",
                &["m5.large", "c6i"],
                "r6i.large",
                false,
            ),
            // A type Amazon EC2's catalog does not publish is offered by nothing, whichever
            // family an entry names.
            ("a type no catalog publishes", &["c6i"], "c6i.nosuchsize", false),
            // An environment stating no types at all constrains nothing.
            ("an environment stating none", &[], "c6i.large", true),
            ("the family itself, of a family entry", &["c6i"], "c6i", true),
        ];

        for (case, stated, wanted, launchable) in rows {
            let environment = environment(stated);
            let answered = environment.launches_instance_type(wanted);
            assert_eq!(
                answered, *launchable,
                "case {case}: expected {launchable} for {wanted} against {stated:?}, got \
                 {answered}"
            );
        }
    }
}
