// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the updates addressed at a job's WORK: `UpdateTask`,
//! `BatchUpdateTask` and `BatchUpdateJob`.
//!
//! The rules under test:
//!
//! * `targetRunStatus` is the run status to move the named task to, so the task a call names
//!   carries it afterwards, dates the change and names the principal that made it, and the
//!   tasks the call did not name are untouched;
//! * an update addressed at ONE task is applied to that task alone, whatever the step
//!   holding it was last moved to, so the other tasks of the same step keep what they carry
//!   and the step still describes the update that swept it;
//! * a task driven to a status its run does not come back out of is ended: `endedAt` is
//!   stamped with the moment the change was made, and a task the update cannot move is
//!   skipped rather than refused;
//! * a batch update applies each item of its list and reports the items it could not apply
//!   individually, as one entry per failure naming the resource and the modeled error code —
//!   an item naming a resource this emulator does not hold is one such entry, and the other
//!   items of the same request are applied all the same;
//! * `UpdateStep`'s `targetTaskRunStatus` is the status to move the named STEP's tasks to, so
//!   every task of that step the update can move carries it, the step records what the update
//!   did to its tasks (its lifecycle, the three tallies in its message, and the stamp), and
//!   the step the call did not name is untouched;
//! * a step is reached only through its own job, queue and farm, so each missing level of
//!   that path is the modeled 404 naming that level and nothing is written;
//! * `BatchUpdateJob` is the batch version of `UpdateJob`: the values its items carry are
//!   persisted, and the job is worked through the update it was given — it reports
//!   `UPDATE_SUCCEEDED` once the service has applied it, with `updatedAt`/`updatedBy` set;
//! * an item of a batch update the service cannot apply is reported as one entry of `errors`
//!   addressed at that item's own resource, under the modeled error code of the refusal it
//!   earned and spelling the sentence the single-resource operation answers the same update
//!   with, while the items of the same request the service can apply are applied and the call
//!   still answers 200;
//! * `clientToken` is `@idempotencyToken` and what a retry must not apply twice is each
//!   item's own update, so a retried batch applies nothing again to a job it already updated
//!   and applies the items it names for the first time.
//!
//! The harness (`Emulator`) and the fleet helper are the ones the other suites drive the
//! service with, so these tests go through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    absent_id, assert_update_recorded, caller, error_code, string_at, tasks_updated_message,
    Emulator,
};
use crate::fleet::create_fleet;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template whose steps are the named ones, each running the
/// number of tasks given for it.
fn template_of(name: &str, steps: &[(&str, i64)]) -> String {
    let steps: Vec<Value> = steps
        .iter()
        .map(|(step, frames)| {
            let range: Vec<i64> = (1..=*frames).collect();
            json!({
                "name": step,
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {"name": "Frame", "type": "INT", "range": range},
                    ],
                },
                "script": {"actions": {"onRun": {"command": "echo"}}},
            })
        })
        .collect();
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// A farm and a queue a fleet schedules the work of, so a created job settles on the run
/// status it was submitted with rather than on the one nothing can pick up.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let (status, body) = emulator
            .call(
                "PUT",
                &format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
                Some(json!({"queueId": queue_id, "fleetId": fleet_id})),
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
            queue_id,
        }
    }

    fn job_path(&self, job_id: &str) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}",
            self.farm_id, self.queue_id
        )
    }

    /// Create a job of `frames` tasks in one step and return its id.
    async fn job(&self, name: &str, frames: i64, priority: i64) -> String {
        self.job_of(name, &[("Frames", frames)], priority).await
    }

    /// Create a job whose steps are the named ones and return its id.
    async fn job_of(&self, name: &str, steps: &[(&str, i64)], priority: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                json!({
                    "template": template_of(name, steps),
                    "templateType": "JSON",
                    "priority": priority,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateJob {name}: expected 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self.emulator.get(&self.job_path(job_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until `settled` holds for what it reports, and answer that report.
    ///
    /// The moves a job makes are owed by the clock, so this waits for the CONDITION rather
    /// than for a span: it looks again until the job is there or the deadline passes.
    async fn job_until(
        &self,
        case: &str,
        job_id: &str,
        wanted: &str,
        settled: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if settled(&job) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {wanted} within the deadline, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The id of the job's FIRST step, once its creation has converged.
    async fn step_id(&self, case: &str, job_id: &str) -> String {
        let steps = self.list_steps(case, job_id).await;
        let step = steps
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {steps:?}"));
        string_at(step, "stepId")
    }

    /// The summaries of the job's steps, in declared order, once its creation has converged.
    async fn list_steps(&self, case: &str, job_id: &str) -> Vec<Value> {
        // Converged means the job is no longer being created: a job whose TASKS an update
        // has moved since reports that update instead (`UPDATE_SUCCEEDED`), and its work is
        // just as assembled, so the wait is for the creation to be over rather than for one
        // status it is over at.
        self.job_until(case, job_id, "the created job to converge", |job| {
            job.get("lifecycleStatus").and_then(Value::as_str) != Some("CREATE_IN_PROGRESS")
        })
        .await;
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSteps to answer 200, got {status} with {body}"
        );
        body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {body}"))
            .clone()
    }

    async fn list_tasks(&self, case: &str, job_id: &str, step_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps/{step_id}/tasks", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .clone()
    }

    async fn get_task(&self, case: &str, job_id: &str, step_id: &str, task_id: &str) -> Value {
        let (status, task) = self
            .emulator
            .get(&format!(
                "{}/steps/{step_id}/tasks/{task_id}",
                self.job_path(job_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetTask to answer 200, got {status} with {task}"
        );
        task
    }

    /// `PATCH …/tasks/{taskId}` with the asked-for run status, from
    /// `smithy_query(query="operation", operation="UpdateTask")`.
    async fn update_task(
        &self,
        job_id: &str,
        step_id: &str,
        task_id: &str,
        target: &str,
    ) -> (u16, Value) {
        self.update_task_with_token(job_id, step_id, task_id, target, None)
            .await
    }

    /// [`Fixture::update_task`] under `client_token`, the modeled `@idempotencyToken` the
    /// server recognizes a retry of the same request by.
    async fn update_task_with_token(
        &self,
        job_id: &str,
        step_id: &str,
        task_id: &str,
        target: &str,
        client_token: Option<&str>,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &format!(
                    "{}/steps/{step_id}/tasks/{task_id}",
                    self.job_path(job_id)
                ),
                Some(json!({"targetRunStatus": target})),
                client_token,
            )
            .await
    }

    /// `PATCH …/steps/{stepId}` with the asked-for task run status, from
    /// `smithy_query(query="operation", operation="UpdateStep")`.
    async fn update_step(&self, job_id: &str, step_id: &str, target: &str) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &format!("{}/steps/{step_id}", self.job_path(job_id)),
                Some(json!({"targetTaskRunStatus": target})),
                None,
            )
            .await
    }

    /// `PATCH /2023-10-12/batch-update-task` with the items the request carries.
    async fn batch_update_task(&self, tasks: Value) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                "/2023-10-12/batch-update-task",
                Some(json!({"tasks": tasks})),
                None,
            )
            .await
    }

    /// `PATCH /2023-10-12/batch-update-job` with the items the request carries.
    async fn batch_update_job(&self, jobs: Value) -> (u16, Value) {
        self.batch_update_job_with_token(jobs, None).await
    }

    /// [`Fixture::batch_update_job`] under `client_token`, the modeled
    /// `@idempotencyToken` the server recognizes a retry of the same request by.
    async fn batch_update_job_with_token(
        &self,
        jobs: Value,
        client_token: Option<&str>,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                "/2023-10-12/batch-update-job",
                Some(json!({"jobs": jobs})),
                client_token,
            )
            .await
    }

    /// `PATCH /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}` — the single-job
    /// `UpdateJob` an item of `BatchUpdateJob` is the batch version of, addressed at an
    /// arbitrary path so a level the store does not hold can be named too.
    async fn update_job_at(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        patch: Value,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}"),
                Some(patch),
                None,
            )
            .await
    }
}

