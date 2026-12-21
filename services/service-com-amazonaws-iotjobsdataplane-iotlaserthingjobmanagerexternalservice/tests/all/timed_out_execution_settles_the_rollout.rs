// SPDX-License-Identifier: CC0-1.0

//! The JOB ROLLOUT a timed-out execution settles, end to end over this plane's wire.
//!
//! `TIMED_OUT` is one of the three terminal statuses that are a FAILURE of a job
//! execution, and the SERVICE's own timer is what reaches it — no device reports it. So a
//! job created with `jobExecutionsRetryConfig` must hand the device a further attempt when
//! a deadline passes, and an `abortConfig` criterion naming that failure must stop the
//! rollout, exactly as both do for a failure a device reports through
//! `UpdateJobExecution`. These suites drive that through the HTTP surface a device agent
//! sees, for EVERY operation of this plane that materialises such a deadline.
//!
//! The job and its executions are seeded in the SHARED stores the IoT control plane's
//! `CreateJob` writes (a job's criteria live on the job record, `service_common::iot_jobs`),
//! because those stores are what this plane serves; the deadline is then put in the past on
//! the stored record, which is the state a live service reaches by waiting, so nothing here
//! sleeps or asserts on the wall clock.

use serde_json::{json, Value};
use service_common::iot_job_rollout::{
    AbortCriterion, RetryCriterion, FAILURE_TYPE_ALL, FAILURE_TYPE_FAILED, FAILURE_TYPE_TIMED_OUT,
};
use service_common::iot_jobs::{JOB_STATUS_CANCELED, JOB_STATUS_IN_PROGRESS};

use crate::support::{
    abort, attempts, error_code, job_ids, job_status, retry, seed_job,
    take_up_and_let_the_deadline_pass, Attempt, Emulator, COMMAND_ARN, JOB_DOCUMENT,
};

/// Which operation of this plane the row calls after the deadline has passed. Every one of
/// them materialises the `TIMED_OUT` transition the clock made due, so every one of them
/// settles what that transition owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Called {
    /// `UpdateJobExecution`: the device reports a status of its own, too late.
    Update,
    /// `GetPendingJobExecutions`: the device asks for its queue.
    Pending,
    /// `DescribeJobExecution`: the device reads the execution.
    Describe,
    /// `StartNextPendingJobExecution`: the device polls for work.
    StartNext,
    /// `StartCommandExecution`: a command is started on the device, whose admission
    /// check materialises the device's due deadlines through the same shared store.
    StartCommand,
}

impl Called {
    async fn call(self, emulator: &Emulator, thing: &str, job_id: &str) -> (u16, Value) {
        match self {
            Self::Update => {
                emulator
                    .update(thing, job_id, json!({"status": "SUCCEEDED"}))
                    .await
            }
            Self::Pending => emulator.pending(thing).await,
            Self::Describe => emulator.describe(thing, job_id, "").await,
            Self::StartNext => emulator.start_next(thing, json!({})).await,
            Self::StartCommand => {
                // A start is served only on a device the thing registry holds, which this
                // row's device is: what the row is about is the deadline the call
                // materialises, not the target.
                emulator.register_thing(thing);
                emulator
                    .start_command(
                        &format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}"),
                        COMMAND_ARN,
                        None,
                    )
                    .await
            }
        }
    }

    /// The execution a successful call of this operation ENQUEUED for the device on its
    /// own account, which is pending for it beside whatever the settlement requeued. Only
    /// a command start enqueues one; every other operation of this plane serves executions
    /// that already exist.
    fn own_pending_execution(self, answered: &Value) -> Option<String> {
        (self == Self::StartCommand)
            .then(|| answered["executionId"].as_str().unwrap_or_default().to_string())
    }
}

