// SPDX-License-Identifier: CC0-1.0

//! Which CLASS of CloudTrail event each call of this service is recorded as, driven over the
//! real `restJson1` surface.
//!
//! The rule these cases assert is not "this one call is missing from one log": CloudTrail
//! classes an account's API calls in two, and the two reach different readers. A call that
//! ADMINISTERS the account's resources — the lifecycle of a workflow definition and of a
//! workflow run — or ENUMERATES what they hold is a management event, recorded in the
//! account's event history (the store `LookupEvents` reports) under the very request id the
//! caller was answered with, whether it was answered or refused. A call that writes into the
//! CONTENTS of one workflow run — opening a session inside it, creating an act in that
//! session, advancing one or recording its outcome — is a DATA event, which is never event
//! history: its only sink is the bucket of each trail whose selectors admit it.
//!
//! So the table below spans the whole surface of this service rather than the one call the
//! classification was noticed on: every operation, both outcomes of the ones a case can
//! refuse, and a row per level of the resource chain.

use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::data_events::is_data_event;
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::management_events::EVENT_SOURCE;
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::workflow_lifecycle::{text, Emulator};

/// The definition this suite builds its chain under.
const DEFINITION: &str = "audit-classification";

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The header this protocol reports the id of the request a response answers in, which an SDK
/// surfaces as `ResponseMetadata.RequestId`.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The `eventCategory` CloudTrail stamps on a control-plane call's record.
const MANAGEMENT: &str = "Management";

/// A well-formed `UuidString`
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) nothing was minted for.
const ABSENT_UUID: &str = "00000000-0000-4000-8000-000000000000";

/// Every record in the account's shared event history, as the CloudTrail event document a
/// lookup reports.
fn event_history(emulator: &Emulator) -> Vec<Value> {
    let log = emulator.engine().state::<ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// A string member of a record.
fn at(event: &Value, pointer: &str) -> Option<String> {
    event
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// What one call answered, and what event history holds for it.
struct Served {
    /// The response body.
    body: Value,
    /// The id the caller was answered under.
    request_id: String,
    /// The records event history gained while the call was served.
    recorded: Vec<Value>,
}

/// Serve one call of `operation` and read what event history gained for it.
async fn serve(
    emulator: &Emulator,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected_status: u16,
) -> Served {
    let before = event_history(emulator).len();
    let (status, headers, body) = emulator.call_reported(method, path, body).await;
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {status} {body}"
    );
    let request_id = headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_else(|| panic!("case {case:?}: every response names the request it answered"))
        .to_string();
    let recorded: Vec<Value> = event_history(emulator)
        .into_iter()
        .skip(before)
        .collect();
    Served {
        body,
        request_id,
        recorded,
    }
}

/// What CloudTrail records a call as, stated by the case rather than read off the
/// implementation: a MANAGEMENT event, recorded in event history, or a DATA event, which is
/// never event history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Management {
        /// The event's `readOnly`: whether the call only reported state.
        read_only: bool,
    },
    Data,
}

/// Assert the class the call of `operation` was recorded as: a management event is ONE record
/// in event history naming the request the caller was answered under, and a data event is no
/// record there at all.
fn recorded_as(case: &str, operation: &str, served: &Served, expected: Class) {
    let Class::Management { read_only } = expected else {
        assert!(
            served.recorded.is_empty(),
            "case {case:?}: a data event never reaches event history, got {:?}",
            served.recorded
        );
        // The catalog the routing table is built from agrees with the case: the one is what
        // routes the call, the other is what this suite expects of it.
        assert!(
            is_data_event(operation),
            "case {case:?}: expected {operation} to be cataloged as a data event"
        );
        return;
    };
    assert!(
        !is_data_event(operation),
        "case {case:?}: expected {operation} to be cataloged as a management event"
    );
    assert_eq!(
        served.recorded.len(),
        1,
        "case {case:?}: expected exactly one event-history record for the call, got {:?}",
        served.recorded
    );
    let event = &served.recorded[0];
    assert_eq!(
        at(event, "/requestID").as_deref(),
        Some(served.request_id.as_str()),
        "case {case:?}: the record names the request the caller was answered under, got {event}"
    );
    assert_eq!(
        at(event, "/eventName").as_deref(),
        Some(operation),
        "case {case:?}: expected the operation's own name, got {event}"
    );
    assert_eq!(
        at(event, "/eventSource").as_deref(),
        Some(EVENT_SOURCE),
        "case {case:?}: expected this service's eventSource, got {event}"
    );
    assert_eq!(
        at(event, "/eventCategory").as_deref(),
        Some(MANAGEMENT),
        "case {case:?}: a control-plane call is a management event, got {event}"
    );
    assert_eq!(
        at(event, "/awsRegion").as_deref(),
        Some(REGION),
        "case {case:?}: expected the Region the call was served in, got {event}"
    );
    assert_eq!(
        event.pointer("/readOnly"),
        Some(&json!(read_only)),
        "case {case:?}: expected readOnly {read_only}, got {event}"
    );
}