/// Assert that `document` dates an update and names the calling principal as its author.
///
/// The assertion itself is the one every suite of this target shares
/// ([`assert_update_recorded`]); here the principal is always the caller, because every
/// change these tests make is one a call asked for.
fn assert_stamped(case: &str, what: &str, document: &Value) {
    assert_update_recorded(case, what, document, &caller());
}

/// The entries of a batch update's `errors`, which is `@required` of the response.
fn errors_of(case: &str, body: &Value) -> Vec<Value> {
    body["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an errors list in {body}"))
        .clone()
}

/// One item of a batch update of jobs: the job's path plus the members `patch` carries.
fn job_item(farm_id: &str, queue_id: &str, job_id: &str, patch: &Value) -> Value {
    let mut item = json!({"farmId": farm_id, "queueId": queue_id, "jobId": job_id});
    if let (Some(item), Some(patch)) = (item.as_object_mut(), patch.as_object()) {
        for (member, value) in patch {
            item.insert(member.clone(), value.clone());
        }
    }
    item
}

#[tokio::test]
async fn update_task_moves_the_task_it_names_and_leaves_the_others_alone() {
    let fixture = Fixture::new("Task update farm").await;

    // The rule generalises over the run status asked for, so each row asks for another one:
    // the two statuses a waiting task can be held at, the three a run ends in, and the
    // status the task already carries, which moves nothing. Each row has a job of its own
    // with three tasks, and names the MIDDLE task, so a row also asserts that the tasks the
    // call did not name are untouched.
    let cases: [(&str, &str, bool); 6] = [
        ("suspended", "SUSPENDED", false),
        ("requeued", "PENDING", false),
        ("canceled", "CANCELED", true),
        ("failed", "FAILED", true),
        ("succeeded", "SUCCEEDED", true),
        ("already there", "READY", false),
    ];

    for (case, target, ends_the_run) in &cases {
        let job_id = fixture.job(case, 3, 50).await;
        let step_id = fixture.step_id(case, &job_id).await;
        let tasks = fixture.list_tasks(case, &job_id, &step_id).await;
        assert_eq!(
            tasks.len(),
            3,
            "case {case:?}: expected one task per declared frame, got {tasks:?}"
        );
        let named = string_at(&tasks[1], "taskId");

        let (status, body) = fixture
            .update_task(&job_id, &step_id, &named, target)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateTask to answer 200, got {status} with {body}"
        );

        let task = fixture.get_task(case, &job_id, &step_id, &named).await;
        assert_eq!(
            task.get("runStatus").and_then(Value::as_str),
            Some(*target),
            "case {case:?}: expected the asked-for run status on the named task, got {task}"
        );
        if *case == "already there" {
            // The task already carried the status, so the update moved nothing and the
            // task reports no change: it is skipped, not refused.
            assert!(
                task.get("updatedAt").is_none() && task.get("updatedBy").is_none(),
                "case {case:?}: expected a skipped task to record no update, got {task}"
            );
        } else {
            assert_stamped(case, "the task", &task);
        }
        // A task driven to a status its run does not come back out of has ended; one that
        // can still run has not.
        assert_eq!(
            task.get("endedAt").is_some(),
            *ends_the_run,
            "case {case:?}: expected endedAt only for a run that has ended, got {task}"
        );

        // The tasks the call did not name are exactly as the create left them, and the
        // listing agrees with the single read of the task that moved.
        let after = fixture.list_tasks(case, &job_id, &step_id).await;
        for (index, listed) in after.iter().enumerate() {
            if index == 1 {
                assert_eq!(
                    (
                        listed.get("runStatus").cloned(),
                        listed.get("updatedAt").cloned(),
                        listed.get("updatedBy").cloned(),
                    ),
                    (
                        task.get("runStatus").cloned(),
                        task.get("updatedAt").cloned(),
                        task.get("updatedBy").cloned(),
                    ),
                    "case {case:?}: expected the listing to agree with the read, got \
                     {listed} against {task}"
                );
                continue;
            }
            assert_eq!(
                listed.get("runStatus").and_then(Value::as_str),
                Some("READY"),
                "case {case:?}: expected task {index} to carry what the create settled it \
                 on, got {listed}"
            );
            assert!(
                listed.get("updatedAt").is_none() && listed.get("updatedBy").is_none(),
                "case {case:?}: expected task {index} to record no update, got {listed}"
            );
        }
    }
}

