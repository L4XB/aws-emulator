// SPDX-License-Identifier: CC0-1.0

//! Bounded, opt-in multi-node execution for a trusted embedding application.
//! No request can enable this facility or launch a local program. The embedder
//! owns the isolated executor. Batch owns membership, attempts and timeouts.

use super::{ComAmazonawsBatchAwsbatchv20160810State as State, *};
use crate::ops::types::{NodeDetails, NodePropertiesSummary};

const MAX_NODES: i32 = 64;

#[derive(Debug, Default)]
pub struct Groups {
    pub enabled: bool,
    nodes: HashMap<String, Vec<Job>>,
    progress: HashMap<String, i64>,
}

fn bounds(raw: &str, count: i32) -> Option<(i32, i32)> {
    let parse = |s: &str| {
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse::<i32>().ok()
    };
    let (lo, hi) = if let Some((a, b)) = raw.split_once(':') {
        if a.is_empty() && b.is_empty() {
            return None;
        }
        (
            if a.is_empty() { 0 } else { parse(a)? },
            if b.is_empty() { count - 1 } else { parse(b)? },
        )
    } else {
        let rank = parse(raw)?;
        (rank, rank)
    };
    (lo <= hi && hi < count).then_some((lo, hi))
}

fn resolve(count: i32, ranges: &[&str]) -> Result<Vec<usize>, &'static str> {
    if !(1..=MAX_NODES).contains(&count) || ranges.len() > MAX_NODES as usize {
        return Err("unsupported group size");
    }
    let mut spans = Vec::new();
    for raw in ranges {
        let (lo, hi) = bounds(raw, count).ok_or("invalid node range")?;
        for &(a, b) in &spans {
            if lo <= b
                && hi >= a
                && ((lo, hi) == (a, b) || !((lo <= a && b <= hi) || (a <= lo && hi <= b)))
            {
                return Err("ambiguous node ranges");
            }
        }
        spans.push((lo, hi));
    }
    (0..count)
        .map(|rank| {
            spans
                .iter()
                .enumerate()
                .filter(|(_, (a, b))| *a <= rank && rank <= *b)
                .min_by_key(|(_, (a, b))| b - a)
                .map(|(i, _)| i)
                .ok_or("unassigned node")
        })
        .collect()
}

fn rank(job: &Job) -> Option<(i32, bool)> {
    let index = job.job_id.split_once('#')?.1.parse().ok()?;
    Some((index, index == job.node_properties.as_ref()?.main_node))
}

pub fn details(job: &Job) -> Option<NodeDetails> {
    let (index, main) = rank(job)?;
    Some(NodeDetails {
        node_index: Some(index),
        is_main_node: Some(main),
    })
}

pub fn summary(job: &Job) -> Option<NodePropertiesSummary> {
    let (index, main) = rank(job)?;
    Some(NodePropertiesSummary {
        node_index: Some(index),
        is_main_node: Some(main),
        num_nodes: Some(job.node_properties.as_ref()?.num_nodes),
    })
}

impl Groups {
    pub fn children(&self, parent: &str) -> Vec<Job> {
        self.nodes.get(parent).cloned().unwrap_or_default()
    }

    pub fn lookup(&self, id: &str) -> Option<&Job> {
        let (key, index) = id.split_once('#')?;
        self.nodes
            .get(key)?
            .get(index.parse::<usize>().ok()?)
            .filter(|job| job.job_id == id)
    }

    pub(super) fn owns(&self, parent: &str) -> bool {
        self.nodes.contains_key(parent)
    }

    pub(super) fn remove(&mut self, parent: &str) {
        self.nodes.remove(parent);
        self.progress.remove(parent);
    }
}