/// RULE: every call of this service that administers or enumerates the account's resources is
/// recorded in event history as a management event of this service's `eventSource`, under the
/// id the caller was answered with; every call that writes into the contents of one workflow
/// run is a data event and reaches event history not at all.
///
/// The rows walk the whole chain — definition, run, session, act — in the order a client
/// drives it, and cover every operation of the service, the refused calls included.
#[tokio::test]
async fn event_history_holds_the_management_calls_and_no_data_plane_call() {
    let emulator = Emulator::new(REGION);

    // The control plane of the account's resources: every one of these is event history.
    let created = serve(
        &emulator,
        "a definition create",
        "PUT",
        "/workflow-definitions",
        Some(json!({ "name": DEFINITION })),
        201,
    )
    .await;
    recorded_as(
        "a definition create",
        "CreateWorkflowDefinition",
        &created,
        Class::Management { read_only: false },
    );

    let read = serve(
        &emulator,
        "a definition read",
        "GET",
        &format!("/workflow-definitions/{DEFINITION}"),
        None,
        200,
    )
    .await;
    recorded_as(
        "a definition read",
        "GetWorkflowDefinition",
        &read,
        Class::Management { read_only: true },
    );

    let listed = serve(
        &emulator,
        "a definition listing",
        "POST",
        "/workflow-definitions",
        Some(json!({})),
        200,
    )
    .await;
    recorded_as(
        "a definition listing",
        "ListWorkflowDefinitions",
        &listed,
        Class::Management { read_only: true },
    );

    let run = serve(
        &emulator,
        "a run create",
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
        Some(json!({
            "modelId": "nova-act-v1",
            "clientInfo": { "compatibilityVersion": 1 },
        })),
        201,
    )
    .await;
    recorded_as(
        "a run create",
        "CreateWorkflowRun",
        &run,
        Class::Management { read_only: false },
    );
    let run_id = text(&run.body, "workflowRunId");

    let run_read = serve(
        &emulator,
        "a run read",
        "GET",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        None,
        200,
    )
    .await;
    recorded_as(
        "a run read",
        "GetWorkflowRun",
        &run_read,
        Class::Management { read_only: true },
    );

    let run_listing = serve(
        &emulator,
        "a run listing",
        "POST",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
        Some(json!({})),
        200,
    )
    .await;
    recorded_as(
        "a run listing",
        "ListWorkflowRuns",
        &run_listing,
        Class::Management { read_only: true },
    );

    // The DATA plane: the calls that write into the contents of that run.
    let session = serve(
        &emulator,
        "a session opened in the run",
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
        Some(json!({})),
        201,
    )
    .await;
    recorded_as(
        "a session opened in the run",
        "CreateSession",
        &session,
        Class::Data,
    );
    let session_id = text(&session.body, "sessionId");

    let refused_session = serve(
        &emulator,
        "a session asked for in a run nothing holds",
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{ABSENT_UUID}/sessions"),
        Some(json!({})),
        404,
    )
    .await;
    recorded_as(
        "a session asked for in a run nothing holds",
        "CreateSession",
        &refused_session,
        Class::Data,
    );

    let session_listing = serve(
        &emulator,
        "the run's session listing",
        "POST",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        Some(json!({})),
        200,
    )
    .await;
    recorded_as(
        "the run's session listing",
        "ListSessions",
        &session_listing,
        Class::Management { read_only: true },
    );

    let act = serve(
        &emulator,
        "an act created in that session",
        "PUT",
        &format!(
            "/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions/{session_id}/acts"
        ),
        Some(json!({ "task": "book a table" })),
        201,
    )
    .await;
    recorded_as(
        "an act created in that session",
        "CreateAct",
        &act,
        Class::Data,
    );
    let act_id = text(&act.body, "actId");

    // `callResults` is required and holds 1..100 entries
    // (`smithy_query(query="operation",operation="InvokeActStep")`), and a result naming no
    // call is what a caller carries before any call has been handed out.
    let step = serve(
        &emulator,
        "a step of that act",
        "PUT",
        &format!(
            "/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions/{session_id}\
             /acts/{act_id}/invoke-step/"
        ),
        Some(json!({ "callResults": [{ "content": [{ "text": "nothing to report" }] }] })),
        200,
    )
    .await;
    recorded_as("a step of that act", "InvokeActStep", &step, Class::Data);

    let act_listing = serve(
        &emulator,
        "the session's act listing",
        "POST",
        &format!(
            "/workflow-definitions/{DEFINITION}/acts\
             ?workflowRunId={run_id}&sessionId={session_id}"
        ),
        Some(json!({})),
        200,
    )
    .await;
    recorded_as(
        "the session's act listing",
        "ListActs",
        &act_listing,
        Class::Management { read_only: true },
    );

    let updated = serve(
        &emulator,
        "the outcome recorded on that act",
        "PUT",
        &format!(
            "/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions/{session_id}\
             /acts/{act_id}"
        ),
        Some(json!({ "status": "SUCCEEDED" })),
        200,
    )
    .await;
    recorded_as(
        "the outcome recorded on that act",
        "UpdateAct",
        &updated,
        Class::Data,
    );

    let refused_update = serve(
        &emulator,
        "an update of an act nothing holds",
        "PUT",
        &format!(
            "/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions/{session_id}\
             /acts/{ABSENT_UUID}"
        ),
        Some(json!({ "status": "SUCCEEDED" })),
        404,
    )
    .await;
    recorded_as(
        "an update of an act nothing holds",
        "UpdateAct",
        &refused_update,
        Class::Data,
    );

    // Back to the control plane: the run's own status write and the two deletes.
    let run_update = serve(
        &emulator,
        "the run's own status write",
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        Some(json!({ "status": "SUCCEEDED" })),
        200,
    )
    .await;
    recorded_as(
        "the run's own status write",
        "UpdateWorkflowRun",
        &run_update,
        Class::Management { read_only: false },
    );

    let run_delete = serve(
        &emulator,
        "the run's delete",
        "DELETE",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        None,
        202,
    )
    .await;
    recorded_as(
        "the run's delete",
        "DeleteWorkflowRun",
        &run_delete,
        Class::Management { read_only: false },
    );

    let delete = serve(
        &emulator,
        "the definition's delete",
        "DELETE",
        &format!("/workflow-definitions/{DEFINITION}"),
        None,
        202,
    )
    .await;
    recorded_as(
        "the definition's delete",
        "DeleteWorkflowDefinition",
        &delete,
        Class::Management { read_only: false },
    );

    let refused_read = serve(
        &emulator,
        "a read of a definition nothing holds",
        "GET",
        "/workflow-definitions/nothing-holds-this",
        None,
        404,
    )
    .await;
    recorded_as(
        "a read of a definition nothing holds",
        "GetWorkflowDefinition",
        &refused_read,
        Class::Management { read_only: true },
    );
    assert_eq!(
        at(&refused_read.recorded[0], "/errorCode").as_deref(),
        Some("ResourceNotFoundException"),
        "case a read of a definition nothing holds: the record carries the fault shape the \
         caller was answered with, got {:?}",
        refused_read.recorded[0]
    );
}
