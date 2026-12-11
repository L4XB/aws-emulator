// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `BatchUpdateTask`.
//!
//! The rules under test:
//!
//! * the operation applies one update per entry of the list it carries, each against the
//!   task that entry's five ids address: the task carries the run status the entry asked
//!   for, dates the change and names the principal that asked for it, and a task asked for
//!   the status it already carries is left exactly as it was;
//! * an entry this service cannot apply — one addressing a level of
//!   `farm -> queue -> job -> step -> task` it does not hold, or a job whose status accepts
//!   no update — is reported as ONE entry of the response's `errors`, naming the task that
//!   request entry named, under the error code and the sentence the same refusal carries
//!   when a single call runs into it; the call still answers 200, the failing entries are
//!   reported in the order they were asked for, and every other entry is applied.
//!
//! The harness (`Emulator`), the fleet helper and the 404 wording are the ones the other
//! suites drive this service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, caller, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::resource_not_found_wording::not_found_message;

/// `PATCH /2023-10-12/batch-update-task`, from
/// `smithy_query(query="operation", operation="BatchUpdateTask")`.
const BATCH_UPDATE_TASK_PATH: &str = "/2023-10-12/batch-update-task";

/// Every value of the modeled `TaskTargetRunStatus`, from
/// `smithy_query(query="shape", shape="TaskTargetRunStatus")`: the whole set of statuses an
/// entry can ask a task for.
const TARGET_RUN_STATUSES: [&str; 6] = [
    "READY",
    "FAILED",
    "SUCCEEDED",
    "CANCELED",
    "SUSPENDED",
    "PENDING",
];

/// The status every task of a suite's job is parked on before a table of asked-for statuses
/// is applied to it: a status a task is not left in by its job's creation and that ends no
/// run, so each row of that table is a move the entry has to make.
const PARKED_RUN_STATUS: &str = "PENDING";

/// The asked-for statuses that END a task's run, from
/// `smithy_query(query="shape", shape="TaskRunStatus")`: the run of a task in one of these is
/// over, so the task dates its end; every other asked-for status leaves the task waiting.
const TERMINAL_RUN_STATUSES: [&str; 3] = ["SUCCEEDED", "FAILED", "CANCELED"];

/// The asked-for statuses other than the one a created job leaves its tasks in, so an entry
/// carrying any of them MOVES the task it addresses.
///
/// `CreateJob`'s `targetTaskRunStatus` defaults to `READY`
/// (`smithy_query(query="operation", operation="CreateJob")`), so a created job's tasks wait
/// for a worker once the job is assembled, and every other value of `TaskTargetRunStatus` is
/// a move.
const MOVING_TARGETS: [&str; 5] = ["FAILED", "SUCCEEDED", "CANCELED", "SUSPENDED", "PENDING"];

/// How long a poll waits for a move the clock owes a job before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A farm and a queue a fleet schedules work from: the arrangement in which a created job
/// settles on the run status it was submitted with instead of being reconciled away as one no
/// fleet can pick up.
struct Work {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

/// One created job's work: the step its template declared, and the tasks that step's
/// parameter space enumerates, in enumerated order.
struct JobWork {
    job_id: String,
    step_id: String,
    task_ids: Vec<String>,
}

impl Work {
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

