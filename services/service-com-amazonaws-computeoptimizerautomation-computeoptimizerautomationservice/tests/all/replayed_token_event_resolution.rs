// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW A REPLAYED CLIENT TOKEN RESOLVES TO THE AUTOMATION
//! EVENT ITS FIRST USE ACTED ON.
//!
//! The rule under test: an operation that acts on an automation event under a
//! client token answers a replay of that token with the event the first call
//! acted on, reached through the store's retrievable lookup at the replaying
//! handler's own clock reading — so the answer carries whatever status the clock
//! has already made due — and with the modelled `ResourceNotFoundException`
//! (404) when that event is out of every query's reach. Both operations that act
//! on an event under a token resolve a replay through the ONE accessor that
//! states this rule
//! (`state::EventStore::replayed_event`), so they answer one replayed token the
//! same way whichever of them recorded it.
//!
//! The rows span both of them: `StartAutomationEvent`, whose first call MINTS
//! the event, and `RollbackAutomationEvent`, whose first call MOVES an event
//! that was already there — each replayed while its run is still going, once the
//! clock has made the run's terminal status due, and once the event has fallen
//! out of the retrieval window.
//!
//! Every case drives the service the way a client does — an awsJson1_0 `POST /`
//! through the same router the emulator binary mounts, using the harness
//! [`crate::automation_rule_lifecycle`] owns. The two instants a case moves (the
//! instant a run's terminal status falls due and the instant an event was
//! created) are moved in the store, because no wire call can place either in the
//! past and no test may wait for one to pass.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_event_retrieval_window::listed_ids;
use crate::automation_events::{now_secs, stored_event};
use crate::automation_rule_lifecycle::{
    assert_refused, call, call_ok, emulator_with_engine, seed_event, string_member,
};
use crate::error_payloads::error_message;
use crate::recommended_actions;

/// A client token in the modelled `ClientToken` form (`^[a-zA-Z0-9_-]{1,64}$`).
/// Every row runs on its own fresh store, so one spelling serves them all.
const TOKEN: &str = "replayed-event-token";

/// How far past a bound a case places an instant it moves. Generous slack, so a
/// case about an instant the clock has already passed never depends on how fast
/// the host runs between two calls.
const MARGIN: Duration = Duration::from_secs(60);

/// One row of the table: an operation that acts on an automation event under a
/// client token, with the status its first call leaves the event's run in and
/// the terminal status the clock owes that run.
struct Row {
    case: &'static str,
    operation: &'static str,
    running_status: &'static str,
    settled_status: &'static str,
}

/// Both operations of this service that record a client token against an
/// automation event: the one that starts an automation and the one that rolls a
/// completed automation back. The statuses are the modelled `EventStatus`
/// values each run passes through
/// (`smithy_query(query="shape",shape="EventStatus")`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "start-an-automation",
            operation: "StartAutomationEvent",
            running_status: state::EVENT_STATUS_IN_PROGRESS,
            settled_status: state::EVENT_STATUS_COMPLETE,
        },
        Row {
            case: "roll-a-completed-automation-back",
            operation: "RollbackAutomationEvent",
            running_status: state::EVENT_STATUS_ROLLBACK_IN_PROGRESS,
            settled_status: state::EVENT_STATUS_ROLLBACK_COMPLETE,
        },
    ]
}

/// A fresh emulator holding what one row's first call needs, and the tokened
/// request that call sends.
///
/// The two things seeded are the two no wire call of this API creates: the
/// recommended action Compute Optimizer's analysis produces, which an automation
/// is started for, and an automation already in the completed status a rollback
/// starts from.
fn arrange(operation: &str) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Value) {
    let (router, engine) = emulator_with_engine();
    let request = match operation {
        "StartAutomationEvent" => {
            recommended_actions::record(
                &engine,
                vec![recommended_actions::stored(
                    1,
                    "vol-replay1",
                    engine::EMULATOR_ACCOUNT_ID,
                    "us-east-1",
                    14,
                    state::EVENT_TYPE_UPGRADE_EBS_VOLUME_TYPE,
                    Some("gp2"),
                    false,
                    &[("env", "prod")],
                )],
            );
            json!({
                "recommendedActionId": recommended_actions::action_id(1),
                "clientToken": TOKEN,
            })
        }
        "RollbackAutomationEvent" => {
            let event = stored_event(
                1,
                engine::EMULATOR_ACCOUNT_ID,
                state::EVENT_TYPE_UPGRADE_EBS_VOLUME_TYPE,
                state::EVENT_STATUS_COMPLETE,
                now_secs(),
            );
            seed_event(&engine, &event);
            json!({"eventId": event.event_id, "clientToken": TOKEN})
        }
        other => panic!("the table names only tokened event operations, got {other:?}"),
    };
    (router, engine, request)
}

