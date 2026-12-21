// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `status`/`blockedReason` a queue READS.
//!
//! The rule under test: both members are a projection of the queue's own state rather than a
//! value any call stored —
//!
//! * a queue no fleet association serves schedules nothing, so it reads `IDLE` and carries no
//!   `blockedReason`;
//! * a queue an ACTIVE fleet association serves reads `SCHEDULING`, and reads `IDLE` again
//!   once that association stops serving it;
//! * a served queue whose `defaultBudgetAction` stops scheduling when no budget was configured
//!   for it, and which no ACTIVE budget of its farm tracks, reads `SCHEDULING_BLOCKED` with
//!   the modeled `NO_BUDGET_CONFIGURED`, and reads `SCHEDULING` again once a budget tracking
//!   that queue exists;
//! * `GetQueue`, `ListQueues`' summaries and `ListQueues`' own `status` filter answer from
//!   that one projection, so they cannot disagree about a queue;
//! * a queue hands its work to a worker exactly while it reads `SCHEDULING`, so a blocked
//!   queue withholds its jobs until a budget covers it.
//!
//! The harness (`Emulator`) is the one every other suite in this target drives the service
//! with, so these tests go through routing, deserialization, constraint validation, the
//! handler and serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::queue_fleet_association::{
    ask_for_status, associate, association_path, create_association_path,
};
use crate::worker::started_worker;

/// Every value of the modeled `QueueStatus`, from `smithy_query(query="shape",
/// shape="QueueStatus")`: `IDLE`, `SCHEDULING`, `SCHEDULING_BLOCKED`.
const QUEUE_STATUSES: [&str; 3] = ["IDLE", "SCHEDULING", "SCHEDULING_BLOCKED"];

/// The `DefaultQueueBudgetAction` under which an uncovered queue keeps scheduling, from
/// `smithy_query(query="shape", shape="DefaultQueueBudgetAction")`: `NONE`,
/// `STOP_SCHEDULING_AND_COMPLETE_TASKS`, `STOP_SCHEDULING_AND_CANCEL_TASKS`.
const BUDGET_ACTION_NONE: &str = "NONE";
/// A `DefaultQueueBudgetAction` that stops the scheduling of an uncovered queue.
const BUDGET_ACTION_COMPLETE: &str = "STOP_SCHEDULING_AND_COMPLETE_TASKS";
/// The other `DefaultQueueBudgetAction` that stops the scheduling of an uncovered queue.
const BUDGET_ACTION_CANCEL: &str = "STOP_SCHEDULING_AND_CANCEL_TASKS";

/// The modeled `QueueBlockedReason` a served queue no budget tracks carries, from
/// `smithy_query(query="shape", shape="QueueBlockedReason")`: `NO_BUDGET_CONFIGURED`,
/// `BUDGET_THRESHOLD_REACHED`.
const NO_BUDGET_CONFIGURED: &str = "NO_BUDGET_CONFIGURED";

/// How long a poll of an association waits for the clock-owed drain to be materialised.
///
/// Generous on purpose: the span this service owes a draining association is a few seconds,
/// so a deadline this far out is reached only when the move never comes, never because the
/// host is loaded. Nothing here waits a fixed time — the wait is for the CONDITION.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}")
}

fn queues_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues")
}

/// Create a queue under `farm_id` whose `defaultBudgetAction` is `action`, and return its id.
async fn queue_with_budget_action(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    action: &str,
) -> String {
    let (status, body) = emulator
        .post(
            &queues_path(farm_id),
            json!({"displayName": display_name, "defaultBudgetAction": action}),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name}: expected 200, got {status} with {body}"
    );
    string_at(&body, "queueId")
}

