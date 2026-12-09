// SPDX-License-Identifier: CC0-1.0

//! What an operation's `OperationStatus` means for its milestones, read over the wire
//! through `ListOperationEvents`.
//!
//! RULE under test: every milestone an operation record reports reads that record's
//! `OperationStatus` the SAME way — a record that carried its work out reports
//! `COMPLETED`, a record that ended without carrying it out reports `FAILED` explained by
//! what the record explains its status with, and a record still running reports
//! `IN_PROGRESS` with nothing to explain — whether the milestone is the operation's own
//! terminal one or that of another resource the operation acted on.
//!
//! The rows span every `OperationStatus` the model declares
//! (`service_com_amazonaws_ssmsap_ssmsap::ops::types::OPERATION_STATUS_VALUES`, asserted
//! below to be covered) and, for a status settled either way, whether the record holds a
//! `StatusMessage` at all — a milestone of work that was carried out explains itself, so
//! it reports none — and each row drives ONE listing that reports both kinds of
//! milestone for the same record, so a reading of a status that held for one kind and not
//! the other fails here.
//!
//! Each row's record is filed by a real call and then placed at the status the row is
//! about, with the resource acted on besides the application the call named placed on it
//! too: no API of this service files an operation that ends in `ERROR`, and the record
//! that reaches another resource is filed by a stop whose shutdown needs the service that
//! OWNS an Amazon EC2 instance mounted beside this one — which is where that record is
//! produced for real (`tests/all/operation_event_resources.rs`), while the rows here are
//! about the one reading of a status those milestones share. Everything asserted goes
//! over the wire.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::OPERATION_STATUS_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    OperationTarget, OPERATION_EVENT_RESOURCE_TYPE_EC2_INSTANCE, OPERATION_EVENT_STATUS_COMPLETED,
    OPERATION_EVENT_STATUS_FAILED, OPERATION_EVENT_STATUS_IN_PROGRESS, OPERATION_STATUS_ERROR,
    OPERATION_STATUS_INPROGRESS, OPERATION_STATUS_SUCCESS,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::configuration_checks::{field, string_field};

/// The id of the resource a row's operation acted on besides the application the call
/// named: an Amazon EC2 instance, the one kind of such resource this service reaches.
const TARGET_INSTANCE: &str = "i-0123456789abcdef0";

/// What the operation asked of that instance, worded the way the operation that reaches
/// one words it.
fn target_description() -> String {
    format!("Stop the EC2 instance {TARGET_INSTANCE}")
}

/// How far ahead the terminal status of a row whose record is still running is pushed:
/// generously beyond anything this test does, so the row is about the status the record
/// HOLDS and never about how fast the host ran.
const WELL_BEYOND_THE_TEST: Duration = Duration::from_secs(3600);

/// One row: the `OperationStatus` a record holds, and the `OperationEventStatus` every
/// milestone of that record must then report.
#[derive(Debug)]
struct Row {
    /// The application this row registers, so no row's record is another's.
    application: &'static str,
    /// The `OperationStatus` the row's record holds: one of the model's `OperationStatus`
    /// values.
    status: &'static str,
    /// What the record explains that status with, absent for a status that explains
    /// itself.
    status_message: Option<&'static str>,
    /// The `OperationEventStatus` both the milestone of the resource acted on and the
    /// operation's own milestone must carry for that status.
    event_status: &'static str,
    /// Whether the record has reached a terminal milestone of its own, which only a
    /// record the clock has settled has.
    terminal: bool,
}

/// Every `OperationStatus` a record can hold, and what it means for a milestone.
fn rows() -> Vec<Row> {
    vec![
        Row {
            application: "HDB-MILESTONE-RUNNING",
            status: OPERATION_STATUS_INPROGRESS,
            status_message: None,
            event_status: OPERATION_EVENT_STATUS_IN_PROGRESS,
            terminal: false,
        },
        Row {
            application: "HDB-MILESTONE-SUCCESS",
            status: OPERATION_STATUS_SUCCESS,
            status_message: None,
            event_status: OPERATION_EVENT_STATUS_COMPLETED,
            terminal: true,
        },
        Row {
            // A record that carried its work out AND holds a `StatusMessage`: the
            // milestone of the resource acted on is work that was carried out, which
            // explains itself, so it reports no message, while the operation's own
            // milestone carries whatever the record explains its status with.
            application: "HDB-MILESTONE-SUCCESS-EXPLAINED",
            status: OPERATION_STATUS_SUCCESS,
            status_message: Some("the work was carried out"),
            event_status: OPERATION_EVENT_STATUS_COMPLETED,
            terminal: true,
        },
        Row {
            application: "HDB-MILESTONE-ERROR",
            status: OPERATION_STATUS_ERROR,
            status_message: Some("the emulated work did not complete"),
            event_status: OPERATION_EVENT_STATUS_FAILED,
            terminal: true,
        },
    ]
}

