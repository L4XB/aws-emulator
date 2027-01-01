// SPDX-License-Identifier: CC0-1.0

//! The multi-party approval state rules, driven directly over the store so each
//! clock-owed transition is exercised at the instants it is owed at rather than
//! by waiting for them.
//!
//! The rules under test, each stated by this service's own model:
//!
//! 1. An `MpaApprovalTeamArn` names a Region and a team, and every approval
//!    session this emulator mints for that team is a resource of that Region and
//!    names that team — the layout `MpaSessionArn`'s `@pattern` states. A value
//!    that is not an approval team ARN names no team.
//! 2. A configuration request does not change the configuration: the requested
//!    team takes effect — and a removal's absence of one — only from the instant
//!    the clock owes its sessions a decision, which is the one question
//!    [`MpaConfiguration::settled`] answers for every reader and every writer.
//! 3. The primary-email operations whose `AccountId` documentation says omitting
//!    the member "is supported when the caller is the management account of an
//!    organization that has multi-party approval enabled" resolve the standalone
//!    call only while a team is associated; a named account resolves as it
//!    always did, the caller's own id included.
//! 4. An acceptance on a protected account reports `PENDING_APPROVAL` until the
//!    session it started is approved, is `ACCEPTED` from that instant, and
//!    `COMPLETED` one completion span later — the address changing "only after
//!    the session is approved".
//!
//! The wire behaviour of the operations these rules serve is covered end to end
//! in this crate's integration suites.

use std::time::{Duration, SystemTime};

use super::*;
use crate::state::{
    ComAmazonawsAccountAccountState, PrimaryEmailUpdate, ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
    COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS, PRIMARY_EMAIL_UPDATE_COMPLETION,
};

/// Approval team ARNs spanning what `MpaApprovalTeamArn`'s `@pattern`
/// (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$`,
/// from `smithy_query(query="operation", operation="PutMpaConfiguration")`)
/// admits, each with the Region and the team name it carries: Regions of
/// different length, different 12-digit accounts, a partition suffix, and team
/// names using each admitted punctuation class, down to one character.
const APPROVAL_TEAMS: [(&str, &str, &str); 4] = [
    (
        "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access",
        "us-east-1",
        "root-access",
    ),
    (
        "arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2",
        "eu-west-2",
        "Team.One_2",
    ),
    (
        "arn:aws:mpa:ap-southeast-4:999999999999:approval-team/a",
        "ap-southeast-4",
        "a",
    ),
    (
        "arn:aws-us-gov:mpa:us-gov-west-1:000000000001:approval-team/gov.team-01",
        "us-gov-west-1",
        "gov.team-01",
    ),
];

/// The only `ProtectedActionsVersion` the model admits
/// (`smithy_query(query="shape", shape="ProtectedActionsVersion")`).
const PROTECTED_ACTIONS_VERSION: &str = "V1";

/// A member account id inside `AccountId`'s `^\d{12}$` that is not the caller's
/// own account.
const MEMBER_ACCOUNT: &str = "111111111111";

/// An instant every case counts its due instants from.
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// The team `team_arn` names, at the one modelled protected-actions version.
fn team(case: &str, team_arn: &str) -> MpaTeam {
    MpaTeam::from_arn(team_arn, PROTECTED_ACTIONS_VERSION)
        .unwrap_or_else(|| panic!("case {case:?}: {team_arn:?} must name an approval team"))
}

/// Assert `arn` is an approval session of the team `expected_region` and
/// `expected_team` name, as `MpaSessionArn`'s `@pattern`
/// (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$`)
/// lays it out.
fn assert_session_arn(case: &str, arn: &str, expected_region: &str, expected_team: &str) {
    let segments: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(
        segments.len(),
        6,
        "case {case:?}: expected a six-segment ARN, got {arn:?}"
    );
    assert_eq!(
        (segments[0], segments[2], segments[3]),
        ("arn", "mpa", expected_region),
        "case {case:?}: expected an mpa resource of {expected_region}, got {arn:?}"
    );
    assert!(
        segments[4].len() == 12 && segments[4].bytes().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a 12-digit account segment, got {arn:?}"
    );
    let session = segments[5]
        .strip_prefix("session/")
        .unwrap_or_else(|| panic!("case {case:?}: expected a session resource, got {arn:?}"));
    let (named_team, session_id) = session
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected session/<team>/<id>, got {arn:?}"));
    assert_eq!(
        named_team, expected_team,
        "case {case:?}: expected the session of team {expected_team:?}, got {arn:?}"
    );
    assert!(
        !session_id.is_empty()
            && session_id.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '_' || character == '-'
            }),
        "case {case:?}: expected a session id the pattern admits, got {arn:?}"
    );
    assert!(
        (20..=2048).contains(&arn.chars().count()),
        "case {case:?}: the ARN must satisfy the modelled @length(min: 20, max: 2048), got {arn:?}"
    );
}

