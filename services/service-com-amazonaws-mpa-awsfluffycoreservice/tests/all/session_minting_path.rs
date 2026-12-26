// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the ONE path every session of this service is minted through.
//!
//! The rule under test: every operation of this model that puts a request to an approval
//! team's approvers records the session through the single store path
//! (`state::ComAmazonawsMpaAwsfluffycoreserviceState::start_session`, which builds the
//! record in `state::Session::for_team`), so sessions started by DIFFERENT operations
//! carry the same shape — the team they ask, the protected resource, the approval strategy
//! as it stood, unanswered approvers projected off the team's own records, nothing
//! executed, an expiration `state::SESSION_EXPIRATION` after the initiation, and an id off
//! the store's one never-reused session counter — and differ only in the kind they report
//! as `ActionName` and in the approvers they ask.
//!
//! Three operations start a session, and the table drives all three:
//! `StartApprovalTeamBaseline`, `UpdateApprovalTeam` and
//! `StartActiveApprovalTeamDeletion` (the operations `state::SessionKind` enumerates).
//! Its rows differ along which operation starts the session, how many approvers the team
//! has, how many approvals its strategy requires, which approvers the start selects and
//! which optional member the request names — not along one recorded shape. Where a row
//! names a published bound a comment names the modelled member it comes from.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{active_team, get_session, start_baseline, stored_approver_ids};
use crate::approval_team_lifecycle::{instant, text, Harness, REGION};
use crate::pending_team_update::postpone_approval;
use crate::session_listing::{entries, list_sessions};

/// How a row starts its session: the operation it calls, and what that call names.
pub(crate) enum Start {
    /// `POST /approval-teams/{Arn}/baseline` — `StartApprovalTeamBaseline`, naming the
    /// first `n` approvers of the team in `ApproverIds`, or leaving the member absent
    /// (`None`), which asks the whole team.
    Baseline(Option<usize>),
    /// `PATCH /approval-teams/{Arn}` — `UpdateApprovalTeam`, with the change the team's
    /// approvers have to approve.
    Update(Value),
    /// `POST /approval-teams/{Arn}?Delete` — `StartActiveApprovalTeamDeletion`, naming
    /// `PendingWindowDays` or leaving it absent.
    Deletion(Option<i64>),
}

impl Start {
    /// The kind of session this start mints, which is what the session reports as
    /// `ActionName`.
    pub(crate) fn kind(&self) -> state::SessionKind {
        match self {
            Self::Baseline(_) => state::SessionKind::Baseline,
            Self::Update(_) => state::SessionKind::Update,
            Self::Deletion(_) => state::SessionKind::Deletion,
        }
    }
}

/// One row: the team the request is put to, and the operation that puts it there.
pub(crate) struct MinterCase {
    pub(crate) case: &'static str,
    pub(crate) team_name: &'static str,
    pub(crate) approvers: usize,
    pub(crate) min_approvals: i64,
    pub(crate) start: Start,
}

pub(crate) fn minter_cases() -> Vec<MinterCase> {
    vec![
        MinterCase {
            case: "a baseline of a one-approver team, ApproverIds absent",
            team_name: "minting-baseline-solo",
            approvers: 1,
            min_approvals: 1,
            start: Start::Baseline(None),
        },
        MinterCase {
            case: "a baseline naming two of four approvers",
            team_name: "Minting.Baseline_2",
            approvers: 4,
            min_approvals: 2,
            start: Start::Baseline(Some(2)),
        },
        MinterCase {
            case: "an update of a two-approver team's description",
            team_name: "minting-update-description",
            approvers: 2,
            min_approvals: 2,
            start: Start::Update(json!({ "Description": "a change its approvers decide" })),
        },
        MinterCase {
            case: "an update of a three-approver team's strategy",
            team_name: "m",
            approvers: 3,
            min_approvals: 1,
            start: Start::Update(json!({
                "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": 3 } }
            })),
        },
        MinterCase {
            case: "a deletion of a one-approver team, PendingWindowDays absent",
            team_name: "minting-deletion-default",
            approvers: 1,
            min_approvals: 1,
            start: Start::Deletion(None),
        },
        MinterCase {
            case: "a deletion of a three-approver team naming the shortest window",
            team_name: "minting-deletion-windowed",
            approvers: 3,
            min_approvals: 2,
            // `PendingWindowDays` carries no modelled range, and this service records a
            // window of `1..=state::MAX_PENDING_WINDOW_DAYS` days: one is the shortest.
            start: Start::Deletion(Some(1)),
        },
    ]
}