    /// Create a job whose one step enumerates `tasks` tasks, wait until the service has
    /// finished assembling it, and read back the ids of that step and of its tasks.
    async fn job(&self, name: &str, tasks: usize) -> JobWork {
        let frames: Vec<usize> = (1..=tasks).collect();
        let template = json!({
            "specificationVersion": "jobtemplate-2023-09",
            "name": name,
            "steps": [{
                "name": "Render",
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {"name": "Frame", "type": "INT", "range": frames},
                    ],
                },
                "script": {"actions": {"onRun": {"command": "echo"}}},
            }],
        })
        .to_string();
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                json!({"template": template, "templateType": "JSON", "priority": 50}),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateJob {name}: expected 201, got {status} with {created}"
        );
        let job_id = string_at(&created, "jobId");
        self.created(name, &job_id).await;

        let step_id = self.step_id(name, &job_id).await;
        let task_ids = self.task_ids(name, &job_id, &step_id).await;
        assert_eq!(
            task_ids.len(),
            tasks,
            "case {name:?}: expected the step to enumerate {tasks} tasks, got {task_ids:?}"
        );
        JobWork {
            job_id,
            step_id,
            task_ids,
        }
    }

    /// Read the job until the service reports it assembled, which is the state every update
    /// in this suite is applied on top of.
    ///
    /// The wait is for the CONDITION, not for a span: the move is materialised on read, so
    /// the loop looks again until it shows up or [`POLL_DEADLINE`] passes.
    async fn created(&self, case: &str, job_id: &str) {
        let path = format!(
            "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}",
            self.farm_id, self.queue_id
        );
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, job) = self.emulator.get(&path).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
            );
            if job.get("lifecycleStatus").and_then(Value::as_str) == Some("CREATE_COMPLETE") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job was never assembled, last read {job}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The id of the one step `ListSteps` reports for `job_id`.
    async fn step_id(&self, case: &str, job_id: &str) -> String {
        let (status, body) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps",
                self.farm_id, self.queue_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSteps to answer 200, got {status} with {body}"
        );
        let steps = body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {body}"));
        assert_eq!(
            steps.len(),
            1,
            "case {case:?}: expected the one declared step, got {body}"
        );
        string_at(&steps[0], "stepId")
    }

    /// The ids `ListTasks` reports for `step_id`, in enumerated order.
    async fn task_ids(&self, case: &str, job_id: &str, step_id: &str) -> Vec<String> {
        let (status, body) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps/{step_id}/tasks",
                self.farm_id, self.queue_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .iter()
            .map(|task| string_at(task, "taskId"))
            .collect()
    }

    /// One entry of the request's list, addressing `task_id` of `work`.
    fn entry(&self, work: &JobWork, task_id: &str, target: &str) -> Value {
        json!({
            "farmId": self.farm_id,
            "queueId": self.queue_id,
            "jobId": work.job_id,
            "stepId": work.step_id,
            "taskId": task_id,
            "targetRunStatus": target,
        })
    }

    /// Call `BatchUpdateTask` with `entries` and return the `errors` it reports, which the
    /// call must answer 200 with however its entries went.
    async fn batch(&self, case: &str, entries: Vec<Value>) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .call(
                "PATCH",
                BATCH_UPDATE_TASK_PATH,
                Some(json!({"tasks": entries})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
        );
        body["errors"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the required errors list in {body}")
            })
            .clone()
    }

    /// `GetTask` for one task of `work`, which must succeed.
    async fn task(&self, case: &str, work: &JobWork, task_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{}/steps/{}/tasks/{task_id}",
                self.farm_id, self.queue_id, work.job_id, work.step_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetTask to answer 200, got {status} with {body}"
        );
        body
    }

    /// Archive the job `job_id`, which is the end of its life.
    async fn archive(&self, case: &str, job_id: &str) {
        let (status, body) = self
            .emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}",
                    self.farm_id, self.queue_id
                ),
                Some(json!({"lifecycleStatus": "ARCHIVED"})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateJob to answer 200, got {status} with {body}"
        );
    }
}

/// The members a reported error entry names its task by, beside its `code` and `message`.
fn addressing(entry: &Value) -> Value {
    json!({
        "farmId": entry.get("farmId"),
        "queueId": entry.get("queueId"),
        "jobId": entry.get("jobId"),
        "stepId": entry.get("stepId"),
        "taskId": entry.get("taskId"),
    })
}


