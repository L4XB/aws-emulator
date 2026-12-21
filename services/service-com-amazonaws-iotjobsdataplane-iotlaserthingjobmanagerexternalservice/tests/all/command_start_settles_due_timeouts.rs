// SPDX-License-Identifier: CC0-1.0

//! What a `StartCommandExecution` SETTLES, as distinct from what it enqueues.
//!
//! The service's own timer is what carries a job execution to `TIMED_OUT`, and that
//! terminal FAILURE falls due at the instant the deadline passes — whatever any client
//! does afterwards. So the job's `jobExecutionsRetryConfig` and `abortConfig` are owed at
//! that same instant: the further attempt a retry criterion hands back, the announcement on
//! the device's reserved `jobs/notify-next` topic that it is owed work again, and the
//! cancellation an abort criterion makes of the job and of the executions queued on the
//! other devices.
//!
//! These suites drive that through `StartCommandExecution`, whose own admission check
//! materialises the device's due deadlines, over the two dimensions the sibling suite
//! `timed_out_execution_settles_the_rollout` does not span: what the START ITSELF is
//! answered with (the settlement is the clock's, so a start the service REFUSES on the
//! caller's side owes it exactly as a start it serves does), and WHICH device the deadline
//! passed on (the clock owes every device's, not only the one the start names).
//!
//! Nothing here sleeps or asserts on the wall clock: the deadline is put in the past on the
//! stored record, the state a live service reaches by waiting.

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::mqtt_jobs::notify_next_topic;
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::iot_commands::CommandFacts;
use service_common::iot_job_rollout::FAILURE_TYPE_TIMED_OUT;
use service_common::iot_jobs::{JOB_STATUS_CANCELED, JOB_STATUS_IN_PROGRESS};

use crate::support::{
    abort, attempts, error_code, job_status, retry, seed_job, take_up_and_let_the_deadline_pass,
    Attempt, Emulator, COMMAND_ARN,
};

/// A command the shared index was never asked to register, so no execution can be started
/// from it — the refusal `StartCommandExecution` answers an unknown `commandArn` with.
const ABSENT_COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/never-created";

/// A command the control plane DEPRECATED: it still exists, but it is not one new
/// executions may be created from.
const DEPRECATED_COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/retired";

/// A command created with a literal, STATIC payload, which no per-execution parameter can
/// be substituted into.
const STATIC_COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/fixed";

/// An emulator whose shared command index holds the three commands these rows name — the
/// one a start is served for, the deprecated one and the static-payload one.
fn emulator() -> Emulator {
    Emulator::with_commands(&[
        (COMMAND_ARN, CommandFacts::default()),
        (
            DEPRECATED_COMMAND_ARN,
            CommandFacts {
                deprecated: true,
                ..CommandFacts::default()
            },
        ),
        (
            STATIC_COMMAND_ARN,
            CommandFacts {
                static_payload: true,
                ..CommandFacts::default()
            },
        ),
    ])
}

/// The `targetArn` of a device, as `StartCommandExecution` documents it.
fn target_of(thing: &str) -> String {
    format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}")
}

/// The attempts a row expects, from `(executionNumber, status, retryAttempt)` triples.
fn expected_attempts(expected: &[(i64, &str, i64)]) -> Vec<Attempt> {
    expected
        .iter()
        .map(|(execution_number, status, retry_attempt)| Attempt {
            execution_number: *execution_number,
            status: (*status).to_string(),
            retry_attempt: *retry_attempt,
        })
        .collect()
}

/// The announcement of the device's next pending execution, as these suites read it: the
/// topic it arrived on and the `jobId`/`executionNumber`/`status` it named.
fn announced(published: &(String, Value)) -> (String, Value, Value, Value) {
    let (topic, message) = published;
    let execution = &message["execution"];
    (
        topic.clone(),
        execution["jobId"].clone(),
        execution["executionNumber"].clone(),
        execution["status"].clone(),
    )
}

