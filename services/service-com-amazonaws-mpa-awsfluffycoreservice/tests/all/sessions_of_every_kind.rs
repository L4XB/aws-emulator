// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for WHICH stored sessions the session operations of this service act
//! on: a session of any kind.
//!
//! The rule under test: an operation addressed to a stored session acts on the session its
//! ARN resolves to WHATEVER request that session put to the team's approvers. What a
//! session was started for is a member of the record
//! (`state::SessionKind`, reported as `ActionName`), not a precondition any of these
//! operations tests, so `GetSession` reports, `ListSessions` lists and filters, and
//! `CancelSession` ends a session started by ANY of the three operations that start one,
//! each with the same answer — only the reported `ActionName` differs.
//!
//! The rows are the minting table of `session_minting_path.rs`, which spans the class the
//! rule generalises over: which of the three operations started the session
//! (`StartApprovalTeamBaseline`, `UpdateApprovalTeam`,
//! `StartActiveApprovalTeamDeletion` — the operations `state::SessionKind` enumerates),
//! how many approvers the team has, how many approvals its strategy requires, which
//! approvers the start selects and which optional member the request names.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, get_session, stored_approver_ids};
use crate::approval_team_lifecycle::{text, Harness};
use crate::identity_source_in_use_by_pending_update::wait_until_team_is_active;
use crate::session_cancellation::cancel_session;
use crate::session_listing::{entries, list_sessions};
use crate::session_minting_path::{mint, minter_cases};

/// The `Description` the teams of this table are created with.
const TABLE_TEAM_DESCRIPTION: &str = "session-kind table";

/// A team made ACTIVE without waiting out a span of time: created, then looked at again
/// until the invitation responses the clock owes have been materialised.
async fn active_team_by_polling(
    harness: &Harness,
    name: &str,
    approvers: usize,
    min_approvals: i64,
) -> String {
    let (status, created) =
        create_described_team(harness, name, approvers, min_approvals, TABLE_TEAM_DESCRIPTION)
            .await;
    assert_eq!(
        status, 200,
        "case {name}: CreateApprovalTeam returned {status} with {created:?}"
    );
    let arn = text(&created, "Arn");
    wait_until_team_is_active(harness, &arn).await;
    arn
}

/// The entries one listing reports for `session_arn`, however the listing was narrowed.
async fn listed(harness: &Harness, team_arn: &str, session_arn: &str, body: Value) -> Vec<Value> {
    let (status, page) = list_sessions(harness, team_arn, body).await;
    assert_eq!(
        status, 200,
        "ListSessions for {team_arn} returned {status} with {page:?}"
    );
    entries(&page)
        .into_iter()
        .filter(|entry| text(entry, "SessionArn") == session_arn)
        .collect()
}

/// A filter this listing applies, as `Filter`'s members spell one.
fn filter(field_name: &str, value: &str) -> Value {
    json!({ "Filters": [{ "FieldName": field_name, "Operator": "EQ", "Value": value }] })
}

