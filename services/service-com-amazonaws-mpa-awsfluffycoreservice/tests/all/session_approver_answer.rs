// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ANSWER a session's approver record carries, as
//! `GetSession$ApproverResponses` reports it (`Response` and `ResponseTime`).
//!
//! The rule under test: a session's approver record is asked unanswered, and the ONLY
//! thing that writes an answer onto it is the approval the clock owes the session — no
//! request of this model records a vote. When that approval falls due the session records
//! exactly the minimum number of approvals its own strategy requires, taking the approvers
//! in the order the session lists them, each stamped with the instant the approval was DUE;
//! every further approver stays unanswered with no response instant, and a session that
//! ended before that approval was owed (cancelled, run out) leaves every response as it
//! stood. A read publishes those stored members and moves nothing, so two reads agree.
//!
//! The tables span the class the rule generalises over: which handshake the team's
//! approvers were asked to answer in the session (a requested change, a requested
//! deletion), how many approvers the team has (1, 2, 3, 4, 5), how many approvals its
//! strategy requires (M = 1, M below N, M = N) and how a session ends without the approval
//! (cancelled, expired unanswered).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, expire_session, get_session};
use crate::approval_team_lifecycle::{instant, text, Harness};
use crate::identity_source_in_use_by_pending_update::{team_sessions, wait_until_team_is_active};
use crate::pending_team_update::{postpone_approval, with_pending_update};
use crate::session_cancellation::cancel_session;

/// How far apart the instant a row arranged the approval at and the instant the wire
/// reports it at may sit, in seconds — the protocol renders a timestamp at millisecond
/// resolution.
const INSTANT_SLACK: f64 = 0.05;

/// How far into the future an instant a row holds OFF is pushed, so what it holds off
/// cannot fall due while the test runs.
const HELD_OFF: Duration = Duration::from_secs(3600);

/// The `Description` the teams of these tables carry.
const TABLE_DESCRIPTION: &str = "approver answer table";

/// `at` as epoch seconds, the unit the wire readers answer a timestamp in.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// Which handshake the team's approvers were asked to answer in the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handshake {
    /// `UpdateApprovalTeam` — a requested change to the team's configuration.
    Update,
    /// `StartActiveApprovalTeamDeletion` — a requested deletion of the team.
    Deletion,
}

impl Handshake {
    /// Put this handshake's request to the team's approvers.
    async fn request(self, harness: &Harness, team_arn: &str, label: &str) {
        let (status, body) = match self {
            Self::Update => {
                harness
                    .update(team_arn, &json!({ "Description": "the change under test" }))
                    .await
            }
            Self::Deletion => {
                harness
                    .start_deletion(team_arn, Some(json!({ "PendingWindowDays": 7 })))
                    .await
            }
        };
        assert_eq!(
            status, 200,
            "case {label}: the request must be put to the team's approvers, got {status} \
             with {body:?}"
        );
    }

    /// Hold the instant the approvers' answer is owed at off until a row asks for it, so
    /// the session can be read while it is still unanswered. Only the DUE INSTANTS are
    /// moved; the approval itself stays the service's own.
    fn hold_the_answer_off(self, harness: &Harness, team_arn: &str) {
        match self {
            Self::Update => postpone_approval(harness, team_arn),
            Self::Deletion => harness.postpone_deletion_approval(team_arn),
        }
    }

    /// Put the instant the approvers' answer is owed at at `due`, so the approval the clock
    /// owes is materialised by the next call. An approved CHANGE also owes an activation,
    /// held off so the row reads the answer itself rather than what the answer owes next.
    fn owe_the_answer_at(self, harness: &Harness, team_arn: &str, due: SystemTime) {
        match self {
            Self::Update => with_pending_update(harness, team_arn, |update| {
                update.approval_due = Some(due);
                update.approval_time = None;
                update.activation_time = SystemTime::now() + HELD_OFF;
            }),
            Self::Deletion => harness.with_pending_deletion(team_arn, |deletion| {
                deletion.approval_due = Some(due);
                deletion.approval_time = None;
            }),
        }
    }

    /// The session this handshake was put to the team's approvers in.
    async fn session_arn(self, harness: &Harness, team_arn: &str, label: &str) -> String {
        match self {
            Self::Update => {
                let (status, team) = harness.get(team_arn).await;
                assert_eq!(
                    status, 200,
                    "case {label}: the team read returned {status} with {team:?}"
                );
                let session_arn = text(&team, "UpdateSessionArn");
                assert!(
                    !session_arn.is_empty(),
                    "case {label}: the team must name the session deciding the change: \
                     {team:?}"
                );
                session_arn
            }
            Self::Deletion => team_sessions(harness, team_arn)
                .await
                .into_iter()
                .find(|(action, _)| action == state::SessionKind::Deletion.action_name())
                .map(|(_, session_arn)| session_arn)
                .unwrap_or_else(|| {
                    panic!(
                        "case {label}: the deletion must put the request to the team in a \
                         session of its own"
                    )
                }),
        }
    }
}