#[tokio::test]
async fn each_entry_moves_the_task_it_addresses_to_the_status_it_asked_for() {
    let work = Work::new("Batch task targets").await;
    let job = work.job("targets", TARGET_RUN_STATUSES.len()).await;

    // Park every task on one status first, so each row of the table below is a task the
    // entry has to MOVE rather than one already carrying what its entry asks for.
    let parked: Vec<Value> = job
        .task_ids
        .iter()
        .map(|task_id| work.entry(&job, task_id, PARKED_RUN_STATUS))
        .collect();
    let errors = work.batch("parked", parked).await;
    assert!(
        errors.is_empty(),
        "case \"parked\": expected no entry to be refused, got {errors:?}"
    );

    // The rule: an entry is applied to the task it addresses, which then carries the status
    // that entry asked for. One entry per value of `TaskTargetRunStatus`, each addressed at a
    // task of its own, so the rows differ along the status asked for and along which task of
    // the step the entry names — and all of them travel in ONE call, which is what a batch
    // is.
    let entries: Vec<Value> = job
        .task_ids
        .iter()
        .zip(TARGET_RUN_STATUSES)
        .map(|(task_id, target)| work.entry(&job, task_id, target))
        .collect();
    let errors = work.batch("every target", entries.clone()).await;
    assert!(
        errors.is_empty(),
        "case \"every target\": expected no entry to be refused, got {errors:?}"
    );

    let mut updated_at = Vec::new();
    for (task_id, target) in job.task_ids.iter().zip(TARGET_RUN_STATUSES) {
        let task = work.task(target, &job, task_id).await;
        assert_eq!(
            task.get("runStatus").and_then(Value::as_str),
            Some(target),
            "case {target:?}: expected the task to carry the status its entry asked for, got \
             {task}"
        );
        // The change is dated and attributed to the principal whose call asked for it.
        assert_eq!(
            task.get("updatedBy").and_then(Value::as_str),
            Some(caller().as_str()),
            "case {target:?}: expected the caller to be named as the updater, got {task}"
        );
        let stamp = string_at(&task, "updatedAt");
        // A task whose run has reached an end state dates that end; one asked back out of an
        // end state is waiting again rather than finished.
        let ended = task.get("endedAt").is_some();
        assert_eq!(
            ended,
            TERMINAL_RUN_STATUSES.contains(&target),
            "case {target:?}: expected endedAt to be reported only for a run that ended, got \
             {task}"
        );
        updated_at.push(stamp);
    }

    // A retry of the same request asks every task for the status it now carries, so there is
    // nothing to move: the tasks are left exactly as they were, instants included.
    let errors = work.batch("the same request again", entries).await;
    assert!(
        errors.is_empty(),
        "case \"the same request again\": expected no entry to be refused, got {errors:?}"
    );
    for ((task_id, target), before) in job.task_ids.iter().zip(TARGET_RUN_STATUSES).zip(updated_at)
    {
        let task = work.task(target, &job, task_id).await;
        assert_eq!(
            (
                task.get("runStatus").and_then(Value::as_str),
                string_at(&task, "updatedAt")
            ),
            (Some(target), before.clone()),
            "case {target:?}: expected the repeated entry to change nothing, got {task}"
        );
    }
}

#[tokio::test]
async fn an_entry_this_emulator_cannot_address_is_reported_beside_the_ones_that_landed() {
    let work = Work::new("Batch task refusals").await;
    let job = work.job("refusals", 8).await;

    // Every id below is well formed for its modeled `^<prefix>-[0-9a-f]{32}$` pattern (the
    // task's for `^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$`), so the boundary validator
    // passes the request and the handler is what decides each entry's outcome. The rows
    // differ along which level of `farm -> queue -> job -> step -> task` is the one this
    // emulator does not hold, and along the index the missing task carries.
    let absent_farm = absent_id("farm", "0123456789abcdef0123456789abcdef");
    let absent_queue = absent_id("queue", "00000000000000000000000000000000");
    let absent_job = absent_id("job", "ffffffffffffffffffffffffffffffff");
    let absent_step = absent_id("step", "fedcba9876543210fedcba9876543210");
    let step_hex = job
        .step_id
        .strip_prefix("step-")
        .expect("a step id is the prefix with 32 hex characters")
        .to_string();
    // An index past the end of the step's parameter space: the step enumerates 8 tasks.
    let absent_index = format!("task-{step_hex}-99");
    // A task of a step nothing minted, which is not a task of this step either.
    let absent_other = "task-11112222333344445555666677778888-0".to_string();

    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "a farm this emulator does not hold",
            json!({"farmId": absent_farm}),
            "farm",
            absent_farm.clone(),
        ),
        (
            "a queue this emulator does not hold",
            json!({"queueId": absent_queue}),
            "queue",
            absent_queue.clone(),
        ),
        (
            "a job this emulator does not hold",
            json!({"jobId": absent_job}),
            "job",
            absent_job.clone(),
        ),
        (
            "a step this emulator does not hold",
            json!({"stepId": absent_step}),
            "step",
            absent_step.clone(),
        ),
        (
            "a task index past the step's parameter space",
            json!({"taskId": absent_index}),
            "task",
            absent_index.clone(),
        ),
        (
            "a task of a step nothing minted",
            json!({"taskId": absent_other}),
            "task",
            absent_other.clone(),
        ),
    ];

    for (index, (case, override_members, resource_type, resource_id)) in rows.iter().enumerate() {
        // The entry that must land travels with the one that cannot, on either side of it,
        // so neither position hides the other.
        let applied_task = &job.task_ids[index];
        let target = MOVING_TARGETS[index % MOVING_TARGETS.len()];
        let applied = work.entry(&job, applied_task, target);
        let mut refused = work.entry(&job, &job.task_ids[index], "CANCELED");
        for (member, value) in override_members
            .as_object()
            .expect("the overrides are an object")
        {
            refused[member.as_str()] = value.clone();
        }
        let entries = if index % 2 == 0 {
            vec![refused.clone(), applied.clone()]
        } else {
            vec![applied.clone(), refused.clone()]
        };

        let errors = work.batch(case, entries).await;
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected exactly the one entry that cannot be applied to be \
             reported, got {errors:?}"
        );
        assert_eq!(
            (
                addressing(&errors[0]),
                errors[0].get("code").and_then(Value::as_str),
                errors[0].get("message").and_then(Value::as_str),
            ),
            (
                addressing(&refused),
                Some("ResourceNotFoundException"),
                Some(not_found_message(resource_type, resource_id).as_str()),
            ),
            "case {case:?}: expected the entry to name its own task and the 404 of the level \
             that is missing, got {:?}",
            errors[0]
        );

        // The entry beside it landed: a refusal of one entry is not a refusal of the call.
        let task = work.task(case, &job, applied_task).await;
        assert_eq!(
            task.get("runStatus").and_then(Value::as_str),
            Some(target),
            "case {case:?}: expected the entry beside the refused one to be applied, got {task}"
        );
    }

    // Two entries this emulator cannot address, in one call with one it can: both are
    // reported, in the order the request asked for them.
    let applied_task = job.task_ids[6].clone();
    let first = {
        let mut entry = work.entry(&job, &job.task_ids[7], "CANCELED");
        entry["farmId"] = json!(absent_farm);
        entry
    };
    let second = {
        let mut entry = work.entry(&job, &job.task_ids[7], "CANCELED");
        entry["taskId"] = json!(absent_other);
        entry
    };
    let errors = work
        .batch(
            "two refused entries around one that lands",
            vec![
                first.clone(),
                work.entry(&job, &applied_task, "SUSPENDED"),
                second.clone(),
            ],
        )
        .await;
    assert_eq!(
        errors
            .iter()
            .map(|entry| (
                addressing(entry),
                entry.get("message").and_then(Value::as_str).unwrap_or("")
            ))
            .collect::<Vec<(Value, &str)>>(),
        vec![
            (
                addressing(&first),
                not_found_message("farm", &absent_farm).as_str()
            ),
            (
                addressing(&second),
                not_found_message("task", &absent_other).as_str()
            ),
        ],
        "expected both refusals reported in the order the request asked for them, got \
         {errors:?}"
    );
    let task = work
        .task("two refused entries around one that lands", &job, &applied_task)
        .await;
    assert_eq!(
        task.get("runStatus").and_then(Value::as_str),
        Some("SUSPENDED"),
        "expected the entry between the refused ones to be applied, got {task}"
    );
}

