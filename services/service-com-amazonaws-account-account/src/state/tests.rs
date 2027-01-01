// SPDX-License-Identifier: CC0-1.0

//! The `PrimaryEmailUpdateStatus` a primary email update carries, read off the
//! record at the instants the clock owes its transitions at rather than by
//! waiting for them.
//!
//! The rule under test: every status this service reports for an update is one
//! of the values its modelled enum declares — the five the generated
//! `PRIMARY_EMAIL_UPDATE_STATUS_VALUES` holds
//! (`smithy_query(query="shape", shape="PrimaryEmailUpdateStatus")`) — and the
//! set an update `StartPrimaryEmailUpdate` records can be carried to spans every
//! one of them a flow of this emulator reaches, the approval-gated status an
//! acceptance on an account the organization protects writes included.
//!
//! This is the one place the set of statuses the service REACHES is checked
//! against the whole modelled enum, so it reads all three paths together; the
//! instants each single path turns on are pinned by the owner of that path
//! (`state/mpa/tests.rs` for the approval session, this crate's integration
//! suites for the wire behaviour of the operations that report the statuses).

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::PRIMARY_EMAIL_UPDATE_STATUS_VALUES;

/// An approval team ARN inside `MpaApprovalTeamArn`'s modelled `@pattern`, whose
/// session the protected acceptance below waits on.
const APPROVAL_TEAM_ARN: &str = "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access";

/// The only `ProtectedActionsVersion` the model admits
/// (`smithy_query(query="shape", shape="ProtectedActionsVersion")`).
const PROTECTED_ACTIONS_VERSION: &str = "V1";

/// The one modelled status no flow of this emulator reaches: nothing here fails
/// an update, so no path below reports `FAILED`. Named so the reachable set is
/// checked against the WHOLE modelled enum rather than against itself — a census
/// short of a value would leave this difference empty.
const UNREACHABLE_STATUS: &str = "FAILED";

/// An instant every case counts its due instants from.
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// An update as `StartPrimaryEmailUpdate` records one at `now`, with the
/// outstanding passcode that call mints.
fn started(now: SystemTime) -> PrimaryEmailUpdate {
    PrimaryEmailUpdate::started("root@example.com".to_string(), new_otp(), now)
}

/// Each path a started update takes reports a status of the modelled enum, and
/// between them they reach every value of it but the one nothing here produces.
#[test]
fn an_update_carries_only_statuses_the_modelled_enum_declares() {
    let now = start();

    // The three paths a started update takes: nobody presents the passcode, an
    // acceptance on an account no team protects, and an acceptance on an account
    // the organization protects with multi-party approval.
    let pending = started(now);

    let mut accepted = started(now);
    accepted.accept(now);

    let mut awaiting_approval = started(now);
    let session_arn = MpaTeam::from_arn(APPROVAL_TEAM_ARN, PROTECTED_ACTIONS_VERSION)
        .expect("the ARN must name an approval team")
        .new_session_arn();
    awaiting_approval.accept_pending_approval(session_arn, None, now);

    let completes_at = now + PRIMARY_EMAIL_UPDATE_COMPLETION;
    let approves_at = now + MPA_APPROVAL_DECISION;
    let completes_after_approval = approves_at + PRIMARY_EMAIL_UPDATE_COMPLETION;
    let tick = Duration::from_millis(1);

    // (case, the update, the instant it is read at, the status it reports)
    let cases: [(&str, &PrimaryEmailUpdate, SystemTime, &str); 8] = [
        (
            "a started update, at the instant it was recorded",
            &pending,
            now,
            PENDING_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "a started update nobody accepts, a day later",
            &pending,
            now + Duration::from_secs(86_400),
            PENDING_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance needing no approval, at the acceptance",
            &accepted,
            now,
            ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance needing no approval, one tick before its completion is due",
            &accepted,
            completes_at - tick,
            ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance needing no approval, at the instant its completion is due",
            &accepted,
            completes_at,
            COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance a team must approve, at the acceptance",
            &awaiting_approval,
            now,
            PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance a team must approve, at the instant the approval is due",
            &awaiting_approval,
            approves_at,
            ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
        (
            "an acceptance a team must approve, one completion span after the approval",
            &awaiting_approval,
            completes_after_approval,
            COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS,
        ),
    ];

    let mut reported: BTreeSet<&str> = BTreeSet::new();
    for (case, update, at, expected) in cases {
        let status = update.settled_status(at);
        assert_eq!(
            status, expected,
            "case {case:?}: expected the status {expected:?}, got {status:?}"
        );
        assert!(
            PRIMARY_EMAIL_UPDATE_STATUS_VALUES.contains(&status),
            "case {case:?}: {status:?} is no value of PrimaryEmailUpdateStatus, which admits \
             {PRIMARY_EMAIL_UPDATE_STATUS_VALUES:?}"
        );
        // The address the update was started for is on the account exactly while
        // the update reports the terminal status, whichever path carried it
        // there.
        let applied = update.settled_address(at).is_some();
        assert_eq!(
            applied,
            status == COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS,
            "case {case:?}: the address change follows the terminal status, got status \
             {status:?} with the address applied {applied:?}"
        );
        reported.insert(status);
    }

    let modelled: BTreeSet<&str> = PRIMARY_EMAIL_UPDATE_STATUS_VALUES.iter().copied().collect();
    let unreached: Vec<&str> = modelled.difference(&reported).copied().collect();
    assert_eq!(
        unreached,
        vec![UNREACHABLE_STATUS],
        "every modelled status but {UNREACHABLE_STATUS:?} is reachable from a started update: \
         reached {reported:?} of the modelled {modelled:?}"
    );
}