/// Every team ARN the pattern admits names its Region and its team, and the
/// sessions minted for it are that team's — a fresh one each time.
#[test]
fn an_approval_team_arn_names_the_region_and_team_its_sessions_belong_to() {
    for (team_arn, region, team_name) in APPROVAL_TEAMS {
        let case = format!("the team {team_arn}");
        let parsed = team(&case, team_arn);
        assert_eq!(
            (
                parsed.region.as_str(),
                parsed.team_name.as_str(),
                parsed.team_arn.as_str(),
                parsed.protected_actions_version.as_str(),
            ),
            (region, team_name, team_arn, PROTECTED_ACTIONS_VERSION),
            "case {case:?}: expected the ARN's own Region and team, got {parsed:?}"
        );

        let first = parsed.new_session_arn();
        let second = parsed.new_session_arn();
        assert_session_arn(&case, &first, region, team_name);
        assert_session_arn(&case, &second, region, team_name);
        assert_ne!(
            first, second,
            "case {case:?}: two sessions of one team must not share an ARN"
        );
    }
}

/// A value that is not an approval team ARN names no team, so nothing is minted
/// for it.
#[test]
fn a_value_that_is_not_an_approval_team_arn_names_no_team() {
    // (case, the value) — each row breaks one part of the modelled layout.
    let cases: [(&str, &str); 6] = [
        ("the empty string", ""),
        ("a bare team name", "root-access"),
        (
            "an ARN of another service",
            "arn:aws:iam:us-east-1:000000000000:approval-team/root-access",
        ),
        (
            "an mpa ARN naming a session rather than a team",
            "arn:aws:mpa:us-east-1:000000000000:session/root-access/abc",
        ),
        (
            "an mpa ARN with no Region",
            "arn:aws:mpa::000000000000:approval-team/root-access",
        ),
        (
            "an mpa ARN whose team name is empty",
            "arn:aws:mpa:us-east-1:000000000000:approval-team/",
        ),
    ];

    for (case, value) in cases {
        assert!(
            MpaTeam::from_arn(value, PROTECTED_ACTIONS_VERSION).is_none(),
            "case {case:?}: {value:?} must name no approval team"
        );
    }
}

