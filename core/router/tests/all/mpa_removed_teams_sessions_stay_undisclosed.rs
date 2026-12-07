// SPDX-License-Identifier: CC0-1.0

//! Cross-service tests for the answer the SESSIONS of an approval team this store no
//! longer holds earn.
//!
//! The rule: an operation addressed by a `SessionArn` that resolves to no session the
//! caller can see is refused `AccessDeniedException` (403) with the one bare access-denied
//! sentence, because multi-party approval does not disclose whether such a session exists.
//! A session cannot outlive the team whose approvers it asks, so a session the removal of
//! its team dropped falls under exactly that rule — whichever path removed the team, and
//! whichever operation the session ARN is handed to. The team itself is a resource whose
//! existence IS reported, so the read addressed by the TEAM ARN keeps its
//! `ResourceNotFoundException` (404): one removal, two different answers.
//!
//! The rows span the two paths that remove a team — the pending window an approved
//! `StartActiveApprovalTeamDeletion` ends in, and `DeleteInactiveApprovalTeamVersion` on
//! the version a team that is no longer active runs — crossed with both operations the
//! model addresses by a `SessionArn` (`GetSession` on GET `/sessions/{SessionArn}` and
//! `CancelSession` on PUT `/sessions/{SessionArn}`, the only two
//! `smithy_query(query="digest")` binds to one), each of them reading a stored session of
//! its own.
//!
//! The mpa crate's own `tests/all/session_arn_nondisclosure.rs` pins the same rule for a
//! session ARN nothing was ever stored under, over the shapes `SessionArn`'s pattern
//! admits; what this suite adds is the two paths by which a session the store DID hold
//! stops resolving, which is where the rule is easiest to get wrong.
//!
//! This suite is cross-service because the team those sessions belong to can only be
//! created by the organization's MANAGEMENT ACCOUNT, which is AWS Organizations' own
//! record: the organization is established over the wire with
//! `Organizations:CreateOrganization`, as a client establishes it.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoder a non-greedy `@httpLabel` needs is this test crate's own, shared by
// every suite that addresses a resource by ARN.
use crate::cloudfront_key_value_store_handshake::segment as encode_label;
// The mpa and Organizations wire helpers, the bodies they build and the organization they
// establish are the ONE copy the mpa suites of this crate share.
use crate::mpa_create_plane_needs_the_organizations_management_account::{
    approver, error_code, given_an_organization, message, mpa, published_policy_version,
    team_body,
};

/// How long a clock-owed transition is waited for before a poll gives up. Generous: the
/// polls below wait for the CONDITION and this only bounds a hang.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often those polls look again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// `MinApprovalsRequired` the team under test is created with.
const MIN_APPROVALS: i64 = 1;