/// Whichever of the three operations started it, a stored session is reported by
/// `GetSession`, listed and filtered by `ListSessions`, and ended by `CancelSession`.
#[tokio::test]
async fn every_session_operation_acts_on_a_session_of_any_kind() {
    let harness = Harness::new();

    for case in minter_cases() {
        let label = case.case;
        let action_name = case.start.kind().action_name();
        let team_arn = active_team_by_polling(
            &harness,
            case.team_name,
            case.approvers,
            case.min_approvals,
        )
        .await;
        let team_approver_ids = stored_approver_ids(&harness, &team_arn);
        let (session_arn, _asked) = mint(
            &harness,
            &team_arn,
            &team_approver_ids,
            &case.start,
            label,
        )
        .await;

        // GetSession reports the session, naming the operation that started it.
        let (status, session) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: GetSession returned {status} with {session:?}"
        );
        assert_eq!(
            text(&session, "ActionName"),
            action_name,
            "case {label}: expected the session to name the operation that started it, got \
             {session:?}"
        );
        let outstanding = text(&session, "Status");
        assert!(
            outstanding == state::SessionStatus::Creating.as_wire()
                || outstanding == state::SessionStatus::Pending.as_wire(),
            "case {label}: expected a session still awaiting its approvers, got \
             {outstanding:?} in {session:?}"
        );

        // ListSessions reports the same session, with the same two members, and answers a
        // filter on each of them.
        let listed_entries = listed(&harness, &team_arn, &session_arn, json!({})).await;
        assert_eq!(
            listed_entries.len(),
            1,
            "case {label}: expected the team's listing to report the session exactly once, \
             got {listed_entries:?}"
        );
        assert_eq!(
            text(&listed_entries[0], "ActionName"),
            action_name,
            "case {label}: the listing must name the operation that started the session, \
             got {listed_entries:?}"
        );
        assert_eq!(
            text(&listed_entries[0], "Status"),
            outstanding,
            "case {label}: expected the listing to agree with GetSession on the status, got \
             {listed_entries:?}"
        );
        let filtered = listed(
            &harness,
            &team_arn,
            &session_arn,
            filter("ActionName", action_name),
        )
        .await;
        assert_eq!(
            filtered.len(),
            1,
            "case {label}: a listing filtered on {action_name} must report the session, got \
             {filtered:?}"
        );

        // CancelSession ends it, whatever it was started for.
        let (status, answer) = cancel_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: CancelSession returned {status} with {answer:?}"
        );

        let (status, cancelled) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: GetSession returned {status} with {cancelled:?}"
        );
        assert_eq!(
            text(&cancelled, "Status"),
            state::SessionStatus::Cancelled.as_wire(),
            "case {label}: expected a cancelled session, got {cancelled:?}"
        );
        assert_eq!(
            text(&cancelled, "ActionName"),
            action_name,
            "case {label}: a cancellation does not change what the session was started \
             for, got {cancelled:?}"
        );
        let completion = cancelled.get("CompletionTime").cloned();
        assert!(
            completion.as_ref().is_some_and(|value| !value.is_null()),
            "case {label}: a cancelled session is completed, got {cancelled:?}"
        );
        assert!(
            cancelled.get("StatusCode").is_none_or(Value::is_null),
            "case {label}: no SessionStatusCode stands for a cancellation, got {cancelled:?}"
        );
        for entry in cancelled["ApproverResponses"].as_array().unwrap_or_else(|| {
            panic!("case {label}: ApproverResponses is missing in {cancelled:?}")
        }) {
            assert_eq!(
                text(entry, "Response"),
                state::SessionResponse::NoResponse.as_wire(),
                "case {label}: a cancellation claims no approver answered, got {entry:?}"
            );
        }

        // The listing reports the cancellation too, and answers a filter on the status it
        // reached.
        let listed_entries = listed(&harness, &team_arn, &session_arn, json!({})).await;
        assert_eq!(
            listed_entries.len(),
            1,
            "case {label}: expected the cancelled session to stay listed exactly once, got \
             {listed_entries:?}"
        );
        assert_eq!(
            text(&listed_entries[0], "Status"),
            state::SessionStatus::Cancelled.as_wire(),
            "case {label}: the listing must report the cancellation, got {listed_entries:?}"
        );
        let filtered = listed(
            &harness,
            &team_arn,
            &session_arn,
            filter("SessionStatus", state::SessionStatus::Cancelled.as_wire()),
        )
        .await;
        assert_eq!(
            filtered.len(),
            1,
            "case {label}: a listing filtered on the cancelled status must report the \
             session, got {filtered:?}"
        );

        // `@idempotent`: cancelling it again succeeds and moves the completion instant
        // nowhere, for a session of any kind.
        let (status, again) = cancel_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: a second CancelSession returned {status} with {again:?}"
        );
        let (status, reread) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: GetSession returned {status} with {reread:?}"
        );
        assert_eq!(
            reread.get("CompletionTime").cloned(),
            completion,
            "case {label}: the completion instant the first cancellation recorded must \
             stand, got {reread:?}"
        );
    }
}