/// RULE: an execution the service's own timer carries to `TIMED_OUT` settles the job's
/// rollout exactly as a device-reported failure does — the retry criteria that cover that
/// failure hand the device a further attempt, and ones that do not leave the rollout alone
/// — whichever operation of this plane materialised the deadline.
#[tokio::test]
async fn a_passed_deadline_settles_the_jobs_retry_criteria_through_every_operation() {
    struct Row {
        case: &'static str,
        called: Called,
        retry: Vec<RetryCriterion>,
        /// The status the call itself answers with.
        expect_status: u16,
        /// The error code of that answer, for the rows that are refusals.
        expect_error: &'static str,
        /// The attempts the device must hold afterwards.
        expect_attempts: Vec<(i64, &'static str, i64)>,
    }
    // The rows span what the rule generalises over: which operation materialised the
    // deadline, and which failure type the job's retry criteria name — the failure itself,
    // every failure type (`ALL`), another failure type, and no criteria at all. The retry
    // counts run from one left to none left.
    let rows = vec![
        Row {
            case: "a device reporting SUCCEEDED too late, retried on TIMED_OUT",
            called: Called::Update,
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            // The report names the attempt the device was running, which the deadline
            // already finished: the conflict the model documents.
            expect_status: 409,
            expect_error: "InvalidStateTransitionException",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "a device asking for its queue, retried on ALL",
            called: Called::Pending,
            retry: vec![retry(FAILURE_TYPE_ALL, 2)],
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "a device reading the execution, retried on TIMED_OUT",
            called: Called::Describe,
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            // The further attempt is the execution that read resolves to, so the read is
            // answered rather than refused as terminal.
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "a device polling for work, retried on ALL",
            called: Called::StartNext,
            retry: vec![retry(FAILURE_TYPE_ALL, 1)],
            // The poll is handed the further attempt, which it starts.
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "IN_PROGRESS", 1)],
        },
        Row {
            case: "a job whose retries name another failure type",
            called: Called::Update,
            retry: vec![retry(FAILURE_TYPE_FAILED, 10)],
            expect_status: 409,
            expect_error: "InvalidStateTransitionException",
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
        Row {
            case: "a job whose retries are already spent",
            called: Called::Update,
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 0)],
            expect_status: 409,
            expect_error: "InvalidStateTransitionException",
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
        Row {
            case: "a job that configured no retries at all",
            called: Called::Pending,
            retry: Vec::new(),
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
        Row {
            case: "a command started on the device, retried on TIMED_OUT",
            called: Called::StartCommand,
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            // The start itself succeeds — the command execution it mints is the
            // device's, beside the further attempt its job owes it.
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "a command started on the device, retried on ALL",
            called: Called::StartCommand,
            retry: vec![retry(FAILURE_TYPE_ALL, 2)],
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "a command started on a device whose job configured no retries",
            called: Called::StartCommand,
            retry: Vec::new(),
            expect_status: 200,
            expect_error: "",
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let job_id = "fleet-reboot";
        let thing = "laser-1";
        seed_job(&emulator, job_id, &[thing], Vec::new(), row.retry);
        take_up_and_let_the_deadline_pass(&emulator, thing, job_id).await;

        let (status, body) = row.called.call(&emulator, thing, job_id).await;
        assert_eq!(
            status, row.expect_status,
            "case {case:?}: expected {} from {:?}, got {status} {body}",
            row.expect_status, row.called
        );
        assert_eq!(
            error_code(&body),
            row.expect_error,
            "case {case:?}: expected the error code {:?}, got {body}",
            row.expect_error
        );

        let held = attempts(&emulator, thing, job_id);
        let expected: Vec<Attempt> = row
            .expect_attempts
            .iter()
            .map(|(execution_number, status, retry_attempt)| Attempt {
                execution_number: *execution_number,
                status: (*status).to_string(),
                retry_attempt: *retry_attempt,
            })
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the device to hold {expected:?}, got {held:?}"
        );

        // The further attempt is work the device can read back through this plane: it is
        // listed as pending, with the job document the job was created with — beside any
        // execution the call itself enqueued on the device's account.
        let requeued = row.expect_attempts.len() > 1;
        let own = row.called.own_pending_execution(&body);
        let (status, listed) = emulator.pending(thing).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the pending list must be readable, got {status} {listed}"
        );
        let pending: Vec<String> = job_ids(&listed["queuedJobs"])
            .into_iter()
            .chain(job_ids(&listed["inProgressJobs"]))
            .collect();
        let mut expected_pending: Vec<String> = if requeued {
            vec![job_id.to_string()]
        } else {
            Vec::new()
        };
        expected_pending.extend(own);
        assert_eq!(
            pending, expected_pending,
            "case {case:?}: expected the pending jobs {expected_pending:?}, got {pending:?}"
        );
        if requeued {
            let (status, read) = emulator.describe(thing, job_id, "?includeJobDocument=true").await;
            assert_eq!(
                status, 200,
                "case {case:?}: the further attempt must be readable, got {status} {read}"
            );
            assert_eq!(
                read["execution"]["jobDocument"].as_str(),
                Some(JOB_DOCUMENT),
                "case {case:?}: expected the further attempt to carry the job document, got {read}"
            );
        }

        // The job itself is still rolling out: it configured no abort criteria.
        let job = job_status(&emulator, job_id);
        assert_eq!(
            job, JOB_STATUS_IN_PROGRESS,
            "case {case:?}: expected the job still rolling out, got {job:?}"
        );
    }
}