/// Create a budget of `farm_id` tracking the usage of `queue_id`.
///
/// Every member `CreateBudget` requires (`smithy_query(query="operation",
/// operation="CreateBudget")`), with the usage tracked on the queue the test is about.
async fn budget_tracking(emulator: &Emulator, farm_id: &str, queue_id: &str) {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/budgets"),
            json!({
                "displayName": "a budget",
                "description": "tracks one queue",
                "usageTrackingResource": {"queueId": queue_id},
                "approximateDollarLimit": 100.0,
                "actions": [{"type": BUDGET_ACTION_COMPLETE, "thresholdPercentage": 80.0}],
                "schedule": {"fixed": {
                    "startTime": "2023-10-12T00:00:00Z",
                    "endTime": "2033-10-12T00:00:00Z",
                }},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateBudget for {queue_id}: expected 200, got {status} with {body}"
    );
}

/// What `GetQueue` reports as the queue's `status` and `blockedReason`.
async fn read_status(emulator: &Emulator, farm_id: &str, queue_id: &str) -> (String, Option<Value>) {
    let (status, body) = emulator.get(&queue_path(farm_id, queue_id)).await;
    assert_eq!(
        status, 200,
        "GetQueue {queue_id}: expected 200, got {status} with {body}"
    );
    (
        string_at(&body, "status"),
        body.get("blockedReason").cloned(),
    )
}

/// What `ListQueues` reports as that queue's `status` and `blockedReason` in its summary.
async fn listed_status(
    emulator: &Emulator,
    farm_id: &str,
    queue_id: &str,
) -> (String, Option<Value>) {
    let (status, body) = emulator.get(&queues_path(farm_id)).await;
    assert_eq!(
        status, 200,
        "ListQueues: expected 200, got {status} with {body}"
    );
    let summaries = body["queues"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a queues list in {body}"));
    let summary = summaries
        .iter()
        .find(|summary| string_at(summary, "queueId") == queue_id)
        .unwrap_or_else(|| panic!("expected {queue_id} among the listed queues, got {body}"));
    (
        string_at(summary, "status"),
        summary.get("blockedReason").cloned(),
    )
}

/// The ids `ListQueues` reports for `status`.
async fn filtered_by(emulator: &Emulator, farm_id: &str, status: &str) -> Vec<String> {
    let (code, body) = emulator
        .get(&format!("{}?status={status}", queues_path(farm_id)))
        .await;
    assert_eq!(
        code, 200,
        "ListQueues status={status}: expected 200, got {code} with {body}"
    );
    body["queues"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a queues list in {body}"))
        .iter()
        .map(|summary| string_at(summary, "queueId"))
        .collect()
}

/// One row of the projection table: what the queue's state is made of, and what it reads.
struct Projection {
    case: &'static str,
    /// The `defaultBudgetAction` the queue was created with.
    budget_action: &'static str,
    /// Whether an ACTIVE fleet association serves the queue.
    served: bool,
    /// Whether a budget of the farm tracks THIS queue.
    budgeted: bool,
    /// The `QueueStatus` the queue then reads.
    status: &'static str,
    /// The `QueueBlockedReason` it then carries, if any.
    reason: Option<&'static str>,
}

#[tokio::test]
async fn a_queue_reads_the_status_its_associations_and_budgets_project() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue status farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "the serving fleet").await;
    // A queue of the same farm the covering budget does NOT track, so a row can ask whether a
    // budget of the farm covers a queue it does not name.
    let other_queue_id = queue_with_budget_action(
        &emulator,
        &farm_id,
        "the tracked queue",
        BUDGET_ACTION_COMPLETE,
    )
    .await;
    budget_tracking(&emulator, &farm_id, &other_queue_id).await;

    // The rows differ along what the projection is made of: whether a fleet association
    // serves the queue, which `defaultBudgetAction` the queue carries, and whether a budget
    // of its farm tracks THAT queue.
    let cases: Vec<Projection> = vec![
        Projection {
            case: "no association, no budget action",
            budget_action: BUDGET_ACTION_NONE,
            served: false,
            budgeted: false,
            status: "IDLE",
            reason: None,
        },
        Projection {
            case: "no association, a blocking budget action",
            budget_action: BUDGET_ACTION_COMPLETE,
            served: false,
            budgeted: false,
            status: "IDLE",
            reason: None,
        },
        Projection {
            case: "served, no budget action",
            budget_action: BUDGET_ACTION_NONE,
            served: true,
            budgeted: false,
            status: "SCHEDULING",
            reason: None,
        },
        Projection {
            case: "served and unbudgeted, completing tasks",
            budget_action: BUDGET_ACTION_COMPLETE,
            served: true,
            budgeted: false,
            status: "SCHEDULING_BLOCKED",
            reason: Some(NO_BUDGET_CONFIGURED),
        },
        Projection {
            case: "served and unbudgeted, cancelling tasks",
            budget_action: BUDGET_ACTION_CANCEL,
            served: true,
            budgeted: false,
            status: "SCHEDULING_BLOCKED",
            reason: Some(NO_BUDGET_CONFIGURED),
        },
        Projection {
            case: "served and budgeted, completing tasks",
            budget_action: BUDGET_ACTION_COMPLETE,
            served: true,
            budgeted: true,
            status: "SCHEDULING",
            reason: None,
        },
        Projection {
            case: "served and budgeted, no budget action",
            budget_action: BUDGET_ACTION_NONE,
            served: true,
            budgeted: true,
            status: "SCHEDULING",
            reason: None,
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let case = row.case;
        let expected = row.status;
        let queue_id = queue_with_budget_action(
            &emulator,
            &farm_id,
            &format!("queue-{index}"),
            row.budget_action,
        )
        .await;
        if row.served {
            associate(&emulator, &farm_id, &queue_id, &fleet_id).await;
        }
        if row.budgeted {
            budget_tracking(&emulator, &farm_id, &queue_id).await;
        }

        let read = read_status(&emulator, &farm_id, &queue_id).await;
        let expected_reason = row.reason.map(|reason| json!(reason));
        assert_eq!(
            read,
            (expected.to_string(), expected_reason.clone()),
            "case {case:?}: expected GetQueue to read {expected} with blockedReason \
             {expected_reason:?}, got {read:?}"
        );
        let listed = listed_status(&emulator, &farm_id, &queue_id).await;
        assert_eq!(
            listed, read,
            "case {case:?}: expected ListQueues to agree with GetQueue, got {listed:?} against \
             {read:?}"
        );

        // The listing's own `status` filter selects by the status the queue READS, so the
        // queue is on the page of that status and on no other.
        for status in QUEUE_STATUSES {
            let selected = filtered_by(&emulator, &farm_id, status).await;
            assert_eq!(
                selected.contains(&queue_id),
                status == expected,
                "case {case:?}: ListQueues status={status} reported {selected:?}, expected the \
                 queue to be there only for {expected}"
            );
        }
    }
}

#[tokio::test]
async fn a_queue_returns_to_idle_when_its_association_stops_serving_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue status drain farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "the serving fleet").await;
    let queue_id =
        queue_with_budget_action(&emulator, &farm_id, "the served queue", BUDGET_ACTION_NONE).await;

    associate(&emulator, &farm_id, &queue_id, &fleet_id).await;
    assert_eq!(
        read_status(&emulator, &farm_id, &queue_id).await,
        ("SCHEDULING".to_string(), None),
        "expected the served queue to read SCHEDULING"
    );

    // Either `STOP_SCHEDULING_AND_*` status is the association no longer serving the queue,
    // so the queue reads IDLE from the moment it is asked for, and still reads IDLE once the
    // clock-owed drain has left the association STOPPED and the association is deleted.
    let (status, body) = ask_for_status(
        &emulator,
        &farm_id,
        &queue_id,
        &fleet_id,
        "STOP_SCHEDULING_AND_CANCEL_TASKS",
    )
    .await;
    assert_eq!(
        status, 200,
        "UpdateQueueFleetAssociation: expected 200, got {status} with {body}"
    );
    assert_eq!(
        read_status(&emulator, &farm_id, &queue_id).await,
        ("IDLE".to_string(), None),
        "expected a queue no ACTIVE association serves to read IDLE"
    );

    // The wait is for the CONDITION: the drain is materialised on read, so the association is
    // read again until it reports STOPPED or the deadline passes.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (code, association) = emulator
            .get(&association_path(&farm_id, &queue_id, &fleet_id))
            .await;
        assert_eq!(
            code, 200,
            "GetQueueFleetAssociation: expected 200, got {code} with {association}"
        );
        if string_at(&association, "status") == "STOPPED" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the drain to reach STOPPED within the deadline, last read {association}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let (status, body) = emulator
        .call(
            "DELETE",
            &association_path(&farm_id, &queue_id, &fleet_id),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteQueueFleetAssociation: expected 200, got {status} with {body}"
    );
    let read = read_status(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        read,
        ("IDLE".to_string(), None),
        "expected the queue whose association was deleted to read IDLE, got {read:?}"
    );
    let listed = listed_status(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        listed, read,
        "expected ListQueues to agree with GetQueue, got {listed:?} against {read:?}"
    );

    // Associating the queue again puts it back to SCHEDULING: the status is read from the
    // associations the queue holds NOW, not from anything the earlier calls stored.
    let (status, body) = emulator
        .call(
            "PUT",
            &create_association_path(&farm_id),
            Some(json!({"queueId": queue_id, "fleetId": fleet_id})),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateQueueFleetAssociation again: expected 200, got {status} with {body}"
    );
    assert_eq!(
        read_status(&emulator, &farm_id, &queue_id).await,
        ("SCHEDULING".to_string(), None),
        "expected the re-associated queue to read SCHEDULING again"
    );
}