/// A string member of a `restJson1` response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// mpa and AWS Organizations mounted on ONE engine, as `core/router/src/lib.rs` mounts
/// them, with the engine kept so a row can move a due instant and read what the store
/// really holds.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    /// The emulator with the calling account recorded as its organization's management
    /// account — the only state in which the team create answers for itself. The
    /// organization is established by a REQUEST, as a client establishes it.
    async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mpa_awsfluffycoreservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let emulator = Self { router, engine };
        given_an_organization(&emulator.router).await;
        emulator
    }

    async fn get_team(&self, arn: &str) -> (u16, Value) {
        mpa(
            &self.router,
            "GET",
            &format!("/approval-teams/{}", encode_label(arn)),
            None,
        )
        .await
    }

    async fn get_session(&self, arn: &str) -> (u16, Value) {
        mpa(
            &self.router,
            "GET",
            &format!("/sessions/{}", encode_label(arn)),
            None,
        )
        .await
    }

    async fn cancel_session(&self, arn: &str) -> (u16, Value) {
        mpa(
            &self.router,
            "PUT",
            &format!("/sessions/{}", encode_label(arn)),
            None,
        )
        .await
    }

    /// An ACTIVE approval team with `approvers` approvers, read back through
    /// `GetApprovalTeam` once the invitation responses the clock owes have been
    /// materialised. Waits for the CONDITION, not for a span.
    async fn active_team(&self, name: &str, approvers: usize) -> Value {
        let policy = published_policy_version(&self.router).await;
        let body = team_body(
            name,
            MIN_APPROVALS,
            (1..=approvers).map(approver).collect(),
            &policy,
        );
        let (status, created) = mpa(&self.router, "POST", "/approval-teams", Some(&body)).await;
        assert_eq!(
            status, 200,
            "creating the team returned {status} with {created:?}"
        );
        let arn = text(&created, "Arn");
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, team) = self.get_team(&arn).await;
            assert_eq!(
                status, 200,
                "reading the team back returned {status} with {team:?}"
            );
            if text(&team, "Status") == "ACTIVE" {
                return team;
            }
            assert!(
                Instant::now() < deadline,
                "the team never reached ACTIVE: {team:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// One baseline session of `team_arn`, asking the single approver `approver_id`, and
    /// the ARN `StartApprovalTeamBaseline` minted for it.
    async fn baseline_session(&self, team_arn: &str, approver_id: &str) -> String {
        let (status, started) = mpa(
            &self.router,
            "POST",
            &format!("/approval-teams/{}/baseline", encode_label(team_arn)),
            Some(&json!({ "ApproverIds": [approver_id] })),
        )
        .await;
        assert_eq!(
            status, 200,
            "starting a baseline for approver {approver_id:?} returned {status} with \
             {started:?}"
        );
        let session_arn = text(&started, "BaselineSessionArn");
        assert!(
            !session_arn.is_empty(),
            "the baseline for approver {approver_id:?} minted no SessionArn: {started:?}"
        );
        session_arn
    }

    /// Move the DUE INSTANTS of a requested deletion into the past, so the approval the
    /// clock owes the team's approvers and the pending window that approval starts are
    /// both due at the next call. Only the instants move; the approval and the removal
    /// themselves stay the service's own.
    fn expire_the_deletion_window(&self, team_arn: &str) {
        let elapsed = SystemTime::now() - Duration::from_secs(1);
        let store = state::service_state(&*self.engine).expect("the mpa store");
        let mut guard = store.lock();
        let team = guard.team_mut(team_arn).expect("a stored team to arrange");
        let deletion = team
            .pending_deletion
            .as_mut()
            .expect("a requested deletion to arrange");
        if deletion.approval_time.is_none() {
            deletion.approval_due = Some(elapsed);
        }
        deletion.completion_time = elapsed;
    }

    /// Record the stored team as no longer active, which is the one state
    /// `DeleteInactiveApprovalTeamVersion` deletes a team's live version in. No operation
    /// this model declares moves a team to `INACTIVE`, so the status is written here; the
    /// delete path the row drives is the service's own.
    fn record_the_team_inactive(&self, team_arn: &str) {
        let store = state::service_state(&*self.engine).expect("the mpa store");
        let mut guard = store.lock();
        let team = guard.team_mut(team_arn).expect("a stored team to arrange");
        team.status = state::TeamStatus::Inactive;
        team.status_code = None;
    }

    /// Poll `GetApprovalTeam` until it stops serving the team, and answer what it answered
    /// then. Waits for the CONDITION, not for a span.
    async fn team_once_gone(&self, arn: &str) -> (u16, Value) {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, team) = self.get_team(arn).await;
            if status != 200 {
                return (status, team);
            }
            assert!(
                Instant::now() < deadline,
                "the team was never removed: {team:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The sessions the store really holds for a team.
    fn stored_sessions(&self, team_arn: &str) -> Vec<String> {
        let store = state::service_state(&*self.engine).expect("the mpa store");
        let guard = store.lock();
        guard
            .team_sessions_in_initiation_order(team_arn)
            .iter()
            .map(|session| session.arn.clone())
            .collect()
    }
}

/// How a row removes the team its sessions were asked of.
#[derive(Clone, Copy, Debug)]
enum Removal {
    /// The pending window an APPROVED `StartActiveApprovalTeamDeletion` ends in: the team
    /// is gone once that window has elapsed.
    ApprovedDeletionWindow,
    /// `DeleteInactiveApprovalTeamVersion` on the version a team that is no longer active
    /// runs: the store holds one version per team, so deleting it removes the team.
    InactiveVersion,
}

/// Both paths of this model that remove a stored team.
const REMOVALS: [Removal; 2] = [Removal::ApprovedDeletionWindow, Removal::InactiveVersion];

impl Removal {
    fn label(self) -> &'static str {
        match self {
            Self::ApprovedDeletionWindow => "an approved deletion whose window has elapsed",
            Self::InactiveVersion => "the delete of an inactive team's live version",
        }
    }

    /// Remove the team, and answer what the team read answers once it is gone.
    async fn remove(
        self,
        emulator: &Emulator,
        team_arn: &str,
        version_id: &str,
    ) -> (u16, Value) {
        match self {
            Self::ApprovedDeletionWindow => {
                // `PendingWindowDays` is the caller's; the window's end is then moved into
                // the past so the removal the clock owes is due at the next call.
                let (status, started) = mpa(
                    &emulator.router,
                    "POST",
                    &format!("/approval-teams/{}?Delete", encode_label(team_arn)),
                    Some(&json!({ "PendingWindowDays": 7 })),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: starting the deletion returned {status} with {started:?}",
                    self.label()
                );
                emulator.expire_the_deletion_window(team_arn);
            }
            Self::InactiveVersion => {
                emulator.record_the_team_inactive(team_arn);
                let (status, deleted) = mpa(
                    &emulator.router,
                    "DELETE",
                    &format!(
                        "/approval-teams/{}/{}",
                        encode_label(team_arn),
                        encode_label(version_id)
                    ),
                    None,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: deleting the live version returned {status} with {deleted:?}",
                    self.label()
                );
            }
        }
        emulator.team_once_gone(team_arn).await
    }
}

