Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d

# Three session-handler headers still name StartApprovalTeamBaseline as the recorder of every stored Session, which state.rs, two sibling handlers and their own code contradict

_Filed: 2026-12-26T07:03:50Z_
_Operation: CancelSession | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CancelSession`, `GetSession` and `ListSessions` each state, in their module headers, that the session record they act on is the one `StartApprovalTeamBaseline` wrote — `get_session.rs` goes further and calls it "the one place a session of this service comes into being".

That is false in this crate: THREE operations record a session, all through `ComAmazonawsMpaAwsfluffycoreserviceState::start_session` — `StartApprovalTeamBaseline` (baseline), `UpdateApprovalTeam` (the update session a requested change is put in) and `StartActiveApprovalTeamDeletion` (the deletion session). `state.rs`'s `SessionKind` doc enumerates exactly those three, and `start_approval_team_baseline.rs`'s own header was already corrected to say so ("THREE operations of this model put a request to a team's approvers and so start a session"). The three session handlers' headers were not.

The claim is contradicted by the handlers' own code as well: `CancelSession` resolves ANY visible session and cancels it whatever its kind, and `delete_inactive_approval_team_version.rs` tells callers to use `CancelSession` precisely to end an UPDATE session or a requested DELETION's session. `GetSession` and `ListSessions` both report `ActionName` as `session.kind.action_name()`, which answers `UpdateApprovalTeam` or `StartActiveApprovalTeamDeletion` for the two kinds the headers say do not exist.

This is the reader-facing invariant someone relies on when deciding where a session-wide rule belongs (the already-fixed session-ceiling and header issues on `StartApprovalTeamBaseline` existed for exactly that reason). Correcting the three sentences to the wording `start_approval_team_baseline.rs` and `state.rs` already carry changes no response and no test.

## Evidence

The false claim, copy 1 — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/cancel_session.rs:5-7`:
```
//! Cancels the approval session the request's `SessionArn` names: the stored
//! [`crate::state::Session`] `StartApprovalTeamBaseline` recorded is put into the terminal
//! `CANCELLED` status and stamped with its completion instant
```
Copy 2 — `src/ops/get_session.rs:13-15`:
```
//! Every member is read off the stored [`crate::state::Session`] that
//! `StartApprovalTeamBaseline` recorded — the one place a session of this service comes
//! into being — so nothing in the answer is this handler's own.
```
Copy 3 — `src/ops/list_sessions.rs:7-9`:
```
//! Every member of a reported entry is read off the record the model documents it
//! against. All but one are the [`crate::state::Session`] record
//! `StartApprovalTeamBaseline` wrote, so a listed session can never disagree with what
```
The corrected copy in the same crate — `src/ops/start_approval_team_baseline.rs:5-12`:
```
//! [`crate::state`], where `GetSession` reads it back. THREE operations of this model put
//! a request to a team's approvers and so start a session — this one, `UpdateApprovalTeam`
//! and `StartActiveApprovalTeamDeletion` ([`crate::state::SessionKind`] enumerates them) —
//! and all three record it through the one path
//! [`crate::state::ComAmazonawsMpaAwsfluffycoreserviceState::start_session`]
```
The state module naming the three minters — `src/state.rs:2314-2318`:
```
/// Three operations of this model put a request to a team's approvers:
/// `StartApprovalTeamBaseline` starts a baseline session, `UpdateApprovalTeam` puts the
/// change it was asked for to the team that has to approve it, and
/// `StartActiveApprovalTeamDeletion` puts the deletion of an active team to it
```
The two sibling handlers that really record one — `src/ops/update_approval_team.rs:499-501`:
```
            let Some(session_arn) = state.start_session(
                crate::state::SessionKind::Update,
```
and `src/ops/start_active_approval_team_deletion.rs:314-316`:
```
                let Some(session_arn) = state.start_session(
                    crate::state::SessionKind::Deletion,
```
CancelSession's own code, which cancels a session of ANY kind — `src/ops/cancel_session.rs:211-219`:
```
        let session = state
            .visible_session_mut(&input.session_arn)
            .map_err(CancelSessionErrorModeled::AccessDeniedException)?;

        match session.status {
            crate::state::SessionStatus::Creating | crate::state::SessionStatus::Pending => {
                session.cancel(now);
            }
```
and the crate instructing callers to use it on a non-baseline session — `src/ops/delete_inactive_approval_team_version.rs:260-263`:
```
            Self::AbandonRequestedBySession => {
                "a version awaiting the team's approval is abandoned by cancelling its \
                 update session with CancelSession"
            }
```
and `:279-283` (`AbandonDeletionBySession`: "abandoned by cancelling its approval session with CancelSession").

The reads answering for the other two kinds — `src/ops/get_session.rs:282` `action_name: Some(session.kind.action_name().to_string()),` and `src/ops/list_sessions.rs:354` the same, over `src/state.rs:2335-2341` where `action_name()` returns `"UpdateApprovalTeam"` / `"StartActiveApprovalTeamDeletion"`.

Test coverage a doc-only fix must leave untouched: `tests/all/pending_team_update.rs:1248` cancels an UPDATE session (`cancel_session(&harness, &update_session)`), `tests/all/active_team_deletion_approval.rs:433` cancels a DELETION session, and `tests/all/session_cancellation.rs`, `tests/all/session_listing.rs`, `tests/all/session_execution_status.rs` pin the three handlers' answers.

## Steps to Reproduce

1. Read services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/cancel_session.rs:5-7, src/ops/get_session.rs:13-15 and src/ops/list_sessions.rs:7-9: each says the stored Session it acts on is the record `StartApprovalTeamBaseline` wrote, and get_session.rs calls that operation "the one place a session of this service comes into being".
2. grep -n 'start_session(' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops — three handlers call it: start_approval_team_baseline.rs, update_approval_team.rs:499 (SessionKind::Update) and start_active_approval_team_deletion.rs:314 (SessionKind::Deletion).
3. Read src/state.rs:2314-2318 and src/ops/start_approval_team_baseline.rs:5-12: both enumerate three session-starting operations, so one copy of the rule has been corrected and three have not.
4. Read src/ops/cancel_session.rs:211-219: the handler cancels whatever session the ARN resolves to, with no kind test, and src/ops/delete_inactive_approval_team_version.rs:260-263 instructs callers to cancel an UPDATE session with CancelSession.
5. Read src/ops/get_session.rs:282 / src/ops/list_sessions.rs:354 with src/state.rs:2335-2341: both reads report ActionName as `UpdateApprovalTeam` or `StartActiveApprovalTeamDeletion` for sessions the headers say StartApprovalTeamBaseline recorded.