#[tokio::test]
async fn batch_update_task_applies_every_item_it_can_and_reports_the_rest() {
    let fixture = Fixture::new("Batch task farm").await;
    let case = "a batch over two jobs";
    let first = fixture.job("first", 2, 50).await;
    let second = fixture.job("second", 2, 50).await;
    let first_step = fixture.step_id(case, &first).await;
    let second_step = fixture.step_id(case, &second).await;
    let first_tasks = fixture.list_tasks(case, &first, &first_step).await;
    let second_tasks = fixture.list_tasks(case, &second, &second_step).await;
    let absent_task = format!("{}-7", absent_id("task", "0000000000000000000000000000000a"));

    let item = |job_id: &str, step_id: &str, task_id: &str, target: &str| {
        json!({
            "farmId": fixture.farm_id,
            "queueId": fixture.queue_id,
            "jobId": job_id,
            "stepId": step_id,
            "taskId": task_id,
            "targetRunStatus": target,
        })
    };

    // One request carrying items this emulator can apply and items it cannot: a task of each
    // job, a task id no step holds, and a job id no queue holds. Every item it can apply is
    // applied, and each one it cannot is one entry of `errors`.
    let (status, body) = fixture
        .batch_update_task(json!([
            item(
                &first,
                &first_step,
                &string_at(&first_tasks[0], "taskId"),
                "SUSPENDED",
            ),
            item(&first, &first_step, &absent_task, "SUSPENDED"),
            item(
                &second,
                &second_step,
                &string_at(&second_tasks[1], "taskId"),
                "CANCELED",
            ),
            item(
                &absent_id("job", "0000000000000000000000000000000b"),
                &second_step,
                &string_at(&second_tasks[0], "taskId"),
                "CANCELED",
            ),
        ]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    let errors = errors_of(case, &body);
    assert_eq!(
        errors.len(),
        2,
        "case {case:?}: expected one entry per item it could not apply, got {errors:?}"
    );
    for error in &errors {
        assert_eq!(
            error.get("code").and_then(Value::as_str),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the modeled code of the refusal, got {error}"
        );
        assert!(
            string_at(error, "message").contains("does not exist"),
            "case {case:?}: expected the refusal's own sentence, got {error}"
        );
        assert!(
            error.get("taskId").is_some() && error.get("jobId").is_some(),
            "case {case:?}: expected the entry to name the task it is about, got {error}"
        );
    }

    // The items the request could apply are applied, with the tasks they did not name left
    // where the create settled them.
    let moved = fixture.list_tasks(case, &first, &first_step).await;
    assert_eq!(
        moved[0].get("runStatus").and_then(Value::as_str),
        Some("SUSPENDED"),
        "case {case:?}: expected the asked-for status on the first job's task, got {moved:?}"
    );
    assert_stamped(case, "the first job's task", &moved[0]);
    assert_eq!(
        moved[1].get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the unnamed task to be untouched, got {moved:?}"
    );
    let canceled = fixture.list_tasks(case, &second, &second_step).await;
    assert_eq!(
        canceled[1].get("runStatus").and_then(Value::as_str),
        Some("CANCELED"),
        "case {case:?}: expected the asked-for status on the second job's task, got \
         {canceled:?}"
    );
    assert!(
        canceled[1].get("endedAt").is_some(),
        "case {case:?}: expected the canceled task's run to have ended, got {canceled:?}"
    );
    assert_eq!(
        canceled[0].get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the item its own entry refused to have moved nothing, got \
         {canceled:?}"
    );

    // A task the update cannot move is skipped rather than refused: asking a task for the
    // status it already carries moves nothing and is reported by nothing.
    let settled = canceled[1].clone();
    let task_id = string_at(&settled, "taskId");
    let case = "a task already at the asked-for status";
    let (status, body) = fixture
        .batch_update_task(json!([item(
            &second,
            &second_step,
            &task_id,
            "CANCELED",
        )]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    assert!(
        errors_of(case, &body).is_empty(),
        "case {case:?}: expected a skipped task to be reported by nothing, got {body}"
    );
    let again = fixture
        .get_task(case, &second, &second_step, &task_id)
        .await;
    assert_eq!(
        again, settled,
        "case {case:?}: expected the skipped task to stay exactly as it was, got {again}"
    );

    // A task whose run is over is re-queued by an update asking for a status it can run in,
    // and the end its last run recorded goes with it.
    let case = "a task whose run is over, re-queued";
    let (status, body) = fixture
        .batch_update_task(json!([item(&second, &second_step, &task_id, "READY")]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    assert!(
        errors_of(case, &body).is_empty(),
        "case {case:?}: expected the re-queued task to be reported by nothing, got {body}"
    );
    let requeued = fixture
        .get_task(case, &second, &second_step, &task_id)
        .await;
    assert_eq!(
        requeued.get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the asked-for status, got {requeued}"
    );
    assert!(
        requeued.get("endedAt").is_none(),
        "case {case:?}: expected a task that can run again to carry no end, got {requeued}"
    );
    assert_stamped(case, "the re-queued task", &requeued);
}

#[tokio::test]
async fn batch_update_job_persists_its_items_and_is_worked_through_each_job() {
    let fixture = Fixture::new("Batch job farm").await;

    // The rows differ along the members one item carries and the values they move to: the
    // priority at both published ends of its modeled `range 0..100`, the job's own values,
    // and a run status for the service to work through the job's tasks.
    let cases: Vec<(&str, Value)> = vec![
        ("priority at the bottom of the range", json!({"priority": 0})),
        ("priority at the top of the range", json!({"priority": 100})),
        (
            "name and description",
            json!({"name": "Renamed by the batch", "description": "renamed by the batch"}),
        ),
        (
            "every stored value at once",
            json!({
                "name": "All at once",
                "description": "all at once",
                "priority": 70,
                "maxFailedTasksCount": 9,
                "maxRetriesPerTask": 4,
                "maxWorkerCount": -1,
            }),
        ),
        (
            "a run status to work the tasks to",
            json!({"targetTaskRunStatus": "SUSPENDED", "priority": 60}),
        ),
    ];

    let mut jobs = Vec::new();
    for (case, _) in &cases {
        let job_id = fixture.job(case, 2, 30).await;
        // The batch patches the job as it stands, so each row lets the create converge
        // first and asserts about the update rather than about the creation.
        fixture.step_id(case, &job_id).await;
        jobs.push(job_id);
    }

    let items: Vec<Value> = cases
        .iter()
        .zip(jobs.iter())
        .map(|((_, patch), job_id)| {
            let mut item = json!({
                "farmId": fixture.farm_id,
                "queueId": fixture.queue_id,
                "jobId": job_id,
            });
            if let (Some(item), Some(patch)) = (item.as_object_mut(), patch.as_object()) {
                for (member, value) in patch {
                    item.insert(member.clone(), value.clone());
                }
            }
            item
        })
        .collect();

    // One item names a job this emulator does not hold, so the batch reports that item and
    // applies every other one.
    let mut with_absent = items.clone();
    with_absent.push(json!({
        "farmId": fixture.farm_id,
        "queueId": fixture.queue_id,
        "jobId": absent_id("job", "0000000000000000000000000000000c"),
        "priority": 11,
    }));
    let (status, body) = fixture.batch_update_job(json!(with_absent)).await;
    assert_eq!(
        status, 200,
        "expected BatchUpdateJob to answer 200, got {status} with {body}"
    );
    let errors = errors_of("a batch with one absent job", &body);
    assert_eq!(
        errors.len(),
        1,
        "expected one entry for the item it could not apply, got {errors:?}"
    );
    assert_eq!(
        errors[0].get("code").and_then(Value::as_str),
        Some("ResourceNotFoundException"),
        "expected the modeled code of the refusal, got {:?}",
        errors[0]
    );

    for ((case, patch), job_id) in cases.iter().zip(jobs.iter()) {
        // The service works a batch update through the job, so the job reports it as in
        // progress until the move the clock owes it has come due.
        let job = fixture
            .job_until(case, job_id, "UPDATE_SUCCEEDED", |job| {
                job.get("lifecycleStatus").and_then(Value::as_str) == Some("UPDATE_SUCCEEDED")
            })
            .await;
        for member in [
            "name",
            "description",
            "priority",
            "maxFailedTasksCount",
            "maxRetriesPerTask",
            "maxWorkerCount",
        ] {
            if let Some(wanted) = patch.get(member) {
                assert_eq!(
                    job.get(member),
                    Some(wanted),
                    "case {case:?}: expected the batch's {member} to be persisted, got {job}"
                );
            }
        }
        // A member no item carried keeps what the create stored.
        if patch.get("priority").is_none() {
            assert_eq!(
                job.get("priority").and_then(Value::as_i64),
                Some(30),
                "case {case:?}: expected the created priority to survive, got {job}"
            );
        }
        assert_stamped(case, "the job", &job);
        // The job describes the change the update made to it.
        assert!(
            !string_at(&job, "lifecycleStatusMessage").is_empty(),
            "case {case:?}: expected the job to describe the update, got {job}"
        );
        if let Some(target) = patch.get("targetTaskRunStatus").and_then(Value::as_str) {
            // An item asking for a task run status is worked through the job's tasks, so
            // the job's own run status is what those tasks have settled to.
            assert_eq!(
                job.get("taskRunStatus").and_then(Value::as_str),
                Some(target),
                "case {case:?}: expected the job's run status to be the asked-for one, got \
                 {job}"
            );
        }
    }
}

#[tokio::test]
async fn update_step_moves_the_tasks_of_the_step_it_names_and_records_what_it_did() {
    let fixture = Fixture::new("Step update farm").await;

    // The rule generalises over the run status asked for, so each row asks for another value
    // of the modeled `StepTargetTaskRunStatus`, including the status the step's tasks already
    // carry (which moves nothing and is counted as skipped). Every row's job declares TWO
    // steps of different task counts and the update names the FIRST, so each row also asserts
    // that the step the call did not name is untouched and reads the tallies off more than one
    // count.
    let cases: [(&str, &str, i64, i64); 5] = [
        ("suspended", "SUSPENDED", 3, 0),
        ("requeued", "PENDING", 3, 0),
        ("canceled", "CANCELED", 3, 0),
        ("succeeded", "SUCCEEDED", 3, 0),
        ("already there", "READY", 0, 3),
    ];

    for (case, target, updated, skipped) in &cases {
        let job_id = fixture
            .job_of(case, &[("Render", 3), ("Comp", 1)], 50)
            .await;
        let steps = fixture.list_steps(case, &job_id).await;
        assert_eq!(
            steps.len(),
            2,
            "case {case:?}: expected one summary per declared step, got {steps:?}"
        );
        let named = string_at(&steps[0], "stepId");
        let other = string_at(&steps[1], "stepId");

        let (status, body) = fixture.update_step(&job_id, &named, target).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStep to answer 200, got {status} with {body}"
        );

        // Every task of the named step the update could move carries the asked-for status and
        // records the change; the ones it could not are left exactly as the create settled
        // them.
        let moved = fixture.list_tasks(case, &job_id, &named).await;
        for task in &moved {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some(if *updated > 0 { *target } else { "READY" }),
                "case {case:?}: expected the asked-for status on the step's task, got {task}"
            );
            if *updated > 0 {
                assert_stamped(case, "the moved task", task);
            } else {
                assert!(
                    task.get("updatedAt").is_none() && task.get("updatedBy").is_none(),
                    "case {case:?}: expected a skipped task to record no update, got {task}"
                );
            }
        }

        // The step itself records the update: it lands in UPDATE_SUCCEEDED, dates it, names
        // the principal that asked for it, and its message states the status asked for and
        // the three tallies of its own tasks.
        let after = fixture.list_steps(case, &job_id).await;
        let summary = &after[0];
        assert_eq!(
            (
                summary.get("lifecycleStatus").and_then(Value::as_str),
                summary.get("lifecycleStatusMessage").and_then(Value::as_str),
            ),
            (
                Some("UPDATE_SUCCEEDED"),
                Some(tasks_updated_message(target, *updated, *skipped).as_str()),
            ),
            "case {case:?}: expected the update's own tallies on the named step, got {summary}"
        );
        assert_stamped(case, "the named step", summary);

        // The step the call did not name holds its own tasks, so nothing of this update
        // reaches it.
        let untouched = &after[1];
        assert_eq!(
            untouched.get("lifecycleStatus").and_then(Value::as_str),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the unnamed step to be untouched, got {untouched}"
        );
        assert!(
            untouched.get("updatedAt").is_none() && untouched.get("updatedBy").is_none(),
            "case {case:?}: expected the unnamed step to record no update, got {untouched}"
        );
        for task in &fixture.list_tasks(case, &job_id, &other).await {
            assert_eq!(
                (
                    task.get("runStatus").and_then(Value::as_str),
                    task.get("updatedAt").cloned(),
                ),
                (Some("READY"), None),
                "case {case:?}: expected the unnamed step's task to be untouched, got {task}"
            );
        }
    }
}

#[tokio::test]
async fn update_step_reports_each_missing_level_of_the_path_as_that_level() {
    let fixture = Fixture::new("Missing step farm").await;
    let case = "the path levels";
    let job_id = fixture.job(case, 1, 50).await;
    let step_id = fixture.step_id(case, &job_id).await;
    let other_job = fixture.job("another job", 1, 50).await;
    let other_step = fixture.step_id(case, &other_job).await;

    let no_farm = absent_id("farm", "00000000000000000000000000000011");
    let no_queue = absent_id("queue", "00000000000000000000000000000012");
    let no_job = absent_id("job", "00000000000000000000000000000013");
    let no_step = absent_id("step", "00000000000000000000000000000014");

    // A step is reached only through its own job, queue and farm, so each level the path does
    // not hold is the modeled 404 naming THAT level. The last row is a step of another job of
    // the same queue: reached through a job that does not hold it, it is not found either.
    let cases: Vec<(&str, String, String, String, String, &str)> = vec![
        (
            "no such farm",
            no_farm.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            step_id.clone(),
            "farm",
        ),
        (
            "no such queue",
            fixture.farm_id.clone(),
            no_queue,
            job_id.clone(),
            step_id.clone(),
            "queue",
        ),
        (
            "no such job",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            no_job,
            step_id.clone(),
            "job",
        ),
        (
            "no such step",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            no_step,
            "step",
        ),
        (
            "a step of another job",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            other_step,
            "step",
        ),
    ];

    for (row, farm, queue, job, step, resource_type) in &cases {
        let (status, body) = fixture
            .emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{farm}/queues/{queue}/jobs/{job}/steps/{step}"
                ),
                Some(json!({"targetTaskRunStatus": "SUSPENDED"})),
                None,
            )
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException".to_string()),
            "case {row:?}: expected the modeled 404, got {status} with {body}"
        );
        assert_eq!(
            body.get("resourceType").and_then(Value::as_str),
            Some(*resource_type),
            "case {row:?}: expected the missing level to be named, got {body}"
        );
    }

    // None of those refusals touched the step the path does hold.
    for task in &fixture.list_tasks(case, &job_id, &step_id).await {
        assert_eq!(
            (
                task.get("runStatus").and_then(Value::as_str),
                task.get("updatedAt").cloned(),
            ),
            (Some("READY"), None),
            "expected the refused updates to have changed nothing, got {task}"
        );
    }
}

#[tokio::test]
async fn update_task_of_a_held_step_moves_the_addressed_task_alone() {
    let fixture = Fixture::new("Held step farm").await;

    // The rule generalises over the status a single task is asked for while the step holding
    // it is held, so each row asks for another value of the modeled `TaskTargetRunStatus`:
    // the two statuses a waiting task is held at, the three a run ends in, and the status the
    // task already carries, which moves nothing. Every row's job has three tasks in one step
    // and the call names the MIDDLE one, so a row also asserts that the tasks of the SAME
    // step the call did not name keep the hold.
    let cases: [(&str, &str, bool); 6] = [
        ("released to ready", "READY", false),
        ("requeued", "PENDING", false),
        ("canceled", "CANCELED", true),
        ("failed", "FAILED", true),
        ("succeeded", "SUCCEEDED", true),
        ("already suspended", "SUSPENDED", false),
    ];

    for (case, target, ends_the_run) in &cases {
        let job_id = fixture.job(case, 3, 50).await;
        let step_id = fixture.step_id(case, &job_id).await;

        // Hold the whole step first: every task of it carries SUSPENDED, and the step
        // describes that step-wide update.
        let (status, body) = fixture.update_step(&job_id, &step_id, "SUSPENDED").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStep to answer 200, got {status} with {body}"
        );
        let held = fixture.list_tasks(case, &job_id, &step_id).await;
        assert_eq!(
            held.len(),
            3,
            "case {case:?}: expected one task per declared frame, got {held:?}"
        );
        for task in &held {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some("SUSPENDED"),
                "case {case:?}: expected the step-wide hold on every task, got {task}"
            );
        }
        let named = string_at(&held[1], "taskId");
        let step_before = fixture.list_steps(case, &job_id).await[0].clone();

        let (status, body) = fixture
            .update_task(&job_id, &step_id, &named, target)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateTask to answer 200, got {status} with {body}"
        );

        let task = fixture.get_task(case, &job_id, &step_id, &named).await;
        assert_eq!(
            task.get("runStatus").and_then(Value::as_str),
            Some(*target),
            "case {case:?}: expected the asked-for run status on the named task, got {task}"
        );
        // A task driven to a status its run does not come back out of has ended; one asked
        // back out of the hold can run again, so it carries no end.
        assert_eq!(
            task.get("endedAt").is_some(),
            *ends_the_run,
            "case {case:?}: expected endedAt only for a run that has ended, got {task}"
        );
        assert_stamped(case, "the named task", &task);

        // Only the addressed task moved: every other task of the same step is exactly as the
        // step-wide hold left it, status and stamp alike.
        let after = fixture.list_tasks(case, &job_id, &step_id).await;
        for (index, listed) in after.iter().enumerate() {
            if index == 1 {
                continue;
            }
            let before = &held[index];
            assert_eq!(
                (
                    listed.get("runStatus").cloned(),
                    listed.get("updatedAt").cloned(),
                    listed.get("updatedBy").cloned(),
                ),
                (
                    before.get("runStatus").cloned(),
                    before.get("updatedAt").cloned(),
                    before.get("updatedBy").cloned(),
                ),
                "case {case:?}: expected task {index} to keep the hold, got {listed} against \
                 {before}"
            );
        }

        // The step holding the task dates the change, but what it DESCRIBES is still the
        // step-wide update: a move addressed at one task is not a sweep over the step.
        let step_after = fixture.list_steps(case, &job_id).await[0].clone();
        assert_eq!(
            step_after.get("lifecycleStatusMessage"),
            step_before.get("lifecycleStatusMessage"),
            "case {case:?}: expected the step to still describe the step-wide update, got \
             {step_after} against {step_before}"
        );
        assert_stamped(case, "the step holding the task", &step_after);

        // Asking the task for the status it now carries moves nothing, so a retry of the
        // same call leaves the task exactly as the call that moved it left it.
        let (status, body) = fixture
            .update_task(&job_id, &step_id, &named, target)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repeated UpdateTask to answer 200, got {status} with \
             {body}"
        );
        let retried = fixture.get_task(case, &job_id, &step_id, &named).await;
        assert_eq!(
            retried, task,
            "case {case:?}: expected the repeated update to write nothing, got {retried} \
             against {task}"
        );
    }
}