/// RULE: once the retries no longer cover it, a timed-out execution counts towards the
/// job's abort criteria, and a criterion whose threshold and minimum it satisfies cancels
/// the job together with every execution still waiting in another device's queue.
#[tokio::test]
async fn a_passed_deadline_fires_the_jobs_abort_criterion_and_stops_the_rollout() {
    struct Row {
        case: &'static str,
        /// Which operation of this plane materialises the passed deadline here.
        called: Called,
        /// The status that call itself answers with.
        expect_status: u16,
        abort: Vec<AbortCriterion>,
        retry: Vec<RetryCriterion>,
        expect_aborted: bool,
    }
    // The rows span the failure type a criterion names (the failure itself, every failure
    // type, another one), both of its bounds met and not met, a criterion whose failure
    // the retries still cover — which has not failed for the rollout yet — and which
    // operation of this plane materialised the deadline.
    let rows = vec![
        Row {
            case: "a criterion naming TIMED_OUT at half the fleet",
            called: Called::Update,
            expect_status: 409,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 50.0, 1)],
            retry: Vec::new(),
            expect_aborted: true,
        },
        Row {
            case: "a criterion naming every failure type at the maximum threshold",
            called: Called::Update,
            expect_status: 409,
            abort: vec![abort(FAILURE_TYPE_ALL, 100.0, 1)],
            retry: Vec::new(),
            expect_aborted: true,
        },
        Row {
            case: "a criterion naming another failure type",
            called: Called::Update,
            expect_status: 409,
            abort: vec![abort(FAILURE_TYPE_FAILED, 1.0, 1)],
            retry: Vec::new(),
            expect_aborted: false,
        },
        Row {
            case: "a criterion short of its minimum number of executed things",
            called: Called::Update,
            expect_status: 409,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 2)],
            retry: Vec::new(),
            expect_aborted: false,
        },
        Row {
            case: "a criterion whose failure the retries still cover",
            called: Called::Update,
            expect_status: 409,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 1)],
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            expect_aborted: false,
        },
        Row {
            case: "a command start materialising a criterion naming TIMED_OUT",
            called: Called::StartCommand,
            expect_status: 200,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 50.0, 1)],
            retry: Vec::new(),
            expect_aborted: true,
        },
        Row {
            case: "a command start materialising a criterion short of its minimum",
            called: Called::StartCommand,
            expect_status: 200,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 2)],
            retry: Vec::new(),
            expect_aborted: false,
        },
        Row {
            case: "a command start whose device's failure the retries still cover",
            called: Called::StartCommand,
            expect_status: 200,
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 1)],
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            expect_aborted: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let job_id = "fleet-reboot";
        let (first, second) = ("laser-1", "laser-2");
        seed_job(&emulator, job_id, &[first, second], row.abort, row.retry);
        take_up_and_let_the_deadline_pass(&emulator, first, job_id).await;

        // The second device has not been handed anything yet: its execution is still
        // waiting in its queue, which is what an abort takes away.
        let (status, body) = row.called.call(&emulator, first, job_id).await;
        assert_eq!(
            status, row.expect_status,
            "case {case:?}: expected {} from {:?} once the deadline finished the attempt, got \
             {status} {body}",
            row.expect_status, row.called
        );

        let job = job_status(&emulator, job_id);
        let expected_job = if row.expect_aborted {
            JOB_STATUS_CANCELED
        } else {
            JOB_STATUS_IN_PROGRESS
        };
        assert_eq!(
            job, expected_job,
            "case {case:?}: expected the job in {expected_job}, got {job:?}"
        );

        // The other device's queued execution is cancelled with the job, so its pending
        // list is empty — no further device is handed the work.
        let (status, listed) = emulator.pending(second).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the other device's list must be readable, got {status} {listed}"
        );
        let queued = job_ids(&listed["queuedJobs"]);
        let expected_queued: Vec<String> = if row.expect_aborted {
            Vec::new()
        } else {
            vec![job_id.to_string()]
        };
        assert_eq!(
            queued, expected_queued,
            "case {case:?}: expected the other device's queue {expected_queued:?}, got {queued:?}"
        );

        let sibling = attempts(&emulator, second, job_id);
        let expected_sibling = if row.expect_aborted {
            "CANCELED"
        } else {
            "QUEUED"
        };
        assert_eq!(
            sibling,
            vec![Attempt {
                execution_number: 1,
                status: expected_sibling.to_string(),
                retry_attempt: 0,
            }],
            "case {case:?}: expected the other device's execution in {expected_sibling}, got \
             {sibling:?}"
        );
    }
}

/// RULE: the settlement a passed deadline owes is made exactly ONCE — a second call that
/// materialises nothing new hands the device no further attempt and weighs no criterion
/// again.
#[tokio::test]
async fn the_settlement_a_passed_deadline_owes_is_made_once() {
    let emulator = Emulator::new();
    let job_id = "fleet-reboot";
    let thing = "laser-1";
    seed_job(
        &emulator,
        job_id,
        &[thing],
        vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 1)],
        vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
    );
    take_up_and_let_the_deadline_pass(&emulator, thing, job_id).await;

    for round in 0..3 {
        let (status, body) = emulator.pending(thing).await;
        assert_eq!(
            status, 200,
            "round {round}: the pending list must be readable, got {status} {body}"
        );
        let held = attempts(&emulator, thing, job_id);
        assert_eq!(
            held,
            vec![
                Attempt {
                    execution_number: 1,
                    status: "TIMED_OUT".to_string(),
                    retry_attempt: 0,
                },
                Attempt {
                    execution_number: 2,
                    status: "QUEUED".to_string(),
                    retry_attempt: 1,
                },
            ],
            "round {round}: expected exactly one further attempt however many calls were made, \
             got {held:?}"
        );
        let job = job_status(&emulator, job_id);
        assert_eq!(
            job, JOB_STATUS_IN_PROGRESS,
            "round {round}: the retried failure counts towards no abort yet, got {job:?}"
        );
    }
}