/// Drive one row's operation and answer `(the session it minted, the approvers it asks)`.
///
/// A start whose session the clock would answer while the row reads it has that answer
/// postponed, so what the row asserts is what the START recorded rather than what the
/// clock went on to do with it.
pub(crate) async fn mint(
    harness: &Harness,
    team_arn: &str,
    team_approver_ids: &[String],
    start: &Start,
    label: &str,
) -> (String, Vec<String>) {
    match start {
        Start::Baseline(selected) => {
            let asked: Vec<String> = match selected {
                None => team_approver_ids.to_vec(),
                Some(count) => team_approver_ids.iter().take(*count).cloned().collect(),
            };
            let requested = selected.map(|_| asked.clone());
            let (status, started) = start_baseline(harness, team_arn, requested.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {label}: StartApprovalTeamBaseline returned {status} with {started:?}"
            );
            (text(&started, "BaselineSessionArn"), asked)
        }
        Start::Update(patch) => {
            let (status, updated) = harness.update(team_arn, patch).await;
            assert_eq!(
                status, 200,
                "case {label}: UpdateApprovalTeam returned {status} with {updated:?}"
            );
            postpone_approval(harness, team_arn);
            let (status, team) = harness.get(team_arn).await;
            assert_eq!(
                status, 200,
                "case {label}: GetApprovalTeam returned {status} with {team:?}"
            );
            let session_arn = text(&team, "UpdateSessionArn");
            assert!(
                !session_arn.is_empty(),
                "case {label}: the team must name the session deciding the change, got {team:?}"
            );
            (session_arn, team_approver_ids.to_vec())
        }
        Start::Deletion(days) => {
            let body = days.map(|days| json!({ "PendingWindowDays": days }));
            let (status, started) = harness.start_deletion(team_arn, body).await;
            assert_eq!(
                status, 200,
                "case {label}: StartActiveApprovalTeamDeletion returned {status} with \
                 {started:?}"
            );
            harness.postpone_deletion_approval(team_arn);
            let (status, page) = list_sessions(harness, team_arn, json!({})).await;
            assert_eq!(
                status, 200,
                "case {label}: ListSessions returned {status} with {page:?}"
            );
            let listed = entries(&page);
            assert_eq!(
                listed.len(),
                1,
                "case {label}: the deletion must be put to the team in exactly one session, \
                 got {listed:?}"
            );
            (text(&listed[0], "SessionArn"), team_approver_ids.to_vec())
        }
    }
}

/// The `ApproverId`s a session reports, however many it asks.
fn reported_approver_ids(session: &Value) -> BTreeSet<String> {
    session["ApproverResponses"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| text(entry, "ApproverId"))
        .collect()
}

/// The initiation-order sequence number the store recorded a session under.
fn stored_seq(harness: &Harness, session_arn: &str, label: &str) -> u64 {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard
        .session(session_arn)
        .unwrap_or_else(|| panic!("case {label}: {session_arn:?} is not a stored session"))
        .seq
}