/// What `GetSession` reports for every approver the session asks, in the order it reports
/// them: `(ApproverId, Response, ResponseTime as epoch seconds)`.
fn reported_answers(session: &Value) -> Vec<(String, String, Option<f64>)> {
    session["ApproverResponses"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|response| {
            let response_time = response
                .get("ResponseTime")
                .filter(|value| !value.is_null())
                .map(|_| instant(response, "ResponseTime"));
            (
                text(response, "ApproverId"),
                text(response, "Response"),
                response_time,
            )
        })
        .collect()
}

/// Assert that every approver the session asks is unanswered: the answer
/// [`state::SessionApprover::asking`] starts them in.
fn assert_all_unanswered(session: &Value, approvers: usize, label: &str) {
    let answers = reported_answers(session);
    assert_eq!(
        answers.len(),
        approvers,
        "case {label}: the session must ask every approver of the team, got {answers:?}"
    );
    for (approver_id, response, response_time) in &answers {
        assert_eq!(
            response,
            state::SessionResponse::NoResponse.as_wire(),
            "case {label}: approver {approver_id} has not answered, expected {}, got \
             {response}",
            state::SessionResponse::NoResponse.as_wire()
        );
        assert!(
            response_time.is_none(),
            "case {label}: approver {approver_id} carries no response instant while \
             unanswered, got {response_time:?}"
        );
    }
}

/// One row of the answered table: the team the handshake is asked of, and which handshake.
struct AnsweredCase {
    handshake: Handshake,
    approvers: usize,
    /// `MinApprovalsRequired` of the team's strategy, which is the threshold the session is
    /// judged against and therefore how many approvals it records.
    min_approvals: i64,
}

/// The answered table: rows differ along the handshake the session carries, the number of
/// approvers asked and how many approvals the strategy requires (M = 1, M below N, M = N).
fn answered_cases() -> Vec<AnsweredCase> {
    vec![
        AnsweredCase {
            handshake: Handshake::Update,
            approvers: 1,
            min_approvals: 1,
        },
        AnsweredCase {
            handshake: Handshake::Update,
            approvers: 3,
            min_approvals: 2,
        },
        AnsweredCase {
            handshake: Handshake::Update,
            approvers: 4,
            min_approvals: 1,
        },
        AnsweredCase {
            handshake: Handshake::Update,
            approvers: 5,
            min_approvals: 5,
        },
        AnsweredCase {
            handshake: Handshake::Deletion,
            approvers: 2,
            min_approvals: 1,
        },
        AnsweredCase {
            handshake: Handshake::Deletion,
            approvers: 3,
            min_approvals: 3,
        },
        AnsweredCase {
            handshake: Handshake::Deletion,
            approvers: 5,
            min_approvals: 2,
        },
    ]
}

/// An ACTIVE team the handshakes below are asked of. The row waits for the CONDITION the
/// clock owes (the invitations answered), never for a span of time.
async fn active_team(harness: &Harness, name: &str, approvers: usize, min_approvals: i64) -> String {
    let (status, created) =
        create_described_team(harness, name, approvers, min_approvals, TABLE_DESCRIPTION).await;
    assert_eq!(
        status, 200,
        "case {name}: create returned {status} with {created:?}"
    );
    let team_arn = text(&created, "Arn");
    wait_until_team_is_active(harness, &team_arn).await;
    team_arn
}