#[tokio::test]
async fn an_entry_whose_job_accepts_no_update_is_reported_as_a_conflict() {
    let work = Work::new("Batch task conflicts").await;
    let live = work.job("live", 1).await;
    let archived = work.job("archived", 1).await;
    work.archive("archived", &archived.job_id).await;

    // The rule reaches the status of the job the task hangs off: an archived job is the end
    // of that job's life, so an update of the work under it is refused — as the conflict the
    // same refusal carries when `UpdateJob` runs into it, in the entry for that task, while
    // the entry beside it is applied.
    let refused = work.entry(&archived, &archived.task_ids[0], "CANCELED");
    let errors = work
        .batch(
            "an archived job",
            vec![
                refused.clone(),
                work.entry(&live, &live.task_ids[0], "SUSPENDED"),
            ],
        )
        .await;
    assert_eq!(
        errors.len(),
        1,
        "case \"an archived job\": expected the one entry to be reported, got {errors:?}"
    );
    assert_eq!(
        (
            addressing(&errors[0]),
            errors[0].get("code").and_then(Value::as_str),
            errors[0].get("message").and_then(Value::as_str),
        ),
        (
            addressing(&refused),
            Some("ConflictException"),
            Some("Job is in ARCHIVED status and cannot be updated."),
        ),
        "case \"an archived job\": expected the archived job's own conflict, got {:?}",
        errors[0]
    );

    let task = work
        .task("an archived job", &live, &live.task_ids[0])
        .await;
    assert_eq!(
        task.get("runStatus").and_then(Value::as_str),
        Some("SUSPENDED"),
        "case \"an archived job\": expected the entry beside the refused one to be applied, \
         got {task}"
    );
    // Nothing of the archived job's work moved.
    let task = work
        .task("an archived job", &archived, &archived.task_ids[0])
        .await;
    assert_ne!(
        task.get("runStatus").and_then(Value::as_str),
        Some("CANCELED"),
        "case \"an archived job\": expected the archived job's task to be left alone, got {task}"
    );
}