fn nodes(parent: &Job) -> Result<Vec<Job>, &'static str> {
    let properties = parent.node_properties.as_ref().ok_or("no group")?;
    if !(0..properties.num_nodes).contains(&properties.main_node) {
        return Err("invalid main node");
    }
    let ranges = &properties.node_range_properties;
    let selectors: Vec<_> = ranges.iter().map(|r| r.target_nodes.as_str()).collect();
    resolve(properties.num_nodes, &selectors)?
        .into_iter()
        .enumerate()
        .map(|(index, source)| {
            let row = &ranges[source];
            if row.ecs_properties.is_some()
                || row.eks_properties.is_some()
                || row.consumable_resource_properties.is_some()
                || row.instance_types.is_some()
            {
                return Err("unsupported group resource");
            }
            let container =
                effective_container(row.container.as_ref(), None).ok_or("no container")?;
            let mut child = parent.clone();
            child.job_id = format!("{}#{index}", parent.job_id);
            child.job_arn = format!("{}#{index}", parent.job_arn);
            child.container = Some(container);
            Ok(child)
        })
        .collect()
}

fn running(job: &mut Job, at: i64, arn: String) {
    job.started_at = Some(at);
    job.stopped_at = None;
    job.status_reason = None;
    job.ended_at = None;
    if let Some(container) = &mut job.container {
        container.exit_code = None;
        container.reason = None;
        container.task_arn = Some(arn.clone());
    }
    job.attempts.push(JobAttempt {
        task_arn: arn,
        started_at: Some(at),
        stopped_at: None,
        ended_at: None,
        exit_code: None,
        log_stream_name: None,
        status_reason: None,
        network_interfaces: Vec::new(),
    });
}

impl State {
    /// Reserve the same bounded parent record as a normal submit. Children
    /// are private to the group and leave the store with their parent.
    pub fn submit_embedded(&mut self, mut job: Job) -> Result<(), String> {
        if !self.multinode.enabled || job.node_properties.is_none() {
            return self.insert_job(job);
        }
        if job.depends_on.as_ref().is_some_and(|x| !x.is_empty())
            || job.consumable_resource_properties.is_some()
        {
            return Err("unsupported embedded group dependencies".into());
        }
        job.next_phase_due_at = None;
        let children = nodes(&job)?;
        let id = job.job_id.clone();
        self.insert_job(job)?;
        self.multinode.nodes.insert(id, children);
        Ok(())
    }

