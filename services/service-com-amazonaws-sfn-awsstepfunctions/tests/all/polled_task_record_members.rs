// SPDX-License-Identifier: CC0-1.0

//! Which members this service's CloudTrail records withhold, operation by operation.
//!
//! RULE: which members a record withholds is the SERVING API's own, per operation, and not
//! the model's `@sensitive` set: a call's own workflow data — the input a state was handed,
//! the output it produced, the text of a definition, the failure a caller reported — is
//! withheld wherever it appears, while the `taskToken` a worker's poll ANSWERS is reported,
//! because it names the task that poll handed out and is what a reader of the trail
//! correlates the record with. A `taskToken` a caller SENT is withheld, as every other value
//! a caller sends that the serving API declares sensitive is.
//!
//! The rows span what the rule generalises over rather than the one call a recording made:
//! the operation (a worker's poll, the three `SendTask*` replies that carry a token they were
//! given, the starts that carry a run's payload, the creates that carry a definition, and a
//! read that carries none of it), the member, and which of the two answers the record gives
//! for it.
//!
//! The end-to-end leg — the record a LOGGING trail really delivers for a poll, read back out
//! of the object store — needs CloudTrail and Amazon S3 mounted beside this service and lives
//! with the trail:
//! `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/trail_log_file_delivery_of_activity_data_events.rs`.

use std::sync::Arc;

use service_com_amazonaws_sfn_awsstepfunctions::service::management_events::{
    StepFunctionsAudit, SENSITIVE_MEMBERS,
};
use service_common::audited_operation::AuditedService;

/// What a record says about one member of one operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorded {
    /// The value is replaced by CloudTrail's redaction literal.
    Withheld,
    /// The value is reported as the call carried or answered it.
    Reported,
}

/// The recorder this service contributes to every record, built over the shared engine the
/// service itself is built from.
fn recorder() -> StepFunctionsAudit<::engine::InMemoryEngine> {
    StepFunctionsAudit::new(Arc::new(::engine::InMemoryEngine::new()))
}

/// RULE: the members a record withholds are stated per OPERATION, and the one value this
/// service reports rather than withholds is the token a worker's poll was answered with.
#[test]
fn a_records_withheld_members_are_the_serving_operations_own() {
    let recorder = recorder();
    // (case, the operation, the member, what its record says about it)
    let rows: &[(&str, &str, &str, Recorded)] = &[
        (
            "the token a worker's poll ANSWERED, which names the task it handed out",
            "GetActivityTask",
            "taskToken",
            Recorded::Reported,
        ),
        (
            "the work that same poll handed the worker",
            "GetActivityTask",
            "input",
            Recorded::Withheld,
        ),
        (
            "a token a success reply CARRIES, which it was given",
            "SendTaskSuccess",
            "taskToken",
            Recorded::Withheld,
        ),
        (
            "the output that reply reported",
            "SendTaskSuccess",
            "output",
            Recorded::Withheld,
        ),
        (
            "a token a failure reply carries",
            "SendTaskFailure",
            "taskToken",
            Recorded::Withheld,
        ),
        (
            "the cause that reply named",
            "SendTaskFailure",
            "cause",
            Recorded::Withheld,
        ),
        (
            "a token a heartbeat carries",
            "SendTaskHeartbeat",
            "taskToken",
            Recorded::Withheld,
        ),
        (
            "the payload an asynchronous start carries",
            "StartExecution",
            "input",
            Recorded::Withheld,
        ),
        (
            "the payload the synchronous data plane carries",
            "StartSyncExecution",
            "input",
            Recorded::Withheld,
        ),
        (
            "the Amazon States Language text a create carries",
            "CreateStateMachine",
            "definition",
            Recorded::Withheld,
        ),
        (
            "the activity a poll addressed, which is no sensitive value anywhere",
            "GetActivityTask",
            "activityArn",
            Recorded::Reported,
        ),
        (
            "the worker a poll named",
            "GetActivityTask",
            "workerName",
            Recorded::Reported,
        ),
        (
            "the activity a read addressed",
            "DescribeActivity",
            "activityArn",
            Recorded::Reported,
        ),
    ];
    for (case, operation, member, expected) in rows {
        let withheld = recorder.withheld_from(operation);
        let actual = match withheld.redacted.contains(member) {
            true => Recorded::Withheld,
            false => Recorded::Reported,
        };
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {operation}.{member} {expected:?}, got {actual:?} for \
             {:?}",
            withheld.redacted
        );
        assert!(
            withheld.omitted.is_empty(),
            "case {case:?}: this service's records redact a withheld member rather than \
             leaving it out, got {:?}",
            withheld.omitted
        );
    }
}

/// RULE: the one record of this service that reports what the call ANSWERED is a worker's
/// poll — the token it hands out; the synchronous data plane answers the run's own output,
/// which is the state machine's contents and is reported nowhere.
#[test]
fn only_a_workers_poll_records_what_its_call_answered() {
    let recorder = recorder();
    // (case, the operation, whether its data-event record reports what it answered)
    let rows: &[(&str, &str, bool)] = &[
        ("a worker's poll", "GetActivityTask", true),
        ("the synchronous data plane", "StartSyncExecution", false),
        ("a control-plane start", "StartExecution", false),
        ("a worker's reply", "SendTaskSuccess", false),
        ("a read", "DescribeActivity", false),
    ];
    for (case, operation, expected) in rows {
        let actual = recorder.records_data_event_answer(operation);
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {operation} to record its answer = {expected}, got \
             {actual}"
        );
    }
}

/// RULE: withholding a member is still stated ONCE for the service — the set every record
/// but a poll's own is held to is the service's whole set, so a member added to it is
/// withheld from every one of those records without a second list being edited.
#[test]
fn every_other_operation_is_held_to_the_services_whole_set() {
    let recorder = recorder();
    for operation in [
        "SendTaskSuccess",
        "StartExecution",
        "StartSyncExecution",
        "CreateStateMachine",
        "TestState",
        "DescribeExecution",
    ] {
        let withheld = recorder.withheld_from(operation);
        assert_eq!(
            withheld.redacted, SENSITIVE_MEMBERS,
            "case {operation:?}: expected the service's whole withheld set, got {:?}",
            withheld.redacted
        );
    }
}