/// Pull the instant the terminal status of `event_id`'s run falls due into the
/// past, which is what the clock eventually does to every run: the status was
/// owed at that instant whether or not anybody called.
fn make_terminal_status_due(engine: &Arc<engine::InMemoryEngine>, event_id: &str) {
    let store =
        state::service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = store.lock();
    let event = guard
        .events
        .get_mut(event_id)
        .unwrap_or_else(|| panic!("the store holds the event {event_id}"));
    let pending = event
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("the run of {event_id} still owes a terminal status"));
    pending.due = SystemTime::now()
        .checked_sub(MARGIN)
        .expect("an instant the clock can represent");
}

/// Move `event_id`'s creation instant before the retrieval window, which is what
/// the clock eventually does to every stored event: an event perfectly
/// reportable when it was created falls out of every query's reach once the
/// window's floor has passed it.
fn age_out_of_the_retrieval_window(engine: &Arc<engine::InMemoryEngine>, event_id: &str) {
    let store =
        state::service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = store.lock();
    let event = guard
        .events
        .get_mut(event_id)
        .unwrap_or_else(|| panic!("the store holds the event {event_id}"));
    event.created_timestamp = DateTime::from(
        SystemTime::now()
            .checked_sub(state::EVENT_RETRIEVAL_WINDOW + MARGIN)
            .expect("an instant the clock can represent"),
    );
}

/// The `eventStatus` `GetAutomationEvent` reports for `event_id`.
async fn read_status(router: &MultiServiceRouter, event_id: &str, case: &str) -> String {
    let read = call_ok(
        router,
        "GetAutomationEvent",
        &json!({"eventId": event_id}),
        case,
    )
    .await;
    string_member(&read, "eventStatus")
}

/// A replayed token answers with the event its first call acted on, carrying the
/// status that event has at the instant the REPLAY reads the store — not the one
/// it had when the token was recorded — and acts on nothing: the store still
/// holds the one event the first call did.
#[tokio::test]
async fn a_replayed_token_reports_the_event_its_first_call_acted_on() {
    for row in rows() {
        let case = row.case;
        let (router, engine, request) = arrange(row.operation);

        let first = call_ok(&router, row.operation, &request, case).await;
        let event_id = string_member(&first, "eventId");
        assert_eq!(
            string_member(&first, "eventStatus"),
            row.running_status,
            "case {case:?}: the first call leaves the run going, got {first}"
        );

        // Replayed while the run is still going: the same event, the same
        // status, and no second event in the store.
        let replay = call_ok(&router, row.operation, &request, case).await;
        assert_eq!(
            (
                string_member(&replay, "eventId"),
                string_member(&replay, "eventStatus")
            ),
            (event_id.clone(), row.running_status.to_string()),
            "case {case:?}: the replay reports the event the first call acted on, got {replay}"
        );
        let listed = call_ok(&router, "ListAutomationEvents", &json!({}), case).await;
        assert_eq!(
            listed_ids(&listed),
            vec![event_id.clone()],
            "case {case:?}: a replay acts on nothing, so the store still holds the one event \
             the first call did, got {listed}"
        );

        // The clock has since made the run's terminal status due: the replay
        // reports the status the event ALREADY has, and the per-id reader of the
        // same store agrees.
        make_terminal_status_due(&engine, &event_id);
        let settled = call_ok(&router, row.operation, &request, case).await;
        assert_eq!(
            (
                string_member(&settled, "eventId"),
                string_member(&settled, "eventStatus")
            ),
            (event_id.clone(), row.settled_status.to_string()),
            "case {case:?}: a replay reports the status the clock has already made due, \
             got {settled}"
        );
        assert_eq!(
            read_status(&router, &event_id, case).await,
            row.settled_status,
            "case {case:?}: every reader of this store reports one status for the event"
        );
    }
}

/// A replay whose event is out of every query's reach is refused with this
/// service's modelled 404 and its fixed not-found wording — the same answer
/// every reader of the store gives for that event, from either operation.
#[tokio::test]
async fn a_replay_whose_event_is_out_of_reach_is_not_found() {
    for row in rows() {
        let case = row.case;
        let (router, engine, request) = arrange(row.operation);

        let first = call_ok(&router, row.operation, &request, case).await;
        let event_id = string_member(&first, "eventId");
        age_out_of_the_retrieval_window(&engine, &event_id);

        let (status, body) = call(&router, row.operation, &request).await;
        assert_refused((status, body.clone()), 404, "ResourceNotFoundException", case);
        assert_eq!(
            error_message(&body),
            state::RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: the replay is refused in this service's fixed not-found wording, \
             got {body}"
        );

        // The per-id reader answers for it exactly the same way, which is what
        // makes the refusal above the store's answer rather than this
        // operation's own.
        assert_refused(
            call(&router, "GetAutomationEvent", &json!({"eventId": event_id})).await,
            404,
            "ResourceNotFoundException",
            case,
        );
    }
}
