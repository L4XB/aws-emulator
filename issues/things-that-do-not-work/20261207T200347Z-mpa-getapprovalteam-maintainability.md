Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 3075f76fbf0a8d1cbea93535df4f54e6c7319f2a

# The "approvers' answer the clock owes in a session" rule is implemented twice in materialize_due, once per handshake

_Filed: 2026-12-07T20:03:47Z_
_Operation: GetApprovalTeam | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3075f76fbf0a8d1cbea93535df4f54e6c7319f2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due` materialises the approvers' answer to a session twice over, once for the requested-UPDATE handshake and once for the requested-DELETION handshake, with the same four-arm decision copied byte-for-byte apart from which pending record it reads and which `record_*` method it calls.

The rule itself is ONE rule, and this crate says so: the test that pins it states it once for both handshakes, and the crate states the same one-place principle for every other fact a session shares (the path a session is recorded through, the projection of a team approver onto a session approver, the session ceiling, the invitation-response instant). The duplicated decision is the delicate part of the clock: which session statuses count as still-outstanding, that an answer is stamped with the instant it was DUE rather than with `now`, that an already-`APPROVED` session is re-read under the same `due <= now` gate rather than trusted, that an `APPROVED` session whose approval is not yet due owes nothing, and that any other session state is a handshake the team never approved. Two copies of that can drift, and they have already started to: the gate on `approval_due` is spelled two different ways (`if let Some(due) = approval_due` wrapped around the match in the update copy, `Some(due)` destructured in the `let` in the deletion copy).

The fix is to extract the session-side decision once — a helper that, given a session ARN and the instant an answer is owed at, answers either "approved at instant X, with these approver ids" or "this handshake ended without an approval" (and "nothing owed yet") — and leave only the team-side recording (`record_update_approval` / `record_update_failure` vs `record_deletion_approval` / `record_deletion_failure`, and the activation stage the update loop runs afterwards) in the two callers. Every response and every existing test stays unchanged: the computation is identical, only its single statement moves.

## Evidence

Copy 1 — the UPDATE handshake, services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3438-3488:

```
            let Some((session_arn, approval_due)) = self
                .approval_teams
                .get(&team_arn)
                .and_then(ApprovalTeam::outstanding_update)
                .map(|update| (update.update_session_arn.clone(), update.approval_due))
            else {
                continue;
            };
            if let Some(due) = approval_due {
                match self
                    .sessions
                    .get(&session_arn)
                    .map(|session| (session.status, session.completion_time))
                {
                    Some((status, _)) if status.is_outstanding() => {
                        if due <= now {
                            let answered = self
                                .sessions
                                .get_mut(&session_arn)
                                .map_or_else(Vec::new, |session| session.approve(due));
                            if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                                team.record_update_approval(due, &answered);
                            }
                        }
                    }
                    Some((SessionStatus::Approved, completed)) if due <= now => {
                        ...
                            team.record_update_approval(completed.unwrap_or(due), &answered);
                    }
                    Some((SessionStatus::Approved, _)) => {}
                    _ => {
                        if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                            team.record_update_failure();
                        }
                        continue;
                    }
                }
            }
```

Copy 2 — the DELETION handshake, same file, state.rs:3526-3576:

```
            let Some((session_arn, Some(due))) = self
                .approval_teams
                .get(&team_arn)
                .and_then(ApprovalTeam::unapproved_deletion)
                .map(|deletion| (deletion.session_arn.clone(), deletion.approval_due))
            else {
                continue;
            };
            match self
                .sessions
                .get(&session_arn)
                .map(|session| (session.status, session.completion_time))
            {
                Some((status, _)) if status.is_outstanding() => {
                    if due <= now {
                        let answered = self
                            .sessions
                            .get_mut(&session_arn)
                            .map_or_else(Vec::new, |session| session.approve(due));
                        if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                            team.record_deletion_approval(due, &answered);
                        }
                    }
                }
                Some((SessionStatus::Approved, completed)) if due <= now => {
                    ...
                        team.record_deletion_approval(completed.unwrap_or(due), &answered);
                }
                Some((SessionStatus::Approved, _)) => {}
                _ => {
                    if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                        team.record_deletion_failure();
                    }
                }
            }