/// RULE: a `TIMED_OUT` transition the clock has already made due settles the job's
/// `jobExecutionsRetryConfig` at that instant — the device is handed the further attempt
/// and told about it on its own `jobs/notify-next` topic — whether the call that
/// materialised the deadline was served or refused on the caller's side, because the
/// settlement is the clock's and not the request's.
#[tokio::test]
async fn a_command_start_settles_the_retry_whether_it_is_served_or_refused() {
    struct Row {
        case: &'static str,
        /// The command the start names, which decides how the start itself is answered.
        command_arn: &'static str,
        /// The `parameters` the start carries, for the row whose refusal is about them.
        parameters: Option<Value>,
        /// Whether the device the start targets is one the thing registry holds — false
        /// for the row whose refusal is that it is not.
        target_registered: bool,
        expect_status: u16,
        /// The error code of that answer, empty for the row that is served.
        expect_error: &'static str,
        /// How many announcements the device is sent: the settlement's for every row, plus
        /// the one the served start makes for the command execution it enqueued.
        expect_announcements: usize,
    }
    // The rows span what the start is answered with: served, and each refusal this
    // operation makes AFTER the deadlines were materialised — a command that does not
    // exist, one the control plane deprecated, parameters supplied against a static
    // payload, and a target the thing registry does not hold. (Source:
    // `smithy_query(query="operation", operation="StartCommandExecution")`, whose
    // `ValidationException` is how this operation declines a request for what it says and
    // whose `ResourceNotFoundException` is how it declines one naming a device the account
    // does not hold.)
    let rows = vec![
        Row {
            case: "a start the service serves",
            command_arn: COMMAND_ARN,
            parameters: None,
            target_registered: true,
            expect_status: 200,
            expect_error: "",
            expect_announcements: 2,
        },
        Row {
            case: "a start naming a command that does not exist",
            command_arn: ABSENT_COMMAND_ARN,
            parameters: None,
            target_registered: true,
            expect_status: 400,
            expect_error: "ValidationException",
            expect_announcements: 1,
        },
        Row {
            case: "a start naming a command the control plane deprecated",
            command_arn: DEPRECATED_COMMAND_ARN,
            parameters: None,
            target_registered: true,
            expect_status: 400,
            expect_error: "ValidationException",
            expect_announcements: 1,
        },
        Row {
            case: "a start supplying parameters against a static payload",
            command_arn: STATIC_COMMAND_ARN,
            parameters: Some(json!({"mode": {"S": "pulse"}})),
            target_registered: true,
            expect_status: 400,
            expect_error: "ValidationException",
            expect_announcements: 1,
        },
        Row {
            case: "a start naming a device the thing registry does not hold",
            command_arn: COMMAND_ARN,
            parameters: None,
            target_registered: false,
            expect_status: 404,
            expect_error: "ResourceNotFoundException",
            expect_announcements: 1,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = emulator();
        let job_id = "fleet-reboot";
        let thing = "laser-1";
        seed_job(
            &emulator,
            job_id,
            &[thing],
            Vec::new(),
            vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
        );
        emulator.subscribe_to_announcements(thing);
        if row.target_registered {
            emulator.register_thing(thing);
        }
        take_up_and_let_the_deadline_pass(&emulator, thing, job_id).await;
        let handed_out = emulator.announcements(thing);
        assert!(
            handed_out.is_empty(),
            "case {case:?}: handing the work OUT enqueues nothing, so it announces nothing, \
             got {handed_out:?}"
        );

        let (status, body) = emulator
            .start_command(&target_of(thing), row.command_arn, row.parameters.as_ref())
            .await;
        assert_eq!(
            status, row.expect_status,
            "case {case:?}: expected {} from the start, got {status} {body}",
            row.expect_status
        );
        assert_eq!(
            error_code(&body),
            row.expect_error,
            "case {case:?}: expected the error code {:?}, got {body}",
            row.expect_error
        );

        // The deadline finished the attempt the device was running, and the retry
        // criterion handed it a further one — the settlement the start owed.
        let held = attempts(&emulator, thing, job_id);
        let expected = expected_attempts(&[(1, "TIMED_OUT", 0), (2, "QUEUED", 1)]);
        assert_eq!(
            held, expected,
            "case {case:?}: expected the device to hold {expected:?}, got {held:?}"
        );

        // The device is TOLD it is owed work again, on its own reserved topic — the first
        // announcement, because the settlement is made before the start enqueues anything
        // of its own.
        let published = emulator.announcements(thing);
        assert_eq!(
            published.len(),
            row.expect_announcements,
            "case {case:?}: expected {} announcement(s), got {published:?}",
            row.expect_announcements
        );
        let first = announced(&published[0]);
        assert_eq!(
            first,
            (
                notify_next_topic(thing),
                json!(job_id),
                json!(2),
                json!("QUEUED"),
            ),
            "case {case:?}: expected the further attempt announced on the device's \
             notify-next topic, got {published:?}"
        );

        // The further attempt is work the device can read back through this plane, with
        // the document the job was created with.
        let (status, read) = emulator
            .describe(thing, job_id, "?includeJobDocument=true")
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the further attempt must be readable, got {status} {read}"
        );
        assert_eq!(
            read["execution"]["executionNumber"],
            json!(2),
            "case {case:?}: expected the further attempt, got {read}"
        );

        // The job itself is still rolling out: it configured no abort criteria.
        let job = job_status(&emulator, job_id);
        assert_eq!(
            job, JOB_STATUS_IN_PROGRESS,
            "case {case:?}: expected the job still rolling out, got {job:?}"
        );
    }
}