/// The ARN of the resource one event names.
fn resource_arn(event: &Value) -> String {
    field(event, "Resource")
        .and_then(|resource| resource.get("ResourceArn"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The ARN of the instance a row's operation acted on, in the one form this target
/// states an Amazon EC2 instance milestone's ARN in
/// ([`crate::operation_event_resources::expected_instance_arn`]).
fn target_arn() -> String {
    crate::operation_event_resources::expected_instance_arn(TARGET_INSTANCE)
}

/// Register `application` and answer the `OperationId` the registration filed.
async fn file_operation(emulator: &Emulator, application: &str) -> String {
    let reply = emulator
        .send("/register-application", valid_registration(application, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {application}: expected 200 from RegisterApplication, got {reply:?}"
    );
    reply
        .member("OperationId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {application}: expected an OperationId, got {reply:?}"))
        .to_string()
}

/// The `OperationEvents` `ListOperationEvents` reports for `operation_id`, in the order it
/// reported them.
async fn events(emulator: &Emulator, case: &str, operation_id: &str) -> Vec<Value> {
    let reply = emulator
        .send("/list-operation-events", json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case}: expected 200 from ListOperationEvents, got {reply:?}"
    );
    reply
        .member("OperationEvents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: expected OperationEvents, got {reply:?}"))
}

/// Both the milestone of the resource an operation acted on and the operation's own
/// milestone report the record's status by the one reading of it.
#[tokio::test]
async fn every_milestone_of_a_record_reports_its_status_the_same_way() {
    let rows = rows();
    // The rows between them hold every `OperationStatus` the model declares.
    let covered: BTreeSet<&str> = rows.iter().map(|row| row.status).collect();
    let declared: BTreeSet<&str> = OPERATION_STATUS_VALUES.iter().copied().collect();
    assert_eq!(
        covered, declared,
        "the rows must hold every OperationStatus the model declares, they hold {covered:?}"
    );

    for row in &rows {
        let case = format!("{row:?}");
        let emulator = Emulator::new();
        let operation_id = file_operation(&emulator, row.application).await;

        let placed_at = SystemTime::now();
        emulator.with_state(|state| {
            let record = state
                .region_entry(REGION)
                .operations
                .get_mut(&operation_id)
                .expect("the operation the registration just filed");
            record.status = row.status.to_string();
            record.status_message = row.status_message.map(str::to_string);
            if row.terminal {
                record.end_time = Some(placed_at);
                record.last_updated_time = placed_at;
            } else {
                // Nothing the clock owes this record falls due while the row is read, so
                // the record stays at the status the row placed on it.
                record.terminal_due_at = placed_at + WELL_BEYOND_THE_TEST;
            }
            record.targets.push(OperationTarget {
                resource_id: TARGET_INSTANCE.to_string(),
                resource_arn: target_arn(),
                resource_type: OPERATION_EVENT_RESOURCE_TYPE_EC2_INSTANCE.to_string(),
                description: target_description(),
                asked_at: record.start_time,
                refusal: None,
            });
        });

        let reported = events(&emulator, &case, &operation_id).await;
        // The milestones read oldest first: the start of the operation's own work, then
        // the resource it acted on, then — once it has settled — its own terminal
        // milestone.
        let expected_count = if row.terminal { 3 } else { 2 };
        assert_eq!(
            reported.len(),
            expected_count,
            "case {case}: expected {expected_count} milestones, got {reported:?}"
        );
        let acted_on = &reported[1];
        assert_eq!(
            resource_arn(acted_on),
            target_arn(),
            "case {case}: the second milestone is the resource acted on, got {reported:?}"
        );
        assert_eq!(
            string_field(acted_on, "Description"),
            target_description(),
            "case {case}: that milestone says what was asked of the resource, got {acted_on:?}"
        );
        let own = if row.terminal {
            reported.last().expect("a settled record reports milestones")
        } else {
            &reported[0]
        };

        assert_eq!(
            string_field(acted_on, "Status"),
            row.event_status,
            "case {case}: expected the resource's milestone to report the record's status, \
             got {acted_on:?}"
        );
        assert_eq!(
            string_field(own, "Status"),
            row.event_status,
            "case {case}: expected the operation's own milestone to report the same status, \
             got {own:?}"
        );
        assert_eq!(
            string_field(acted_on, "Status"),
            string_field(own, "Status"),
            "case {case}: the milestones of one record must agree about its status, got \
             {reported:?}"
        );

        // What each milestone explains its status with. The milestone of the resource
        // acted on reports the record's explanation of a status that is not a success
        // — work that was carried out explains itself — while the operation's own
        // terminal milestone reports whatever the record explains its status with, and
        // the start of its work has nothing to explain yet.
        let expected_acted_on_message = row
            .status_message
            .filter(|_| row.event_status == OPERATION_EVENT_STATUS_FAILED)
            .unwrap_or_default();
        let expected_own_message = if row.terminal {
            row.status_message.unwrap_or_default()
        } else {
            ""
        };
        for (which, event, expected) in [
            ("the resource's", acted_on, expected_acted_on_message),
            ("the operation's own", own, expected_own_message),
        ] {
            assert_eq!(
                string_field(event, "StatusMessage"),
                expected,
                "case {case}: expected {which} milestone to explain its status with \
                 {expected:?}, got {event:?}"
            );
        }
    }
}