```

Even the per-arm comments are the same sentence twice. state.rs:3466-3468 (update): "The session already carries the team's approval, which is only ever recorded at the instant it was DUE, so it is read back under the same gate rather than on trust." state.rs:3554-3556 (deletion): "The session already carries the team's approval, which is only ever recorded at the instant it was DUE, so it is read back under the same gate rather than on trust."

That the two are ONE rule is what this crate's own test says — tests/all/clock_owed_order.rs:8-13: "The two changes here are the approvers' answer the clock owes in a session (the approval of a requested team change, the approval of a requested deletion) and that session's own expiration: an answer owed while the session was still open is recorded however long after both instants the next call comes, and only a session that ran out before any answer was owed in it ends unanswered."

And it is the one-place discipline the crate states for every other session-shared fact:
- state.rs:4190-4191 (`start_session`): "Record a NEW session for `team` and answer its ARN — the one path every operation of this service that starts a session goes through."
- state.rs:2280-2282 (`SessionApprover::asking`): "The ONE place a team's [`Approver`] is projected onto the approver record a session asks, so every operation that starts a session carries the same members over"
- state.rs:4170-4173 (`session_ceiling_refusal`): "The ONE place the store's session ceiling is decided and worded, so the operations that start a session cannot drift apart in the count they compare, the comparison they make or the words they refuse with"

The handler this is attributed to reaches the duplicated code directly: services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/get_approval_team.rs:214 `state.materialize_due(::std::time::SystemTime::now());`, and get_approval_team.rs:13-16 names both handshakes as what that call materialises: "the approval of a deletion the team was asked for and the end of the pending window that approval starts, the approval and activation of a change the team was asked for".

Existing test coverage that must stay green and unchanged:
- tests/all/clock_owed_order.rs (both handshakes against the one ordering rule)
- tests/all/clock_due_order.rs, tests/all/clock_due_instant_arithmetic.rs
- tests/all/pending_team_update.rs, tests/all/update_while_a_version_is_outstanding.rs (the update handshake)
- tests/all/active_team_deletion_approval.rs (the deletion handshake, including the cancelled and expired-unanswered endings)
- tests/all/session_execution_status.rs, tests/all/version_delete_refusal_statuses.rs

## Steps to Reproduce

1. Open services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs and read `ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due` from line 3309.
2. Read the requested-UPDATE loop at lines 3431-3510: the `let Some((session_arn, approval_due)) = ... outstanding_update()` fetch, then the four-arm `match` on `(session.status, session.completion_time)` at 3447-3488.
3. Read the requested-DELETION loop at lines 3519-3577: the `let Some((session_arn, Some(due))) = ... unapproved_deletion()` fetch, then the same four-arm `match` on `(session.status, session.completion_time)` at 3534-3576.
4. Compare the two arm-by-arm: `status.is_outstanding()` + `due <= now` -> `session.approve(due)` -> `record_*_approval(due, &answered)`; `(Approved, completed)` + `due <= now` -> `session.approve(due)` -> `record_*_approval(completed.unwrap_or(due), &answered)`; `(Approved, _)` -> no-op; `_` -> `record_*_failure()`. Only the `record_*` method names differ.
5. Note the already-divergent spelling of the one gate: the update copy wraps the match in `if let Some(due) = approval_due` (state.rs:3446) while the deletion copy destructures `Some(due)` in its `let` (state.rs:3526).
6. Confirm the two are one rule from tests/all/clock_owed_order.rs:8-13, which states it once for both handshakes, and from state.rs:4190-4191 / 2280-2282 / 4170-4173, where the crate states the same one-place discipline for every other session-shared fact.