#[tokio::test]
async fn a_blocked_queue_withholds_its_work_until_a_budget_covers_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Blocked queue farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "the serving fleet").await;
    let worker_id = started_worker(&emulator, &farm_id, &fleet_id).await;
    let queue_id = queue_with_budget_action(
        &emulator,
        &farm_id,
        "the blocked queue",
        BUDGET_ACTION_COMPLETE,
    )
    .await;
    associate(&emulator, &farm_id, &queue_id, &fleet_id).await;

    let (status, created) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
            json!({"template": template("withheld", 1), "templateType": "JSON", "priority": 50}),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateJob: expected 200, got {status} with {created}"
    );
    let job_id = string_at(&created, "jobId");

    // Wait for the CONDITION that makes the question meaningful: the job's work is waiting
    // for a worker, so the only thing left between it and this worker is the queue's own
    // scheduling status.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (code, job) = emulator
            .get(&format!(
                "/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}"
            ))
            .await;
        assert_eq!(code, 200, "GetJob: expected 200, got {code} with {job}");
        if string_at(&job, "taskRunStatus") == "READY" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the job's tasks to be waiting within the deadline, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(
        read_status(&emulator, &farm_id, &queue_id).await,
        (
            "SCHEDULING_BLOCKED".to_string(),
            Some(json!(NO_BUDGET_CONFIGURED))
        ),
        "expected the unbudgeted served queue to read SCHEDULING_BLOCKED"
    );

    // The blocked queue hands the worker nothing, however often its agent asks.
    for poll in 0..3 {
        let handed = assigned_sessions(&emulator, &farm_id, &fleet_id, &worker_id).await;
        assert!(
            handed.is_empty(),
            "poll {poll}: expected the blocked queue to hand the worker no session, got {handed:?}"
        );
    }

    // A budget tracking the queue unblocks it, and the work it was holding is handed over.
    budget_tracking(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        read_status(&emulator, &farm_id, &queue_id).await,
        ("SCHEDULING".to_string(), None),
        "expected the budgeted queue to read SCHEDULING"
    );
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let handed = assigned_sessions(&emulator, &farm_id, &fleet_id, &worker_id).await;
        if !handed.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the covered queue to hand the worker a session within the deadline"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The sessions one `UpdateWorkerSchedule` call assigns to the worker.
async fn assigned_sessions(
    emulator: &Emulator,
    farm_id: &str,
    fleet_id: &str,
    worker_id: &str,
) -> Vec<String> {
    let (status, body) = emulator
        .call(
            "PATCH",
            &format!(
                "/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/schedule"
            ),
            Some(json!({})),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateWorkerSchedule: expected 200, got {status} with {body}"
    );
    body.get("assignedSessions")
        .and_then(Value::as_object)
        .map(|sessions| sessions.keys().cloned().collect())
        .unwrap_or_default()
}