/// A configuration request changes nothing until the clock owes its sessions a
/// decision, and from that instant the configuration it asked for is the one in
/// effect: the requested team for a put, and no team at all for a removal.
#[test]
fn a_configuration_request_takes_effect_only_once_its_decision_is_due() {
    let now = start();
    // (case, the request, the team in effect once it is approved)
    let first = team("enabling", APPROVAL_TEAMS[0].0);
    let second = team("changing", APPROVAL_TEAMS[1].0);
    let cases: Vec<(&str, MpaConfiguration, Option<&str>)> = vec![
        (
            "enabling multi-party approval",
            MpaConfiguration {
                team: None,
                request: Some(MpaConfigurationRequest::put(
                    first.clone(),
                    None,
                    None,
                    None,
                    now,
                )),
            },
            Some(APPROVAL_TEAMS[0].0),
        ),
        (
            "changing the associated team",
            MpaConfiguration {
                team: Some(first.clone()),
                request: Some(MpaConfigurationRequest::put(
                    second,
                    Some(&first),
                    None,
                    None,
                    now,
                )),
            },
            Some(APPROVAL_TEAMS[1].0),
        ),
        (
            "removing multi-party approval",
            MpaConfiguration {
                team: Some(first.clone()),
                request: Some(MpaConfigurationRequest::delete(&first, None, None, now)),
            },
            None,
        ),
    ];

    for (case, configuration, approved_team) in cases {
        let before = configuration.team.as_ref().map(|team| team.team_arn.clone());
        let due = now + MPA_APPROVAL_DECISION;

        // Every instant before the decision is due reports the configuration
        // that was in effect when the request started.
        for (moment, at) in [
            ("the instant the request started", now),
            ("one tick before the decision is due", due - Duration::from_millis(1)),
        ] {
            let settled = configuration.settled(at);
            assert_eq!(
                settled.team.as_ref().map(|team| team.team_arn.clone()),
                before,
                "case {case:?} at {moment}: the change must not take effect yet"
            );
            assert_eq!(
                settled
                    .request
                    .as_ref()
                    .map(|request| request.status.clone()),
                Some(PENDING_REQUEST_STATUS.to_string()),
                "case {case:?} at {moment}: the request must still be pending"
            );
            assert!(
                configuration.pending_request(at).is_some(),
                "case {case:?} at {moment}: a pending request blocks another change"
            );
        }

        // From the due instant on, the configuration it asked for is the one in
        // effect and the request is approved, dated at that instant.
        for (moment, at) in [
            ("the instant the decision is due", due),
            ("well after the decision is due", due + Duration::from_secs(3_600)),
        ] {
            let settled = configuration.settled(at);
            assert_eq!(
                settled.team.as_ref().map(|team| team.team_arn.as_str()),
                approved_team,
                "case {case:?} at {moment}: expected {approved_team:?} in effect"
            );
            let request = settled
                .request
                .as_ref()
                .unwrap_or_else(|| panic!("case {case:?} at {moment}: the request is still held"));
            assert_eq!(
                (request.status.as_str(), request.completed_at),
                (APPROVED_REQUEST_STATUS, Some(due)),
                "case {case:?} at {moment}: the request must be approved as of its due instant"
            );
            assert!(
                configuration.pending_request(at).is_none(),
                "case {case:?} at {moment}: a decided request blocks nothing"
            );
        }

        // Materialising it writes exactly what a reader already answered, and
        // doing it twice changes nothing further.
        let mut materialised = configuration.clone();
        materialised.settle(due);
        let settled_twice = {
            let mut again = materialised.clone();
            again.settle(due + Duration::from_secs(1));
            again
        };
        assert_eq!(
            (
                materialised.team.as_ref().map(|team| team.team_arn.as_str()),
                materialised
                    .request
                    .as_ref()
                    .map(|request| request.status.as_str()),
                settled_twice
                    .request
                    .as_ref()
                    .map(|request| request.completed_at),
            ),
            (
                approved_team,
                Some(APPROVED_REQUEST_STATUS),
                Some(Some(due)),
            ),
            "case {case:?}: settling must be idempotent and match what a reader answers"
        );
    }
}

/// A put asks the requested team, and the team currently associated as well when
/// it changes an existing configuration; a removal asks only the associated team
/// and requests none.
#[test]
fn a_request_starts_one_session_per_team_that_has_to_decide() {
    let now = start();
    let first = team("the associated team", APPROVAL_TEAMS[0].0);
    let second = team("the requested team", APPROVAL_TEAMS[1].0);

    let enabling = MpaConfigurationRequest::put(second.clone(), None, None, None, now);
    assert_session_arn(
        "enabling",
        enabling
            .new_team_session_arn
            .as_deref()
            .expect("enabling asks the requested team"),
        APPROVAL_TEAMS[1].1,
        APPROVAL_TEAMS[1].2,
    );
    assert!(
        enabling.current_team_session_arn.is_none(),
        "enabling multi-party approval has no current team to ask, got {:?}",
        enabling.current_team_session_arn
    );

    let changing = MpaConfigurationRequest::put(second, Some(&first), None, None, now);
    assert_session_arn(
        "changing, the requested team",
        changing
            .new_team_session_arn
            .as_deref()
            .expect("changing asks the requested team"),
        APPROVAL_TEAMS[1].1,
        APPROVAL_TEAMS[1].2,
    );
    assert_session_arn(
        "changing, the associated team",
        changing
            .current_team_session_arn
            .as_deref()
            .expect("changing asks the associated team"),
        APPROVAL_TEAMS[0].1,
        APPROVAL_TEAMS[0].2,
    );

    let removing = MpaConfigurationRequest::delete(&first, None, None, now);
    assert_session_arn(
        "removing",
        removing
            .current_team_session_arn
            .as_deref()
            .expect("removing asks the associated team"),
        APPROVAL_TEAMS[0].1,
        APPROVAL_TEAMS[0].2,
    );
    assert!(
        removing.new_team_session_arn.is_none() && removing.requested_team.is_none(),
        "a removal asks for no team, got {:?}",
        removing
    );
}