/// RULE, the other half of the same settlement: once no retry covers it, the timed-out
/// execution counts towards the job's `abortConfig`, and a criterion whose threshold and
/// minimum it satisfies cancels the job and every execution still queued on another device
/// — again whatever the call that materialised the deadline was answered with.
#[tokio::test]
async fn a_refused_command_start_fires_the_abort_criterion_it_materialised() {
    struct Row {
        case: &'static str,
        command_arn: &'static str,
        expect_status: u16,
        /// The criterion's bounds: the percentage of the fleet it fires at and the fewest
        /// devices that must have run the job before it is weighed at all.
        threshold: f64,
        minimum: i64,
        expect_aborted: bool,
    }
    // The rows span both bounds of a criterion naming this failure — met and short of the
    // minimum — under a start the service refuses, beside the served start the sibling
    // suite covers.
    let rows = vec![
        Row {
            case: "a start naming a command that does not exist, criterion met",
            command_arn: ABSENT_COMMAND_ARN,
            expect_status: 400,
            threshold: 50.0,
            minimum: 1,
            expect_aborted: true,
        },
        Row {
            case: "a start naming a deprecated command, criterion met",
            command_arn: DEPRECATED_COMMAND_ARN,
            expect_status: 400,
            threshold: 100.0,
            minimum: 1,
            expect_aborted: true,
        },
        Row {
            case: "a start naming a command that does not exist, criterion short of its \
                   minimum",
            command_arn: ABSENT_COMMAND_ARN,
            expect_status: 400,
            threshold: 1.0,
            minimum: 2,
            expect_aborted: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = emulator();
        let job_id = "fleet-reboot";
        let (first, second) = ("laser-1", "laser-2");
        seed_job(
            &emulator,
            job_id,
            &[first, second],
            vec![abort(FAILURE_TYPE_TIMED_OUT, row.threshold, row.minimum)],
            Vec::new(),
        );
        take_up_and_let_the_deadline_pass(&emulator, first, job_id).await;

        let (status, body) = emulator
            .start_command(&target_of(first), row.command_arn, None)
            .await;
        assert_eq!(
            status, row.expect_status,
            "case {case:?}: expected {} from the start, got {status} {body}",
            row.expect_status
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

        // The other device's execution was still waiting in its queue, which is what an
        // abort takes away.
        let sibling = attempts(&emulator, second, job_id);
        let expected_sibling = if row.expect_aborted {
            "CANCELED"
        } else {
            "QUEUED"
        };
        assert_eq!(
            sibling,
            expected_attempts(&[(1, expected_sibling, 0)]),
            "case {case:?}: expected the other device's execution in {expected_sibling}, \
             got {sibling:?}"
        );
    }
}

/// RULE: the transitions a start materialises are every device's that the clock has made
/// due, not only those of the device the start names — so a command started on one device
/// settles the rollout a deadline on ANOTHER device made due, and that other device is the
/// one told it is owed work again.
#[tokio::test]
async fn a_command_start_settles_a_deadline_that_passed_on_another_device() {
    let emulator = emulator();
    let job_id = "fleet-reboot";
    // The device whose deadline passed, and the unrelated device the command is started on.
    let (timed_out, started_on) = ("laser-1", "laser-2");
    seed_job(
        &emulator,
        job_id,
        &[timed_out],
        Vec::new(),
        vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
    );
    emulator.subscribe_to_announcements(timed_out);
    emulator.subscribe_to_announcements(started_on);
    emulator.register_thing(started_on);
    take_up_and_let_the_deadline_pass(&emulator, timed_out, job_id).await;
    let drained = emulator.announcements(timed_out);
    assert!(
        drained.is_empty(),
        "handing the work OUT announces nothing, got {drained:?}"
    );

    let (status, body) = emulator
        .start_command(&target_of(started_on), COMMAND_ARN, None)
        .await;
    assert_eq!(
        status, 200,
        "the start on the other device must be served, got {status} {body}"
    );

    let held = attempts(&emulator, timed_out, job_id);
    let expected = expected_attempts(&[(1, "TIMED_OUT", 0), (2, "QUEUED", 1)]);
    assert_eq!(
        held, expected,
        "the device whose deadline passed must hold {expected:?}, got {held:?}"
    );

    let published = emulator.announcements(timed_out);
    assert_eq!(
        published.len(),
        1,
        "the device whose deadline passed is told once that it is owed work again, \
         got {published:?}"
    );
    assert_eq!(
        announced(&published[0]),
        (
            notify_next_topic(timed_out),
            json!(job_id),
            json!(2),
            json!("QUEUED"),
        ),
        "expected the further attempt announced on that device's own notify-next topic, \
         got {published:?}"
    );

    // The device the start NAMED is told about its own command execution and about nothing
    // of the other device's work.
    let own = emulator.announcements(started_on);
    assert_eq!(
        own.len(),
        1,
        "the device the start named is told about its own command execution only, got {own:?}"
    );
    let execution_id = body["executionId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected an executionId, got {body}"));
    assert_eq!(
        announced(&own[0]),
        (
            notify_next_topic(started_on),
            json!(execution_id),
            json!(1),
            json!("QUEUED"),
        ),
        "expected the command execution announced on the named device's topic, got {own:?}"
    );
}
