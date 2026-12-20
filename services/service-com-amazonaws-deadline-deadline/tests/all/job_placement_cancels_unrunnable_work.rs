// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a JOB reports once the service has placed its work against
//! the fleets its queue schedules onto.
//!
//! The rule under test: work no fleet can ever run is work that will never run, so the
//! placement of such a job cancels it, and the job's `lifecycleStatusMessage` is the account
//! of THAT cancellation — the status asked for and the three tallies of the job's own tasks,
//! none of them updated (a task nothing can ever run is not moved into a run by an update
//! either) and every one of them skipped. The tasks stay where the placement left them, the
//! change is the service's own, and every reader of the job projects the one stored message,
//! so `GetJob`, `ListJobs` and `BatchGetJob` report it alike.
//!
//! The rows of the table differ along what the rule generalises over: how many steps the job's
//! template declares and how many tasks each of them holds — which is exactly what the
//! message's tally counts — plus the two boundaries of the rule: a job whose template declares
//! no work at all, which has nothing to cancel, and a job whose queue DOES schedule onto a
//! fleet, whose work the placement leaves alone.
//!
//! The harness (`Emulator`), the fleet helper and the histogram helper are the ones the other
//! suites drive the service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{assert_update_recorded, string_at, tasks_updated_message, Emulator};
use crate::fleet::create_fleet;
use crate::service_made_updates::{run_status_counts, SERVICE_PRINCIPAL};

/// How long a test waits for a move the clock owes a job before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The message a job reports once its creation has converged and nothing has changed it
/// since, as the recorded reply of a created job words it.
const JOB_CREATED_MESSAGE: &str = "Job creation completed successfully";