/// An operation the model addresses by a `SessionArn`.
#[derive(Clone, Copy, Debug)]
enum SessionAddressed {
    GetSession,
    CancelSession,
}

/// Every session-addressed operation of this model.
const SESSION_ADDRESSED: [SessionAddressed; 2] =
    [SessionAddressed::GetSession, SessionAddressed::CancelSession];

impl SessionAddressed {
    fn as_str(self) -> &'static str {
        match self {
            Self::GetSession => "GetSession",
            Self::CancelSession => "CancelSession",
        }
    }

    async fn call(self, emulator: &Emulator, session_arn: &str) -> (u16, Value) {
        match self {
            Self::GetSession => emulator.get_session(session_arn).await,
            Self::CancelSession => emulator.cancel_session(session_arn).await,
        }
    }
}

/// The `ApproverId` the team read reports for each approver, in team order — what a
/// baseline start selects an approver by.
fn approver_ids(team: &Value) -> Vec<String> {
    team["Approvers"]
        .as_array()
        .unwrap_or_else(|| panic!("the team read reports its approvers, got {team:?}"))
        .iter()
        .map(|approver| text(approver, "ApproverId"))
        .collect()
}

#[tokio::test]
async fn a_removed_teams_sessions_are_refused_without_disclosing_whether_they_exist() {
    for removal in REMOVALS {
        let case = removal.label();
        let emulator = Emulator::new().await;
        // One approver per session-addressed operation: an approver has at most one
        // outstanding baseline session, so each operation below addresses a session record
        // of its own rather than all of them sharing one ARN.
        let team = emulator
            .active_team("outlived-team", SESSION_ADDRESSED.len())
            .await;
        let team_arn = text(&team, "Arn");
        let version_id = text(&team, "VersionId");
        let ids = approver_ids(&team);
        assert_eq!(
            ids.len(),
            SESSION_ADDRESSED.len(),
            "case {case:?}: expected one approver per session-addressed operation, got \
             {ids:?}"
        );

        let mut rows = Vec::new();
        for (operation, approver_id) in SESSION_ADDRESSED.iter().zip(&ids) {
            let session_arn = emulator.baseline_session(&team_arn, approver_id).await;
            // The session is served while its team stands, so the refusal asserted after
            // the removal is the removal's and not the ARN's.
            let (status, read) = emulator.get_session(&session_arn).await;
            assert_eq!(
                status, 200,
                "case {case:?} / {}: expected the stored session to be served before the \
                 removal, got {status} with {read:?}",
                operation.as_str()
            );
            assert_eq!(
                text(&read, "SessionArn"),
                session_arn,
                "case {case:?} / {}: expected the session asked for, got {read:?}",
                operation.as_str()
            );
            rows.push((*operation, session_arn));
        }
        assert_eq!(
            emulator.stored_sessions(&team_arn).len(),
            rows.len(),
            "case {case:?}: expected one stored session per session-addressed operation \
             before the removal, got {:?}",
            emulator.stored_sessions(&team_arn)
        );

        // The team's existence IS reported, so its own ARN-addressed read answers the
        // not-found of a resource this service does report, with the one not-found
        // sentence.
        let (status, gone) = removal.remove(&emulator, &team_arn, &version_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from the team read once the team is gone, got \
             {status} with {gone:?}"
        );
        assert_eq!(
            error_code(&gone),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from the team read, got \
             {gone:?}"
        );
        assert_eq!(
            message(&gone),
            state::RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the not-found sentence from the team read, got {gone:?}"
        );

        // A session of that team resolves to nothing now, and every operation addressed by
        // one is answered the access-denied refusal that discloses nothing about it.
        for (operation, session_arn) in &rows {
            let op = operation.as_str();
            let (status, body) = operation.call(&emulator, session_arn).await;
            assert_eq!(
                status, 403,
                "case {case:?} / {op}: expected 403 for {session_arn:?}, got {status} with \
                 {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?} / {op}: expected AccessDeniedException, got {body:?}"
            );
            assert_eq!(
                message(&body),
                state::ACCESS_DENIED_MESSAGE,
                "case {case:?} / {op}: expected the access-denied sentence, got {body:?}"
            );
            // The disclosure the rule withholds is in the WHOLE envelope, not only in the
            // sentence pinned above: no member of the refusal reports the ARN asked for or
            // the team it names, so a caller reads nothing about the session out of it.
            let rendered = body.to_string();
            assert!(
                !rendered.contains(session_arn.as_str()),
                "case {case:?} / {op}: the refusal must not quote the ARN asked for, got \
                 {body:?}"
            );
            assert!(
                !rendered.contains(team_arn.as_str()),
                "case {case:?} / {op}: the refusal must not name the session's team, got \
                 {body:?}"
            );
        }

        // The records really went with the team: nothing resolves those ARNs any more, so
        // the refusals above are the lookup's answer and not a status a stored session
        // carries.
        let left = emulator.stored_sessions(&team_arn);
        assert!(
            left.is_empty(),
            "case {case:?}: expected the removed team's sessions to be dropped, got {left:?}"
        );
    }
}