#[tokio::test]
async fn a_batch_item_it_cannot_apply_is_reported_as_the_refusal_the_single_job_update_answers() {
    let fixture = Fixture::new("Batch refusal farm").await;

    // The job every refused item of a real path is addressed at, and the values it stands at
    // before any of them: a refused item writes nothing, so this is what it still stands at
    // once they have all been refused.
    let subject_id = fixture.job("the refused subject", 1, 30).await;
    fixture.step_id("the refused subject", &subject_id).await;

    // A job whose life has ended, which is what refuses every later update of it. Archived
    // through the single-job operation, the only one that carries `lifecycleStatus`'s one
    // value.
    let archived_id = fixture.job("the archived subject", 1, 30).await;
    fixture.step_id("the archived subject", &archived_id).await;
    let (status, body) = fixture
        .update_job_at(
            &fixture.farm_id,
            &fixture.queue_id,
            &archived_id,
            json!({"lifecycleStatus": "ARCHIVED"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "archiving the subject: expected 200, got {status} with {body}"
    );

    // The rule generalises over WHY one item cannot be applied, so the rows are the refusal
    // classes an update of a job earns: each level of the job's path the store does not hold,
    // a value the request carries that does not hold together whatever the store holds, and a
    // job whose life has ended. The last two name a job this store DOES hold, so a row also
    // says that a refused item is refused on its own merits and not on its path.
    let cases: Vec<(&str, String, String, String, Value, &str, u16)> = vec![
        (
            "a farm the store does not hold",
            absent_id("farm", "000000000000000000000000000000a1"),
            fixture.queue_id.clone(),
            subject_id.clone(),
            json!({"priority": 7}),
            "ResourceNotFoundException",
            404,
        ),
        (
            "a queue the store does not hold",
            fixture.farm_id.clone(),
            absent_id("queue", "000000000000000000000000000000a2"),
            subject_id.clone(),
            json!({"priority": 7}),
            "ResourceNotFoundException",
            404,
        ),
        (
            "a job the store does not hold",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            absent_id("job", "000000000000000000000000000000a3"),
            json!({"priority": 7}),
            "ResourceNotFoundException",
            404,
        ),
        (
            "a maxWorkerCount of zero",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            subject_id.clone(),
            json!({"maxWorkerCount": 0}),
            "ValidationException",
            400,
        ),
        (
            "a job whose life has ended",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            archived_id.clone(),
            json!({"priority": 7}),
            "ConflictException",
            409,
        ),
    ];

    for (case, farm_id, queue_id, job_id, patch, code, refusal_status) in &cases {
        // Every row's request also carries an item the service CAN apply, so the row says
        // what the refusal did to the rest of the batch as well.
        let applied_id = fixture.job(case, 1, 30).await;
        fixture.step_id(case, &applied_id).await;

        let (status, body) = fixture
            .batch_update_job(json!([
                job_item(
                    &fixture.farm_id,
                    &fixture.queue_id,
                    &applied_id,
                    &json!({"priority": 61}),
                ),
                job_item(farm_id, queue_id, job_id, patch),
            ]))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchUpdateJob to answer 200, got {status} with {body}"
        );

        // One entry per item it could not apply, addressed at that item's own resource and
        // carrying the modeled code of the refusal it earned.
        let errors = errors_of(case, &body);
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected one entry for the one item it could not apply, got \
             {errors:?}"
        );
        let entry = &errors[0];
        assert_eq!(
            (
                string_at(entry, "farmId"),
                string_at(entry, "queueId"),
                string_at(entry, "jobId"),
            ),
            (farm_id.clone(), queue_id.clone(), job_id.clone()),
            "case {case:?}: expected the entry to name the item's own resource, got {entry}"
        );
        assert_eq!(
            string_at(entry, "code"),
            *code,
            "case {case:?}: expected the modeled code of the refusal, got {entry}"
        );

        // "This is a batch version of the UpdateJob API", so the entry spells the very
        // refusal the single-job operation answers the same update with: the same error and
        // the same sentence, under that operation's own status.
        let (status, refusal) = fixture
            .update_job_at(farm_id, queue_id, job_id, patch.clone())
            .await;
        assert_eq!(
            status, *refusal_status,
            "case {case:?}: expected UpdateJob to answer {refusal_status}, got {status} with \
             {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            *code,
            "case {case:?}: expected UpdateJob to answer the same error, got {refusal}"
        );
        assert_eq!(
            string_at(entry, "message"),
            string_at(&refusal, "message"),
            "case {case:?}: expected the entry to spell the single-job refusal, got {entry} \
             against {refusal}"
        );

        // The items of the same request the service could apply are applied all the same.
        let applied = fixture
            .job_until(case, &applied_id, "UPDATE_SUCCEEDED", |job| {
                job.get("lifecycleStatus").and_then(Value::as_str) == Some("UPDATE_SUCCEEDED")
            })
            .await;
        assert_eq!(
            applied.get("priority").and_then(Value::as_i64),
            Some(61),
            "case {case:?}: expected the item it could apply to be applied, got {applied}"
        );
        assert_stamped(case, "the job the batch could apply", &applied);
    }

    // Nothing of a refused item is applied: the job the refusals named stands exactly where
    // the create left it, and the archived one is still at the end of its life.
    let subject = fixture.read_job("the refused subject", &subject_id).await;
    assert_eq!(
        subject.get("priority").and_then(Value::as_i64),
        Some(30),
        "expected the refused items to have changed nothing, got {subject}"
    );
    assert!(
        subject.get("updatedBy").is_none(),
        "expected the refused items to record no update, got {subject}"
    );
    let archived = fixture.read_job("the archived subject", &archived_id).await;
    assert_eq!(
        (
            archived.get("lifecycleStatus").and_then(Value::as_str),
            archived.get("priority").and_then(Value::as_i64),
        ),
        (Some("ARCHIVED"), Some(30)),
        "expected the archived job to keep what archiving left it, got {archived}"
    );
}

