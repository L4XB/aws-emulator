// SPDX-License-Identifier: CC0-1.0

//! MULTI-NODE PARALLEL jobs: the NODES a placed job runs on, and the job they add up to.
//!
//! # The rule
//!
//! `RegisterJobDefinition$nodeProperties` describes "a multi-node parallel job" and
//! `NodeProperties$numNodes` is "the number of nodes that are associated with a multi-node
//! parallel job", each node's work being what the `nodeRangeProperties` entry covering its index
//! declares — `NodeRangeProperty$targetNodes` is "the range of nodes, using node index values"
//! and `NodeRangeProperty$container` "the container details for the node range". So such a job is
//! ONE job on its queue, and the work is done by its NODES: AWS Batch reports each of them as a
//! job of its own, carrying `JobDetail$nodeDetails` — "an object that represents the details of a
//! node that's associated with a multi-node parallel job", whose `nodeIndex` is "the node index
//! for the node" and `isMainNode` is "specifies whether the current node is the main node for a
//! multi-node parallel job" — and `ListJobs$multiNodeJobId` "lists all nodes that are associated
//! with the specified job". A node is addressed by the job's own id with its index after a `#`
//! ([`node_child_job_id`]), the form every job-addressing call takes for it.
//!
//! The nodes come into existence when the job is PLACED, not when it is submitted: `RUNNABLE` is
//! where "the job is ready to be scheduled to a host", so a job still waiting for one has no node
//! running anywhere and nothing is reported for one ([`ComAmazonawsBatchAwsbatchv20160810State::materialize_node_jobs`],
//! called from the placement). Each node then runs the program ITS range declares, exactly as a
//! single-container job runs its container's ([`super::container_run`]), and reports its own
//! attempt, task and exit.
//!
//! # What the job itself reports
//!
//! The job runs no container of its own, so its status is what its nodes add up to
//! ([`ComAmazonawsBatchAwsbatchv20160810State::advance_node_parents`]): `RUNNING` from the
//! instant the first of them started running — `JobDetail$startedAt` is "when the job
//! transitioned from the `STARTING` state to the `RUNNING` state" — and a terminal status when
//! every node has reached one, `SUCCEEDED` when they all succeeded and `FAILED` otherwise, at the
//! instant the last of them ended. Every instant is read off the NODES' own records, so what a
//! later caller reads does not depend on when the clock looked.

use super::*;

use super::node_job_properties::node_container_for;

/// The id of the node of `parent_id` at `index`: the job's own id, a `#` and the node index.
///
/// The form `ListJobs$multiNodeJobId` ("lists all nodes that are associated with the specified
/// job") pairs with, and the id a node is described under like any other job.
pub fn node_child_job_id(parent_id: &str, index: i32) -> String {
    format!("{parent_id}#{index}")
}

impl Job {
    /// Whether this job is a multi-node parallel job whose NODES do its work: one carrying
    /// `nodeProperties` that is not itself a node, and not an array parent (whose children are
    /// the multi-node jobs).
    pub(super) fn is_node_parent(&self) -> bool {
        self.node_properties.is_some() && self.node_index.is_none() && self.array_size.is_none()
    }

    /// Whether this job is one NODE of such a job.
    pub(super) fn is_node_child(&self) -> bool {
        self.node_index.is_some()
    }
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The nodes this store holds for the multi-node job `parent_id`, in node-index order.
    ///
    /// Reached through the ids the job's `numNodes` names ([`node_child_job_id`]) rather than by
    /// scanning the store, so the cost is the job's own node count and nothing else. Empty for
    /// every job that is not a multi-node job, and for one no node has been materialised for yet.
    ///
    /// The walk is capped at [`limits::MAX_JOB_NODES`] WHATEVER the stored definition names: the
    /// member is a caller-filled integer, and this reading is made on every clock pass and by
    /// `ListJobs`, so what one registration can make a later call cost is decided by that constant
    /// and never by the number it named. The registration of a body past the bound is refused
    /// where it arrives, so the cap is reached by nothing a caller can store.
    pub fn node_children(&self, parent_id: &str) -> Vec<&Job> {
        let count = self
            .jobs
            .get(parent_id)
            .filter(|parent| parent.is_node_parent())
            .and_then(|parent| parent.node_properties.as_ref())
            .map(|properties| properties.num_nodes)
            .unwrap_or_default()
            .min(i32::try_from(limits::MAX_JOB_NODES).unwrap_or(i32::MAX));
        (0..count)
            .filter_map(|index| self.jobs.get(&node_child_job_id(parent_id, index)))
            .collect()
    }