/// Whichever of the three operations starts it, a session is minted through the one store
/// path: the same record shape, differing only in the kind it reports and the approvers it
/// asks, with its id off the store's one never-reused counter.
#[tokio::test]
async fn every_operation_that_starts_a_session_mints_it_through_the_one_path() {
    let harness = Harness::new();
    // Every session this test minted, in minting order: `(ARN, sequence number)`.
    let mut minted: Vec<(String, u64)> = Vec::new();

    for case in minter_cases() {
        let label = case.case;
        let team_arn = active_team(
            &harness,
            case.team_name,
            case.approvers,
            case.min_approvals,
        )
        .await;
        let team_approver_ids = stored_approver_ids(&harness, &team_arn);
        let (session_arn, asked) = mint(
            &harness,
            &team_arn,
            &team_approver_ids,
            &case.start,
            label,
        )
        .await;

        // The session reads back through the one reader, whichever operation minted it.
        let (status, session) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: GetSession returned {status} with {session:?}"
        );
        assert_eq!(
            text(&session, "SessionArn"),
            session_arn,
            "case {label}: GetSession reported another session: {session:?}"
        );

        // The ONE member that differs by operation: the action the session approves.
        assert_eq!(
            text(&session, "ActionName"),
            case.start.kind().action_name(),
            "case {label}: expected the session to name the operation that started it, got \
             {session:?}"
        );

        // Everything the shared path fixes, identical across the three operations.
        assert_eq!(
            text(&session, "ApprovalTeamArn"),
            team_arn,
            "case {label}: the session must ask the team the request named, got {session:?}"
        );
        assert_eq!(
            text(&session, "ApprovalTeamName"),
            case.team_name,
            "case {label}: wrong ApprovalTeamName in {session:?}"
        );
        assert_eq!(
            text(&session, "ProtectedResourceArn"),
            team_arn,
            "case {label}: wrong ProtectedResourceArn in {session:?}"
        );
        assert_eq!(
            session["ApprovalStrategy"]["MofN"]["MinApprovalsRequired"].as_i64(),
            Some(case.min_approvals),
            "case {label}: the session must carry the team's strategy as it stood, got \
             {session:?}"
        );
        assert_eq!(
            text(&session, "ExecutionStatus"),
            state::SessionExecutionStatus::Pending.as_wire(),
            "case {label}: nothing was carried out, so the execution must be pending in \
             {session:?}"
        );
        assert_eq!(
            text(&session, "ActionCompletionStrategy"),
            state::ActionCompletionStrategy::AutoCompletionUponApproval.as_wire(),
            "case {label}: wrong ActionCompletionStrategy in {session:?}"
        );
        assert_eq!(
            text(&session, "RequesterServicePrincipal"),
            state::SERVICE_PRINCIPAL,
            "case {label}: wrong RequesterServicePrincipal in {session:?}"
        );
        assert_eq!(
            text(&session, "RequesterAccountId"),
            engine::emulator_account_id(),
            "case {label}: wrong RequesterAccountId in {session:?}"
        );
        assert_eq!(
            text(&session, "RequesterRegion"),
            REGION,
            "case {label}: wrong RequesterRegion in {session:?}"
        );
        assert_eq!(
            session["AdditionalSecurityRequirements"]
                .as_array()
                .map(Vec::len),
            Some(0),
            "case {label}: no request that starts a session applies one, got {session:?}"
        );
        assert!(
            session.get("CompletionTime").is_none_or(Value::is_null),
            "case {label}: a session nothing has answered has no CompletionTime, got \
             {session:?}"
        );

        // The expiration is the recorded span after the initiation, both off the one
        // record the shared path built.
        let span = instant(&session, "ExpirationTime") - instant(&session, "InitiationTime");
        let expected_span = state::SESSION_EXPIRATION.as_secs_f64();
        assert!(
            (span - expected_span).abs() < 1.0,
            "case {label}: expected ExpirationTime {expected_span}s after InitiationTime, \
             got {span}s"
        );

        // The OTHER member that differs by operation: the approvers the session asks, each
        // projected off the team's own approver record and each unanswered.
        assert_eq!(
            session["NumberOfApprovers"].as_u64(),
            Some(asked.len() as u64),
            "case {label}: expected {} approvers in the session, got {session:?}",
            asked.len()
        );
        assert_eq!(
            reported_approver_ids(&session),
            asked.iter().cloned().collect::<BTreeSet<String>>(),
            "case {label}: the session must ask exactly the approvers the start selected, \
             got {session:?}"
        );
        for entry in session["ApproverResponses"].as_array().unwrap_or_else(|| {
            panic!("case {label}: ApproverResponses is missing in {session:?}")
        }) {
            assert_eq!(
                text(entry, "Response"),
                state::SessionResponse::NoResponse.as_wire(),
                "case {label}: no operation of this model casts a vote, so {entry:?} must \
                 be unanswered"
            );
            assert!(
                entry.get("ResponseTime").is_none_or(Value::is_null),
                "case {label}: an unanswered approver has no ResponseTime, got {entry:?}"
            );
        }

        // The id comes off the store's own session counter, and the ARN carries it in the
        // form `SessionArn`'s pattern fixes.
        let seq = stored_seq(&harness, &session_arn, label);
        assert_eq!(
            session_arn,
            state::session_arn(REGION, case.team_name, seq),
            "case {label}: the session ARN must be the one the shared path mints for \
             sequence {seq}"
        );
        minted.push((session_arn, seq));
    }

    // One counter serves all three operations: no two sessions share an id, and the ids
    // grow in minting order however the sessions were started.
    let distinct: BTreeSet<&String> = minted.iter().map(|(arn, _)| arn).collect();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "expected every minted session to carry its own ARN, got {minted:?}"
    );
    assert!(
        minted.windows(2).all(|pair| pair[0].1 < pair[1].1),
        "expected strictly increasing initiation sequence numbers across the three \
         operations, got {minted:?}"
    );
    let store = state::service_state(&*harness.engine).expect("the service store");
    let held = store.lock().sessions.len();
    assert_eq!(
        held,
        minted.len(),
        "expected the store to hold exactly the sessions the table minted, got {held}"
    );
}