#[tokio::test]
async fn one_client_token_applies_a_batch_item_once() {
    let fixture = Fixture::new("Retried batch farm").await;

    // The rule: a client token identifies ONE request per item, so only an item repeating the
    // parameters the token was spent on for that job is the retry it claims to be — applying
    // nothing a second time — while the same token presented for that job with other
    // parameters is refused as its own entry of `errors`. The rows differ along what the
    // second call carries under the spent token: the very same item, and an item asking for
    // something else.
    let cases: Vec<(&str, Value, bool)> = vec![
        ("the same item again", json!({"priority": 61}), false),
        (
            "another change under the spent token",
            json!({"priority": 12, "name": "Renamed by the retry"}),
            true,
        ),
    ];

    for (case, retry, refused) in &cases {
        let job_id = fixture.job(case, 1, 30).await;
        fixture.step_id(case, &job_id).await;
        let token = format!("retried-batch-{case}");

        let (status, body) = fixture
            .batch_update_job_with_token(
                json!([job_item(
                    &fixture.farm_id,
                    &fixture.queue_id,
                    &job_id,
                    &json!({"priority": 61}),
                )]),
                Some(&token),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchUpdateJob to answer 200, got {status} with {body}"
        );
        assert!(
            errors_of(case, &body).is_empty(),
            "case {case:?}: expected nothing reported for an item it applied, got {body}"
        );
        let applied = fixture
            .job_until(case, &job_id, "UPDATE_SUCCEEDED", |job| {
                job.get("lifecycleStatus").and_then(Value::as_str) == Some("UPDATE_SUCCEEDED")
            })
            .await;

        // A job the retried request names for the FIRST time is applied: the token is what
        // the server recognizes a retry by, and what a retry must not apply twice is each
        // item's own update.
        let fresh_id = fixture.job(&format!("{case} fresh"), 1, 30).await;
        fixture.step_id(case, &fresh_id).await;
        let (status, body) = fixture
            .batch_update_job_with_token(
                json!([
                    job_item(&fixture.farm_id, &fixture.queue_id, &job_id, retry),
                    job_item(
                        &fixture.farm_id,
                        &fixture.queue_id,
                        &fresh_id,
                        &json!({"priority": 61}),
                    ),
                ]),
                Some(&token),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the retry to answer 200, got {status} with {body}"
        );
        let reported = errors_of(case, &body);
        if *refused {
            let expected = format!(
                "Request of BatchUpdateJob with client token {token} is not valid. Either \
                 specify the request with the original parameters or use a different client \
                 token."
            );
            let stated: Vec<(String, String)> = reported
                .iter()
                .map(|error| {
                    (
                        string_at(error, "jobId"),
                        format!("{}: {}", string_at(error, "code"), string_at(error, "message")),
                    )
                })
                .collect();
            assert_eq!(
                stated,
                vec![(
                    job_id.clone(),
                    format!("ValidationException: {expected}")
                )],
                "case {case:?}: expected the reused token to be reported for the job it named, \
                 got {body}"
            );
        } else {
            assert!(
                reported.is_empty(),
                "case {case:?}: expected a retry to report no failure, got {body}"
            );
        }

        let retried = fixture.read_job(case, &job_id).await;
        assert_eq!(
            (
                retried.get("priority").cloned(),
                retried.get("name").cloned(),
                retried.get("updatedAt").cloned(),
            ),
            (
                applied.get("priority").cloned(),
                applied.get("name").cloned(),
                applied.get("updatedAt").cloned(),
            ),
            "case {case:?}: expected the retry to write nothing, got {retried} against \
             {applied}"
        );
        let fresh = fixture
            .job_until(case, &fresh_id, "UPDATE_SUCCEEDED", |job| {
                job.get("lifecycleStatus").and_then(Value::as_str) == Some("UPDATE_SUCCEEDED")
            })
            .await;
        assert_eq!(
            fresh.get("priority").and_then(Value::as_i64),
            Some(61),
            "case {case:?}: expected the item the token had not been spent for to be applied, \
             got {fresh}"
        );
    }
}