    /// Bring the NODES of the multi-node job `parent_id` into existence at `at`, each placed as
    /// its own task in the cluster `cluster` behind the environment that took the job, and answer
    /// whether they were.
    ///
    /// Called from the placement ([`Self::place_job`]): the nodes of a job that has not been
    /// scheduled to a host do not exist, so nothing here is written before the scheduler placed
    /// the job. Each node is stored in `STARTING` — where "the relevant container initiation
    /// operations are underway" — carrying the container ITS range declares, with this job's own
    /// parameters substituted into it ([`super::substituted_container`]), and its own attempt
    /// recorded against the task it was placed as ([`Self::record_placement`]); the program that
    /// container declares is then performed for it like any other placed job's
    /// ([`super::container_run`]).
    ///
    /// `false` when the store cannot hold the nodes (its own bound, [`limits::MAX_JOB_NODES`]) or
    /// the body names none, in which case nothing is written and the job stays where it was.
    pub(super) fn materialize_node_jobs(&mut self, parent_id: &str, cluster: &str, at: i64) -> bool {
        let Some(parent) = self
            .jobs
            .get(parent_id)
            .filter(|parent| parent.is_node_parent())
            .cloned()
        else {
            return false;
        };
        let Some(properties) = parent.node_properties.clone() else {
            return false;
        };
        let count = properties.num_nodes;
        if count <= 0 || count > i32::try_from(limits::MAX_JOB_NODES).unwrap_or(i32::MAX) {
            return false;
        }
        let wanted = usize::try_from(count).unwrap_or(usize::MAX);
        if self.make_room_for_jobs(wanted).is_err() {
            return false;
        }
        let region = arn_region(&parent.job_arn)
            .unwrap_or(DEFAULT_REGION)
            .to_string();
        for index in 0..count {
            let child_id = node_child_job_id(parent_id, index);
            let container = node_container_for(&properties, index)
                .map(|container| substituted_container(container, parent.parameters.as_ref()));
            let child = Job {
                job_id: child_id.clone(),
                job_arn: job_arn(&region, &child_id),
                status: JOB_STARTING.to_string(),
                status_reason: None,
                status_since: at,
                created_at: at,
                next_phase_due_at: Some(at.saturating_add(JOB_PHASE_MILLIS)),
                at_position_since: None,
                started_at: None,
                stopped_at: None,
                ended_at: None,
                attempts: Vec::new(),
                container_run: None,
                image_fetch: None,
                container,
                node_index: Some(index),
                node_parent_id: Some(parent_id.to_string()),
                // A node is not waiting on anything its job waited on: the job was placed, which
                // is what every one of those waits was for.
                depends_on: None,
                ..parent.clone()
            };
            if self.insert_job(child).is_err() {
                continue;
            }
            // Each node runs as its own task of the cluster behind the environment that took the
            // job — "the EC2 launch type runs your tasks on Amazon EC2 instances registered to
            // your cluster" — so each of them records the attempt of its own placement.
            let task_id = self.new_uuid().replace('-', "");
            let task_arn = ecs_task_arn(&region, cluster, &task_id);
            self.record_placement(&child_id, task_arn, &task_id, &region);
        }
        !self.node_children(parent_id).is_empty()
    }

    /// Materialise the status the nodes of every multi-node job imply, at `now`.
    ///
    /// The twin of [`Self::advance_array_parents`] for the other kind of job whose status is its
    /// children's: a multi-node job runs no container of its own, so what it reports is what its
    /// nodes add up to ([`Self::node_parent_status`]), and a status they have already decided but
    /// whose instant is still ahead of this pass is left to the clock to write at that instant.
    ///
    /// A terminal job carries no `statusReason` of its own: what ended it is its nodes' outcomes,
    /// which each of them reports. The one exception is a `CancelJob` it was given while it was
    /// waiting, which that call defers to exactly this point.
    pub(super) fn advance_node_parents(&mut self, now: i64) {
        let parents: Vec<String> = self
            .jobs
            .values()
            .filter(|job| job.is_node_parent() && !is_terminal_status(&job.status))
            .map(|job| job.job_id.clone())
            .collect();
        for id in parents {
            let Some((status, at)) = self.node_parent_status(&id) else {
                continue;
            };
            if at > now {
                self.set_job_due(&id, Some(at));
                continue;
            }
            // `startedAt` is the `STARTING` -> `RUNNING` transition, which for this job is the
            // instant its first node started running: recorded whichever status this pass writes,
            // so a job whose nodes started and ended between two passes still reports the run
            // window its nodes had.
            if let Some(started_at) = self.node_parent_started_at(&id) {
                if let Some(parent) = self.jobs.get_mut(&id) {
                    if parent.started_at.is_none() {
                        parent.started_at = Some(started_at);
                    }
                }
            }
            let cancelled = self
                .jobs
                .get(&id)
                .is_some_and(|parent| parent.cancel_requested.is_some());
            match (is_terminal_status(status), cancelled) {
                (true, true) => self.finish_cancelled(&id, at),
                (true, false) => self.finish_job(&id, status, None, at),
                (false, _) => {
                    if self.jobs.get(&id).is_some_and(|parent| parent.status != status) {
                        self.set_job_status(&id, status, at);
                        self.set_job_due(&id, None);
                    }
                }
            }
        }
    }