/// An asked approver starts unanswered, and the approval the clock owes the session is what
/// records its answer: exactly the approvals the session's strategy requires, in the order
/// the session lists its approvers, each stamped with the instant the approval was DUE.
#[tokio::test]
async fn the_clock_owed_approval_is_what_records_an_asked_approvers_answer() {
    for (index, case) in answered_cases().into_iter().enumerate() {
        let AnsweredCase {
            handshake,
            approvers,
            min_approvals,
        } = case;
        let label =
            format!("{handshake:?}, {approvers} approvers, MinApprovalsRequired {min_approvals}");
        let harness = Harness::new();
        let team_arn = active_team(
            &harness,
            &format!("answered-approver-{index}"),
            approvers,
            min_approvals,
        )
        .await;
        handshake.request(&harness, &team_arn, &label).await;
        // The answer is held off first, so the session can be read while it is still
        // unanswered however fast the host runs.
        handshake.hold_the_answer_off(&harness, &team_arn);
        let session_arn = handshake.session_arn(&harness, &team_arn, &label).await;

        let (status, asked) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: get session returned {status} with {asked:?}"
        );
        assert_all_unanswered(&asked, approvers, &label);
        let asked_order: Vec<String> = reported_answers(&asked)
            .into_iter()
            .map(|(approver_id, _, _)| approver_id)
            .collect();

        // The approval falls due, at an instant the row fixes rather than at the instant of
        // the call that materialises it.
        let owed_at = SystemTime::now() - Duration::from_secs(10);
        handshake.owe_the_answer_at(&harness, &team_arn, owed_at);

        let recorded = usize::try_from(min_approvals).expect("a positive threshold");
        // Twice: a read publishes what the clock recorded and moves nothing, so the second
        // read reports the same answers as the first.
        for read in 1..=2 {
            let (status, answered) = get_session(&harness, &session_arn).await;
            assert_eq!(
                status, 200,
                "case {label}, read {read}: get session returned {status} with {answered:?}"
            );
            assert_eq!(
                text(&answered, "Status"),
                state::SessionStatus::Approved.as_wire(),
                "case {label}, read {read}: the session must carry the answer that came \
                 due, got {answered:?}"
            );
            let answers = reported_answers(&answered);
            assert_eq!(
                answers
                    .iter()
                    .map(|(approver_id, _, _)| approver_id.clone())
                    .collect::<Vec<_>>(),
                asked_order,
                "case {label}, read {read}: the answer is recorded onto the approvers the \
                 session asked, in the order it lists them, got {answers:?}"
            );
            for (position, (approver_id, response, response_time)) in answers.iter().enumerate() {
                if position < recorded {
                    assert_eq!(
                        response,
                        state::SessionResponse::Approved.as_wire(),
                        "case {label}, read {read}: approver {approver_id} at position \
                         {position} is one of the {recorded} approvals the strategy \
                         requires, expected {}, got {response}",
                        state::SessionResponse::Approved.as_wire()
                    );
                    let reported = response_time.unwrap_or_else(|| {
                        panic!(
                            "case {label}, read {read}: approver {approver_id} answered, so \
                             it carries the instant the approval was due, got none"
                        )
                    });
                    assert!(
                        (reported - epoch_seconds(owed_at)).abs() < INSTANT_SLACK,
                        "case {label}, read {read}: approver {approver_id} must be stamped \
                         with the instant the approval was due, expected {}, got {reported}",
                        epoch_seconds(owed_at)
                    );
                } else {
                    assert_eq!(
                        response,
                        state::SessionResponse::NoResponse.as_wire(),
                        "case {label}, read {read}: approver {approver_id} at position \
                         {position} was not needed, expected {}, got {response}",
                        state::SessionResponse::NoResponse.as_wire()
                    );
                    assert!(
                        response_time.is_none(),
                        "case {label}, read {read}: approver {approver_id} was not needed, \
                         so it carries no response instant, got {response_time:?}"
                    );
                }
            }
        }
    }
}

/// How a session ends with no approval owed in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndedWithout {
    /// `CancelSession` ended it.
    Cancelled,
    /// Its expiration passed before the approval was owed.
    Expired,
}

/// One row of the unanswered table.
struct UnansweredCase {
    handshake: Handshake,
    ended: EndedWithout,
    approvers: usize,
    min_approvals: i64,
}

/// The unanswered table: rows differ along the handshake the session carries, how it ended
/// without the approval, and the team it was asked of.
fn unanswered_cases() -> Vec<UnansweredCase> {
    vec![
        UnansweredCase {
            handshake: Handshake::Update,
            ended: EndedWithout::Cancelled,
            approvers: 3,
            min_approvals: 2,
        },
        UnansweredCase {
            handshake: Handshake::Update,
            ended: EndedWithout::Expired,
            approvers: 1,
            min_approvals: 1,
        },
        UnansweredCase {
            handshake: Handshake::Deletion,
            ended: EndedWithout::Cancelled,
            approvers: 2,
            min_approvals: 2,
        },
        UnansweredCase {
            handshake: Handshake::Deletion,
            ended: EndedWithout::Expired,
            approvers: 4,
            min_approvals: 1,
        },
    ]
}

/// A session that ended before any approval was owed in it leaves every response as it
/// stood: nothing claims an approver answered, and no approver carries a response instant.
#[tokio::test]
async fn a_session_that_ended_before_the_approval_was_owed_leaves_every_response_as_it_stood() {
    for (index, case) in unanswered_cases().into_iter().enumerate() {
        let UnansweredCase {
            handshake,
            ended,
            approvers,
            min_approvals,
        } = case;
        let label = format!("{handshake:?}, {ended:?}, {approvers} approvers");
        let harness = Harness::new();
        let team_arn = active_team(
            &harness,
            &format!("unanswered-approver-{index}"),
            approvers,
            min_approvals,
        )
        .await;
        handshake.request(&harness, &team_arn, &label).await;
        handshake.hold_the_answer_off(&harness, &team_arn);
        let session_arn = handshake.session_arn(&harness, &team_arn, &label).await;

        let owed_at = SystemTime::now() - Duration::from_secs(10);
        match ended {
            EndedWithout::Cancelled => {
                let (status, cancelled) = cancel_session(&harness, &session_arn).await;
                assert_eq!(
                    status, 200,
                    "case {label}: cancel session returned {status} with {cancelled:?}"
                );
            }
            EndedWithout::Expired => {
                expire_session(&harness, &session_arn, owed_at - Duration::from_secs(5));
            }
        }
        // The approval is put to the session only after it has ended, so what the read
        // reports is the answer the record ended with.
        handshake.owe_the_answer_at(&harness, &team_arn, owed_at);

        let (status, session) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label}: get session returned {status} with {session:?}"
        );
        assert!(
            text(&session, "Status") != state::SessionStatus::Approved.as_wire(),
            "case {label}: a session that ended before the approval was owed carries none, \
             got {session:?}"
        );
        assert_all_unanswered(&session, approvers, &label);
    }
}