#[tokio::test]
async fn one_client_token_moves_a_task_once() {
    let fixture = Fixture::new("Retried task farm").await;
    let job_id = fixture.job("retried tasks", 4, 50).await;
    let step_id = fixture.step_id("retried tasks", &job_id).await;
    let tasks = fixture.list_tasks("retried tasks", &job_id, &step_id).await;
    assert!(
        tasks.len() >= 4,
        "expected the declared tasks to stand the rows up, got {tasks:?}"
    );

    // The rule: a client token identifies ONE request, so only a call repeating the target
    // the token was spent on is the retry it claims to be — answered as the first call was,
    // moving the task no second time — while the same token asking for any other target is
    // refused with the modeled 400 and the task stays as the first call left it. The rows
    // differ along the target the second call asks for: the same one, and other values the
    // model spells for it (`smithy_query(query="shape", shape="TaskTargetRunStatus")`:
    // READY, FAILED, SUCCEEDED, CANCELED, SUSPENDED, PENDING).
    let cases: Vec<(&str, &str, &str, bool)> = vec![
        ("the same target again", "CANCELED", "CANCELED", false),
        ("another end after CANCELED", "CANCELED", "SUCCEEDED", true),
        ("a failure after SUCCEEDED", "SUCCEEDED", "FAILED", true),
        ("a re-queue after FAILED", "FAILED", "PENDING", true),
    ];

    for (index, (case, first, second, refused)) in cases.iter().enumerate() {
        let task_id = string_at(&tasks[index], "taskId");
        let token = format!("retried-task-{index}");

        let (status, body) = fixture
            .update_task_with_token(&job_id, &step_id, &task_id, first, Some(&token))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first UpdateTask to answer 200, got {status} with {body}"
        );
        let applied = fixture.get_task(case, &job_id, &step_id, &task_id).await;
        assert_eq!(
            string_at(&applied, "runStatus"),
            *first,
            "case {case:?}: expected the first update to move the task, got {applied}"
        );

        let (status, body) = fixture
            .update_task_with_token(&job_id, &step_id, &task_id, second, Some(&token))
            .await;
        if *refused {
            let expected = format!(
                "Request of UpdateTask with client token {token} is not valid. Either specify \
                 the request with the original parameters or use a different client token."
            );
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (400, "ValidationException".to_string(), expected.clone()),
                "case {case:?}: expected a 400 ValidationException saying {expected:?}, got \
                 {status} with {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the retry to answer 200, got {status} with {body}"
            );
        }
        let after = fixture.get_task(case, &job_id, &step_id, &task_id).await;
        assert_eq!(
            after, applied,
            "case {case:?}: the second call changed the task: {applied} then {after}"
        );

        // A DIFFERENT token is a different move, and it is applied.
        let (status, body) = fixture
            .update_task_with_token(
                &job_id,
                &step_id,
                &task_id,
                second,
                Some(&format!("{token}-again")),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fresh token to answer 200, got {status} with {body}"
        );
        let moved = fixture.get_task(case, &job_id, &step_id, &task_id).await;
        assert_eq!(
            string_at(&moved, "runStatus"),
            *second,
            "case {case:?}: expected the fresh token's target to be applied, got {moved}"
        );
    }
}