    /// Start a new group attempt from the stored definition. Its returned
    /// ordinal must accompany the completion, preventing stale callbacks.
    pub fn begin_group(&mut self, id: &str) -> Result<usize, &'static str> {
        let job = self.jobs.get(id).ok_or("unknown parent")?;
        if !self.multinode.nodes.contains_key(id)
            || !matches!(job.status.as_str(), JOB_SUBMITTED | JOB_RUNNABLE)
        {
            return Err("group is not ready");
        }
        let queue = self.job_queue(&job.job_queue_arn).ok_or("missing queue")?;
        if queue.state != STATE_ENABLED
            || queue.status != STATUS_VALID
            || !self.job_is_placeable(id)
        {
            return Err("queue has no available environment");
        }
        let at = job
            .attempts
            .last()
            .and_then(|a| a.ended_at)
            .unwrap_or(job.created_at)
            + 1;
        let main = job.node_properties.as_ref().unwrap().main_node as usize;
        let attempt = job.attempts.len() + 1;
        let prefix = job
            .job_arn
            .split(":job/")
            .next()
            .unwrap()
            .replace(":batch:", ":ecs:");
        self.multinode.progress.insert(id.to_string(), 0);
        self.set_job_status(id, JOB_STARTING, at);
        let children = self.multinode.nodes.get_mut(id).unwrap();
        for (i, child) in children.iter_mut().enumerate() {
            let arn = format!("{prefix}:task/embedded/{id}-{attempt}-{i}");
            running(child, at, arn);
            child.status = JOB_RUNNING.into();
            child.status_since = at;
        }
        let arn = children[main].attempts.last().unwrap().task_arn.clone();
        running(self.jobs.get_mut(id).unwrap(), at, arn);
        self.set_job_status(id, JOB_RUNNING, at);
        Ok(attempt)
    }

    /// Settle the attempt from real process exits, or advance time without
    /// any exits. A timeout ends the job. A retry follows the main node only.
    pub fn settle_group(
        &mut self,
        id: &str,
        attempt: usize,
        elapsed_ms: i64,
        exits: Option<&[i32]>,
    ) -> Result<&str, &'static str> {
        let job = self.jobs.get(id).ok_or("unknown parent")?;
        let at = job
            .started_at
            .and_then(|t| t.checked_add(elapsed_ms))
            .ok_or("no start")?;
        if job.status != JOB_RUNNING || elapsed_ms < 0 || job.attempts.len() != attempt {
            return Err("wrong group attempt");
        }
        let main = job
            .node_properties
            .as_ref()
            .ok_or("not a node job")?
            .main_node as usize;
        let deadline = self.attempt_deadline(id);
        let children = self.multinode.nodes.get_mut(id).ok_or("no group")?;
        if exits.is_some_and(|codes| {
            codes.len() != children.len() || codes.iter().any(|x| !(0..=255).contains(x))
        }) {
            return Err("incomplete or invalid node exits");
        }
        let last = self
            .multinode
            .progress
            .get_mut(id)
            .ok_or("missing group clock")?;
        if elapsed_ms < *last {
            return Err("group clock moved backwards");
        }
        *last = elapsed_ms;
        let timed_out = deadline.is_some_and(|t| t <= at);
        if !timed_out && exits.is_none() {
            return Ok(JOB_RUNNING);
        }
        let stop = deadline.filter(|_| timed_out).unwrap_or(at);
        for (i, child) in children.iter_mut().enumerate() {
            let code = exits.filter(|_| !timed_out).map(|v| v[i]);
            let (status, reason) = match code {
                None => (JOB_FAILED, Some(ATTEMPT_TIMEOUT_REASON)),
                Some(0) => (JOB_SUCCEEDED, None),
                _ => (JOB_FAILED, Some("Node exited with a nonzero code")),
            };
            child.attempts.last_mut().unwrap().exit_code = code;
            child.container.as_mut().unwrap().exit_code = code;
            child.container.as_mut().unwrap().reason = reason.map(str::to_string);
            child.status = status.into();
            child.status_since = stop;
            child.ended_at = Some(stop);
            child.stopped_at = Some(stop);
            child.is_terminated = timed_out;
            child.status_reason = reason.map(str::to_string);
            placement::end_open_attempt(child, reason, stop);
        }
        let lead = &children[main];
        let status = lead.status.clone();
        let reason = lead.status_reason.clone();
        let code = lead.attempts.last().unwrap().exit_code;
        self.jobs
            .get_mut(id)
            .unwrap()
            .attempts
            .last_mut()
            .unwrap()
            .exit_code = code;
        if timed_out {
            self.time_out_attempt(id, stop);
        } else {
            self.end_job_attempt(id, &status, reason.as_deref(), stop);
            // The embedder owns the next attempt, not the single-task pump.
            self.set_job_due(id, None);
        }
        Ok(self.jobs[id].status.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_specific_overrides_in_both_orders() {
        assert_eq!(resolve(4, &["0:", "1:2", "2"]), Ok(vec![0, 1, 2, 0]));
        assert_eq!(resolve(4, &["2", "1:2", ":3"]), Ok(vec![2, 1, 0, 2]));
        assert_eq!(resolve(3, &[":0", "1:"]), Ok(vec![0, 1, 1]));
    }
    #[test]
    fn rejects_partial_coverage_and_ambiguous_ranges() {
        for ranges in [
            ["0", "2"],
            ["0:1", "1:2"],
            ["0:2", ":2"],
            ["0", "1:3"],
            ["0", "2:1"],
            ["0", ":"],
        ] {
            assert!(resolve(3, &ranges).is_err());
        }
        assert!(resolve(65, &["0:"]).is_err());
    }
}