/// A retried `ClientToken` is recognised as the request it made; the same token
/// carrying ANY different parameter — the operation, the team, or the comment
/// the approvers are shown — is not.
#[test]
fn a_client_token_recognises_only_the_request_it_made() {
    let now = start();
    let requested = team("the requested team", APPROVAL_TEAMS[0].0);
    let other = team("another team", APPROVAL_TEAMS[1].0);
    let token = "11111111-2222-3333-4444-555555555555";
    let comment = "enabling multi-party approval";
    let request = MpaConfigurationRequest::put(
        requested.clone(),
        None,
        Some(token.to_string()),
        Some(comment.to_string()),
        now,
    );

    // (case, the operation retried, the team it asks for, the comment it
    // carries, whether it replays)
    type RetryCase<'a> = (&'a str, &'a str, Option<&'a MpaTeam>, Option<&'a str>, bool);
    let cases: Vec<RetryCase<'_>> = vec![
        (
            "the same put",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&requested),
            Some(comment),
            true,
        ),
        (
            "a put asking for another team",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&other),
            Some(comment),
            false,
        ),
        (
            "a put asking for no team at all",
            PUT_MPA_CONFIGURATION_OPERATION,
            None,
            Some(comment),
            false,
        ),
        (
            "a put explained by another comment",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&requested),
            Some("a completely different reason"),
            false,
        ),
        (
            "a put whose comment differs only in case",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&requested),
            Some("Enabling multi-party approval"),
            false,
        ),
        (
            "a put carrying an empty comment",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&requested),
            Some(""),
            false,
        ),
        (
            "a put carrying no comment at all",
            PUT_MPA_CONFIGURATION_OPERATION,
            Some(&requested),
            None,
            false,
        ),
        (
            "a removal carrying the token",
            DELETE_MPA_CONFIGURATION_OPERATION,
            None,
            Some(comment),
            false,
        ),
    ];

    for (case, operation, asked_for, explained_by, replays) in cases {
        assert_eq!(
            request.replays(operation, token, asked_for, explained_by),
            replays,
            "case {case:?}: expected replays={replays}"
        );
        assert!(
            request.carries_token(token),
            "case {case:?}: the request was made with this token whatever it asked for"
        );
    }
    assert!(
        !request.carries_token("another-token"),
        "a token the request was not made with recognises nothing"
    );

    // The comment counts in BOTH directions: a record that carried none is not
    // retried by a call that adds one, and a removal — whose comment is its only
    // parameter beside the token — follows exactly the same rule.
    let uncommented = MpaConfigurationRequest::put(
        requested.clone(),
        None,
        Some(token.to_string()),
        None,
        now,
    );
    let removal = MpaConfigurationRequest::delete(&requested, Some(token.to_string()), None, now);
    // (case, the record, the comment the retry carries, whether it replays)
    let additions: Vec<(&str, &MpaConfigurationRequest, Option<&str>, bool)> = vec![
        ("a put retried with no comment", &uncommented, None, true),
        (
            "a put retried with a comment added",
            &uncommented,
            Some(comment),
            false,
        ),
        ("a removal retried as it was", &removal, None, true),
        (
            "a removal retried with a comment added",
            &removal,
            Some(comment),
            false,
        ),
    ];
    for (case, record, explained_by, replays) in additions {
        let asked_for = record.requested_team.as_ref();
        assert_eq!(
            record.replays(&record.operation, token, asked_for, explained_by),
            replays,
            "case {case:?}: expected replays={replays}"
        );
    }
}

/// The standalone primary-email call resolves to the calling account only while a
/// team is associated; a named account resolves as it always did.
#[test]
fn the_standalone_primary_email_call_resolves_only_under_multi_party_approval() {
    let now = start();
    let own = default_account_id().to_string();
    let mut store = ComAmazonawsAccountAccountState::default();

    // With no team associated the standalone call is the modelled authorization
    // refusal, while naming an account is untouched by the rule.
    assert!(
        store.protected_target_account_id(None, now).is_err(),
        "with no team associated the standalone call must be refused"
    );
    assert_eq!(
        store
            .protected_target_account_id(Some(MEMBER_ACCOUNT), now)
            .ok(),
        Some(MEMBER_ACCOUNT.to_string()),
        "a named member account resolves to itself"
    );
    assert!(
        store.protected_target_account_id(Some(&own), now).is_err(),
        "the caller's own id is still the refusal that member's documentation states"
    );

    // A team the clock has already put in effect admits it.
    let requested = team("the team", APPROVAL_TEAMS[0].0);
    let due = now + MPA_APPROVAL_DECISION;
    store
        .own_account_mut(now)
        .expect("the caller's own account is always held")
        .mpa = MpaConfiguration {
        team: None,
        request: Some(MpaConfigurationRequest::put(requested, None, None, None, now)),
    };
    assert!(
        store
            .protected_target_account_id(None, due - Duration::from_millis(1))
            .is_err(),
        "a team whose session has not been approved yet protects nothing"
    );
    assert_eq!(
        store.protected_target_account_id(None, due).ok(),
        Some(own.clone()),
        "once the team is in effect the standalone call lands on the calling account"
    );
    assert_eq!(
        store.settled_approval_team(due).map(|team| team.team_arn),
        Some(APPROVAL_TEAMS[0].0.to_string()),
        "the team in effect is the management account's"
    );
}