/// An Open Job Description job template declaring one step per entry of `steps`, each holding
/// as many tasks as that entry names.
///
/// A step's parameter space is declared as the list of values it runs over, which is one of
/// the forms an Open Job Description `INT` range takes, so such a step holds one task per
/// element of that list; a step declaring no parameter space holds a single task.
fn template(name: &str, steps: &[(&str, i64)]) -> String {
    let steps: Vec<Value> = steps
        .iter()
        .map(|(step, tasks)| {
            let mut declared = json!({
                "name": step,
                "script": {"actions": {"onRun": {"command": "echo"}}},
            });
            if *tasks > 1 {
                let range: Vec<i64> = (1..=*tasks).collect();
                if let Some(declared) = declared.as_object_mut() {
                    declared.insert(
                        "parameterSpace".to_string(),
                        json!({
                            "taskParameterDefinitions": [
                                {"name": "Frame", "type": "INT", "range": range},
                            ],
                        }),
                    );
                }
            }
            declared
        })
        .collect();
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// A farm with two queues: one no fleet is associated with, where the placement finds that
/// nothing can run a job's work, and one a fleet schedules the work of.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    unscheduled_queue_id: String,
    scheduled_queue_id: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let unscheduled_queue_id = emulator.queue(&farm_id, name).await;
        let scheduled_queue_id = emulator.queue(&farm_id, &format!("{name} scheduled")).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let (status, body) = emulator
            .call(
                "PUT",
                &format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
                Some(json!({"queueId": scheduled_queue_id, "fleetId": fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation {name}: expected 200, got {status} with {body}"
        );
        Self {
            emulator,
            farm_id,
            unscheduled_queue_id,
            scheduled_queue_id,
        }
    }

    fn jobs_path(&self, queue_id: &str) -> String {
        format!("/2023-10-12/farms/{}/queues/{queue_id}/jobs", self.farm_id)
    }

    /// Create a job on `queue_id` whose template declares `steps`, and return its id.
    async fn job(&self, case: &str, queue_id: &str, steps: &[(&str, i64)]) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(queue_id),
                json!({
                    "template": template(case, steps),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// The job as each implemented reader of a job reports it: `GetJob`, the entry `ListJobs`
    /// reports for it, and the item `BatchGetJob` reports for it.
    ///
    /// The message a job carries is stored once, so a rule about it holds for every reader:
    /// each case asserts against all three.
    async fn read_three_ways(
        &self,
        case: &str,
        queue_id: &str,
        job_id: &str,
    ) -> Vec<(&'static str, Value)> {
        let (status, single) = self
            .emulator
            .get(&format!("{}/{job_id}", self.jobs_path(queue_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {single}"
        );

        let (status, listed) = self.emulator.get(&self.jobs_path(queue_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListJobs to answer 200, got {status} with {listed}"
        );
        let summary = listed
            .get("jobs")
            .and_then(Value::as_array)
            .and_then(|jobs| {
                jobs.iter()
                    .find(|job| job.get("jobId").and_then(Value::as_str) == Some(job_id))
                    .cloned()
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ListJobs to report {job_id}: {listed}")
            });

        let (status, batch) = self
            .emulator
            .post(
                "/2023-10-12/batch-get-job",
                json!({
                    "identifiers": [{
                        "farmId": self.farm_id,
                        "queueId": queue_id,
                        "jobId": job_id,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchGetJob to answer 200, got {status} with {batch}"
        );
        let item = batch
            .get("jobs")
            .and_then(Value::as_array)
            .and_then(|jobs| jobs.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected BatchGetJob to report {job_id}: {batch}")
            });

        vec![
            ("GetJob", single),
            ("ListJobs", summary),
            ("BatchGetJob", item),
        ]
    }

    /// Poll the readers until `GetJob` reports `run_status` as the job's `taskRunStatus`, and
    /// answer what all three read then.
    ///
    /// The placement is owed by the clock, so this waits for the CONDITION rather than for a
    /// span: it looks again until the job is there or the deadline passes.
    async fn read_three_ways_once(
        &self,
        case: &str,
        queue_id: &str,
        job_id: &str,
        run_status: &str,
    ) -> Vec<(&'static str, Value)> {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let reports = self.read_three_ways(case, queue_id, job_id).await;
            let reached = reports.iter().all(|(_, job)| {
                job.get("taskRunStatus").and_then(Value::as_str) == Some(run_status)
            });
            if reached {
                return reports;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected taskRunStatus {run_status:?} within the deadline, \
                 last read {reports:?}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// One row: the case, the steps its template declares (name and task count), and how many
/// tasks the job therefore holds.
type Row = (&'static str, &'static [(&'static str, i64)], i64);

#[tokio::test]
async fn the_placement_of_work_no_fleet_can_run_cancels_it_and_the_job_says_so() {
    let fixture = Fixture::new("placement").await;

    // The rows differ along what the message's tally is read off: how many steps the template
    // declares and how many tasks each of them holds.
    let rows: [Row; 4] = [
        ("one step of one task", &[("solo", 1)], 1),
        ("one step of two tasks", &[("frames", 2)], 2),
        ("two steps of one task each", &[("light", 1), ("comp", 1)], 2),
        (
            "two steps, one of them of three tasks",
            &[("light", 1), ("comp", 3)],
            4,
        ),
    ];

    // Every job is created first: the placement of each is owed by the clock from the moment
    // its create was answered, so the rows wait side by side rather than one after another.
    let mut job_ids = Vec::new();
    for (case, steps, _) in rows {
        job_ids.push(
            fixture
                .job(case, &fixture.unscheduled_queue_id, steps)
                .await,
        );
    }

    for ((case, _, tasks), job_id) in rows.iter().zip(job_ids.iter()) {
        let reports = fixture
            .read_three_ways_once(case, &fixture.unscheduled_queue_id, job_id, "NOT_COMPATIBLE")
            .await;
        let expected = tasks_updated_message("CANCELED", 0, *tasks);
        for (reader, job) in &reports {
            assert_eq!(
                job.get("lifecycleStatusMessage").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {reader} to report the cancellation of the work \
                 nothing can run as {expected:?}, got {job}"
            );
            // The cancellation moved no task, so the placement's own move is what every task
            // of the job carries, and the job reports the update as applied.
            assert_eq!(
                job.get("lifecycleStatus").and_then(Value::as_str),
                Some("UPDATE_SUCCEEDED"),
                "case {case:?}: expected {reader} to report the update as applied, got {job}"
            );
            assert_eq!(
                job.get("taskRunStatusCounts"),
                Some(&run_status_counts(&[("NOT_COMPATIBLE", *tasks)])),
                "case {case:?}: expected {reader} to count every task where nothing can run \
                 it, got {job}"
            );
            // No call asked for any of this, so the service itself is what the job names.
            assert_update_recorded(case, "the job", job, SERVICE_PRINCIPAL);
        }

        // The settled job is settled: reading it does not change what the next reader sees.
        let again = fixture
            .read_three_ways(case, &fixture.unscheduled_queue_id, job_id)
            .await;
        for ((reader, first), (_, second)) in reports.iter().zip(again.iter()) {
            assert_eq!(
                first, second,
                "case {case:?}: two {reader} reads of a placed job disagreed: {first} then \
                 {second}"
            );
        }
    }
}

#[tokio::test]
async fn a_job_whose_work_the_placement_leaves_alone_keeps_the_account_of_its_creation() {
    let fixture = Fixture::new("left alone").await;

    // The two boundaries of the rule: there is work to cancel only where the job HOLDS work,
    // and only where the placement finds that nothing can run it.
    let no_work = fixture
        .job("no declared work", &fixture.unscheduled_queue_id, &[])
        .await;
    let scheduled = fixture
        .job(
            "a queue a fleet schedules",
            &fixture.scheduled_queue_id,
            &[("solo", 1)],
        )
        .await;

    // A job whose template declared no step holds no task, so the placement has nothing to
    // cancel and the job reports no tally of its tasks at all.
    let reports = fixture
        .read_three_ways_once(
            "no declared work",
            &fixture.unscheduled_queue_id,
            &no_work,
            "NOT_COMPATIBLE",
        )
        .await;
    for (reader, job) in &reports {
        let message = job
            .get("lifecycleStatusMessage")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !message.starts_with("Tasks updated to") && !message.is_empty(),
            "case \"no declared work\": expected {reader} to report the placement's own \
             account rather than a tally of tasks it does not hold, got {job}"
        );
        assert_eq!(
            job.get("taskRunStatusCounts"),
            None,
            "case \"no declared work\": expected {reader} to count no tasks for a job that \
             holds none, got {job}"
        );
    }

    // A job on a queue a fleet schedules onto is work something can run, so the placement
    // leaves it waiting for a worker and the job still describes its own creation.
    let reports = fixture
        .read_three_ways_once(
            "a queue a fleet schedules",
            &fixture.scheduled_queue_id,
            &scheduled,
            "READY",
        )
        .await;
    for (reader, job) in &reports {
        assert_eq!(
            job.get("lifecycleStatusMessage").and_then(Value::as_str),
            Some(JOB_CREATED_MESSAGE),
            "case \"a queue a fleet schedules\": expected {reader} to report the account of \
             the create, got {job}"
        );
        assert_eq!(
            job.get("lifecycleStatus").and_then(Value::as_str),
            Some("CREATE_COMPLETE"),
            "case \"a queue a fleet schedules\": expected {reader} to report the created job, \
             got {job}"
        );
        assert_eq!(
            job.get("taskRunStatusCounts"),
            Some(&run_status_counts(&[("READY", 1)])),
            "case \"a queue a fleet schedules\": expected {reader} to count the task waiting \
             for a worker, got {job}"
        );
    }
}