    /// The status the nodes of the multi-node job `id` imply, and the instant they implied it, or
    /// `None` for a job whose nodes this store holds none of — one that has not been placed.
    ///
    /// `RUNNING` from the instant the FIRST node started running, and the terminal pair from the
    /// instant the LAST node ended: `SUCCEEDED` when every node succeeded and `FAILED` when any
    /// of them did not.
    pub(super) fn node_parent_status(&self, id: &str) -> Option<(&'static str, i64)> {
        let children = self.node_children(id);
        if children.is_empty() {
            return None;
        }
        let mut ended_at = i64::MIN;
        let mut succeeded = true;
        let mut all_terminal = true;
        for child in children {
            if is_terminal_status(&child.status) {
                succeeded &= child.status == JOB_SUCCEEDED;
                ended_at = ended_at.max(child.ended_at.unwrap_or(child.status_since));
            } else {
                all_terminal = false;
            }
        }
        if all_terminal {
            return Some((
                if succeeded { JOB_SUCCEEDED } else { JOB_FAILED },
                ended_at,
            ));
        }
        self.node_parent_started_at(id).map(|at| (JOB_RUNNING, at))
    }

    /// The instant the first node of `id` started running, and `None` while none of them has.
    fn node_parent_started_at(&self, id: &str) -> Option<i64> {
        self.node_children(id)
            .into_iter()
            .filter_map(|child| child.started_at)
            .min()
    }

    /// Owe the multi-node JOB of the node `id` the look its nodes have just made due, so the
    /// clock itself writes the status they add up to.
    ///
    /// The twin of [`Self::owe_array_parent_a_look`], for the same reason: such a job runs no
    /// container and is not placed once its nodes exist, so nothing else ever puts its record on
    /// the due index. What is owed is read off the NODES' own records, so the instant the job then
    /// reports does not depend on when the clock looked.
    pub(super) fn owe_node_parent_a_look(&mut self, id: &str) {
        let Some(parent_id) = self.jobs.get(id).and_then(|job| job.node_parent_id.clone()) else {
            return;
        };
        let Some(current) = self
            .jobs
            .get(&parent_id)
            .map(|parent| parent.status.clone())
            .filter(|status| !is_terminal_status(status))
        else {
            return;
        };
        let Some((_, at)) = self
            .node_parent_status(&parent_id)
            .filter(|(implied, _)| *implied != current)
        else {
            return;
        };
        let owed = self
            .jobs
            .get(&parent_id)
            .and_then(|parent| parent.next_phase_due_at)
            .map_or(at, |already| already.min(at));
        self.set_job_due(&parent_id, Some(owed));
    }

    /// Whether `job` is a node of a multi-node job this store still holds in a non-terminal
    /// status.
    ///
    /// Such a node is not evictable: the job's status is counted from its nodes' records, so one
    /// of them going would leave a job nothing could complete.
    pub(super) fn is_node_of_live_parent(&self, job: &Job) -> bool {
        job.node_parent_id.as_deref().is_some_and(|parent_id| {
            self.jobs
                .get(parent_id)
                .is_some_and(|parent| !is_terminal_status(&parent.status))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a node is addressed by its job's own id with its index after a `#`.
    #[test]
    fn a_node_is_addressed_under_its_jobs_id() {
        for (case, index, expected) in [
            ("the first node", 0, "job-1#0"),
            ("a later node", 7, "job-1#7"),
            ("a wide job's last node", 4095, "job-1#4095"),
        ] {
            let addressed = node_child_job_id("job-1", index);
            assert_eq!(
                addressed, expected,
                "case {case}: expected {expected}, got {addressed}"
            );
        }
    }
}