/// An acceptance that started an approval session reports `PENDING_APPROVAL`
/// until the session is approved, `ACCEPTED` from that instant, and `COMPLETED`
/// one completion span later — with the address following the same instants.
#[test]
fn an_acceptance_awaiting_approval_follows_its_session() {
    let now = start();
    let address = "approved@example.com";
    let mut update = PrimaryEmailUpdate::started(address.to_string(), "a1B2c3".to_string(), now);
    let session_arn = team("the team", APPROVAL_TEAMS[0].0).new_session_arn();
    update.accept_pending_approval(session_arn.clone(), None, now);

    let approved_at = now + MPA_APPROVAL_DECISION;
    let completed_at = approved_at + PRIMARY_EMAIL_UPDATE_COMPLETION;
    // (case, the instant, the status, the session status, the address the update
    // has already put on the account)
    let cases: Vec<(&str, SystemTime, &str, &str, Option<&str>)> = vec![
        (
            "the instant it was accepted",
            now,
            PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS,
            PENDING_APPROVAL_SESSION_STATUS,
            None,
        ),
        (
            "one tick before the approval is due",
            approved_at - Duration::from_millis(1),
            PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS,
            PENDING_APPROVAL_SESSION_STATUS,
            None,
        ),
        (
            "the instant the approval is due",
            approved_at,
            ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
            APPROVED_SESSION_STATUS,
            None,
        ),
        (
            "one tick before the completion is due",
            completed_at - Duration::from_millis(1),
            ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
            APPROVED_SESSION_STATUS,
            None,
        ),
        (
            "the instant the completion is due",
            completed_at,
            COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS,
            APPROVED_SESSION_STATUS,
            Some(address),
        ),
        (
            "well after the completion is due",
            completed_at + Duration::from_secs(3_600),
            COMPLETED_PRIMARY_EMAIL_UPDATE_STATUS,
            APPROVED_SESSION_STATUS,
            Some(address),
        ),
    ];

    for (case, at, status, session_status, applied) in cases {
        let reported = update.settled_mpa_status(at);
        assert_eq!(
            (
                update.settled_status(at),
                reported
                    .as_ref()
                    .and_then(|mpa| mpa.status.as_deref())
                    .unwrap_or_default(),
                reported
                    .as_ref()
                    .and_then(|mpa| mpa.session_arn.as_deref())
                    .unwrap_or_default(),
                update.settled_address(at),
            ),
            (status, session_status, session_arn.as_str(), applied),
            "case {case:?}: the update and its session must agree with the clock"
        );
        assert!(
            update.change_is_owed(),
            "case {case:?}: the stored record still owes its change until it is settled"
        );
    }

    // Materialising the approval writes what a reader already answered, and the
    // completion then follows from the session's own instant.
    let mut settled = update.clone();
    assert_eq!(
        settled.settle(approved_at),
        None,
        "the completion is not owed at the instant the approval is"
    );
    assert_eq!(
        (settled.settled_status(approved_at), settled.completes_at),
        (ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS, Some(completed_at)),
        "settling the approval must owe the completion a span later, got {settled:?}"
    );
    assert_eq!(
        settled.settle(completed_at),
        Some(address.to_string()),
        "settling at the completion instant answers the address the account takes on"
    );
    assert!(
        !settled.change_is_owed(),
        "a completed update owes nothing further, got {settled:?}"
    );

    // An acceptance that needed no approval reports no session at all.
    let mut direct = PrimaryEmailUpdate::started(address.to_string(), "a1B2c3".to_string(), now);
    direct.accept(now);
    assert!(
        direct.settled_mpa_status(now).is_none()
            && direct.settled_status(now) == ACCEPTED_PRIMARY_EMAIL_UPDATE_STATUS,
        "an acceptance with no team associated is the plain ACCEPTED one, got {direct:?}"
    );
}
