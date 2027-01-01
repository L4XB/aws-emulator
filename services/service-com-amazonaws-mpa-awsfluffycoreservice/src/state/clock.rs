// SPDX-License-Identifier: CC0-1.0

//! The pass that materialises the changes this service's CLOCK owes.
//!
//! The rule, WHO runs this pass and which change each class of due instant stands for are
//! stated once, in [`super`]'s clock section; this module is only where the pass itself
//! lives, so the state module root stays the place those rules are read.

use super::*;

impl ComAmazonawsMpaAwsfluffycoreserviceState {
    /// The approvers' answer the clock owes at `now` in the session at `session_arn`, whose
    /// answer is owed at `due` — the ONE place that decision is made, so the handshakes a
    /// team's approvers are asked to answer in a session (a requested change, a requested
    /// deletion) cannot drift apart in which session statuses count as still-outstanding,
    /// in the instant an answer is stamped with, or in what a session in any other state
    /// means. Each caller is left with only its own side of the handshake to record.
    ///
    /// The answer is stamped with the instant it was DUE, never with `now`, so a
    /// materialised value does not move between reads. A session that already carries the
    /// team's approval is only ever stamped that way too, so it is read back under the
    /// same `due <= now` gate rather than on trust, and keeps the completion instant it
    /// was recorded with.
    pub(super) fn owed_session_answer(
        &mut self,
        session_arn: &str,
        due: SystemTime,
        now: SystemTime,
    ) -> OwedSessionAnswer {
        let Some((status, completed)) = self
            .sessions
            .get(session_arn)
            .map(|session| (session.status, session.completion_time))
            .filter(|(status, _)| status.is_outstanding() || *status == SessionStatus::Approved)
        else {
            return OwedSessionAnswer::NeverApproved;
        };
        if due > now {
            return OwedSessionAnswer::NothingYet;
        }
        let at = completed
            .filter(|_| status == SessionStatus::Approved)
            .unwrap_or(due);
        let answered = self
            .sessions
            .get_mut(session_arn)
            .map_or_else(Vec::new, |session| session.approve(due));
        OwedSessionAnswer::Approved { at, answered }
    }

    /// Apply every change the clock already owes at `now`, so a caller that runs this pass
    /// works on a store that is current. Idempotent, and a no-op when nothing is due. WHICH
    /// callers run it is the module header's rule ("The clock, and who materialises it"),
    /// stated there and not restated here.
    ///
    /// Only clock-owed changes happen here: an invitation response that has come due, the
    /// approval and activation of a change a team was asked for, the approval of a
    /// deletion it was asked for, and the removal an APPROVED deletion owes once its
    /// pending window has run out. Nothing a caller has to ask for.
    ///
    /// Carrying out one of those actions is also what records its session's execution
    /// ([`Session::record_execution`]), so a session reports the action it approves as
    /// `EXECUTED` from the instant this store really applied it.
    ///
    /// What is owed is applied in the order the CLOCK made it due, not in the order this
    /// function walks the store, so the outcome depends on `now` alone and not on when the
    /// request that materialises it happens to arrive: where two changes bear on the same
    /// record — the approvers' answer to a session and that session's expiration — the one
    /// that fell due first is applied first, and the later one acts on its result.
    ///
    /// A removal the clock owes is carried out only while the rule that permits it still
    /// holds at the instant it comes due, read out of the store here and not out of the
    /// request that scheduled it: an identity source an approver record this store holds
    /// authenticates through is in use, so it keeps its record and its owed removal
    /// ([`ComAmazonawsMpaAwsfluffycoreserviceState::team_arn_using_identity_source`]).
    pub fn materialize_due(&mut self, now: SystemTime) {
        for team in self.approval_teams.values_mut() {
            // The approvers of the team AND of the change it has been asked to approve
            // (`ApprovalTeam::approver_records_mut`): an approver that change ADDS is
            // invited when the change is requested, so its response comes due while the
            // change is still waiting.
            for approver in team.approver_records_mut() {
                if approver.primary_identity_status != ApproverIdentityStatus::Pending {
                    continue;
                }
                let Some(due) = approver.invitation_response_due else {
                    continue;
                };
                if due > now {
                    continue;
                }
                // The response is stamped with the instant it was DUE, not with
                // `now`, so a materialised value does not move between reads.
                approver.primary_identity_status = ApproverIdentityStatus::Accepted;
                approver.response_time = Some(due);
                approver.last_activity = Some(ApproverLastActivity::RespondedToInvitation);
                approver.last_activity_time = Some(due);
                approver.invitation_response_due = None;
            }

            // A team is active once every approver has accepted their invitation. A team
            // with NO approvers never activates: `Approvers` is `length(1..20)`, so such
            // a team cannot be created, and a vacuous `all()` must not promote one. A team
            // that is `PENDING` because a change is waiting on its approvers is not
            // waiting on an invitation, so its activation is the change's, below.
            if team.status == TeamStatus::Pending
                && team.outstanding_update().is_none()
                && !team.approvers.is_empty()
                && team
                    .approvers
                    .iter()
                    .all(|a| a.primary_identity_status == ApproverIdentityStatus::Accepted)
            {
                team.status = TeamStatus::Active;
                team.status_code = None;
            }
        }

        // A new identity source is ACTIVE once its activation comes due.
        for source in self.identity_sources.values_mut() {
            if source.status != IdentitySourceStatus::Creating {
                continue;
            }
            let Some(due) = source.activation_due else {
                continue;
            };
            if due > now {
                continue;
            }
            source.activate();
        }

        // The instant the approvers' answer is owed at, per session the clock owes one in:
        // a requested change's approval ([`PendingTeamUpdate::approval_due`]) and a
        // requested deletion's ([`PendingTeamDeletion::approval_due`]). It is read BEFORE
        // the endings below, because what the clock owes is owed in the order it fell due,
        // not in the order this function happens to walk the store: an answer owed while
        // the session was still open is the earlier change, so the session carries that
        // answer (the loops below record it) instead of ending unanswered, however long
        // after both instants the next request arrives.
        let answers_owed: BTreeMap<&str, SystemTime> = self
            .approval_teams
            .values()
            .flat_map(|team| {
                let update = team.outstanding_update().and_then(|update| {
                    update
                        .approval_due
                        .map(|due| (update.update_session_arn.as_str(), due))
                });
                let deletion = team.unapproved_deletion().and_then(|deletion| {
                    deletion
                        .approval_due
                        .map(|due| (deletion.session_arn.as_str(), due))
                });
                update.into_iter().chain(deletion)
            })
            .collect();

        for session in self.sessions.values_mut() {
            // A new session is PENDING — waiting on its approvers — once its activation
            // comes due.
            if session.status == SessionStatus::Creating
                && session.activation_due.is_some_and(|due| due <= now)
            {
                session.status = SessionStatus::Pending;
                session.activation_due = None;
            }

            // A session no approver answered before its expiration is over: it FAILED,
            // with the `EXPIRED` status code, and completed at the instant it expired.
            // The completion is stamped with the DUE instant, not with `now`, so a
            // materialised value does not move between reads. Nothing claims an approver
            // answered: every response stays `NO_RESPONSE`.
            //
            // A session whose answer the clock owed BEFORE that expiration was answered
            // while it was still open, so the expiration pre-empts nothing: it is left
            // outstanding for the loops below to record the answer in, and only a session
            // no answer was owed in before it ran out ends unanswered.
            if session.status.is_outstanding()
                && session.expiration_time <= now
                && answers_owed
                    .get(session.arn.as_str())
                    .is_none_or(|due| *due >= session.expiration_time)
            {
                session.status = SessionStatus::Failed;
                session.status_code = Some(SessionStatusCode::Expired);
                session.completion_time = Some(session.expiration_time);
                session.activation_due = None;
            }
        }

        // The change a team's approvers were asked to approve: their approval comes due
        // first, then the activation of the configuration it carries. A session that ended
        // BEFORE that approval was owed — cancelled, or run out unanswered — is a change
        // the team never approved, so the team keeps the configuration it has; a session
        // whose expiration fell due only afterwards was left outstanding above, so the
        // approval the clock owed first is recorded here.
        let requested: Vec<String> = self
            .approval_teams
            .values()
            .filter(|team| team.outstanding_update().is_some())
            .map(|team| team.arn.clone())
            .collect();
        for team_arn in requested {
            let Some((session_arn, approval_due)) = self
                .approval_teams
                .get(&team_arn)
                .and_then(ApprovalTeam::outstanding_update)
                .map(|update| (update.update_session_arn.clone(), update.approval_due))
            else {
                continue;
            };
            if let Some(due) = approval_due {
                match self.owed_session_answer(&session_arn, due, now) {
                    OwedSessionAnswer::Approved { at, answered } => {
                        if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                            team.record_update_approval(at, &answered);
                        }
                    }
                    OwedSessionAnswer::NothingYet => {}
                    // The session ended before an approval was owed in it, or no longer
                    // exists: the requested version is one this team will never move to.
                    OwedSessionAnswer::NeverApproved => {
                        if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                            team.record_update_failure();
                        }
                        continue;
                    }
                }
            }

            // The approved configuration becomes the live one once its activation is due.
            // That activation IS the action the session approved being carried out — the
            // requested description, strategy and approvers take effect and the requested
            // version becomes the team's live one — so the session it was approved in
            // records its execution at the same instant, and reports it as `EXECUTED`
            // rather than as still waiting to run.
            let activation_due = self
                .approval_teams
                .get(&team_arn)
                .and_then(ApprovalTeam::outstanding_update)
                .and_then(PendingTeamUpdate::activation_due);
            if let Some(due) = activation_due.filter(|due| *due <= now) {
                if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                    team.activate_pending_update(due);
                }
                if let Some(session) = self.sessions.get_mut(&session_arn) {
                    session.record_execution();
                }
            }
        }

        // The deletion a team's approvers were asked to approve. Their approval is what
        // STARTS the pending window, so it is recorded first and the removal below is owed
        // only afterwards. A session that ended BEFORE that approval was owed — cancelled,
        // or run out unanswered — is a deletion the team refused, so the team stays; a
        // session whose expiration fell due only afterwards was left outstanding above, so
        // the approval the clock owed first is recorded here and the deletion the caller
        // was promised stands.
        let requested_deletions: Vec<String> = self
            .approval_teams
            .values()
            .filter(|team| team.unapproved_deletion().is_some())
            .map(|team| team.arn.clone())
            .collect();
        for team_arn in requested_deletions {
            let Some((session_arn, Some(due))) = self
                .approval_teams
                .get(&team_arn)
                .and_then(ApprovalTeam::unapproved_deletion)
                .map(|deletion| (deletion.session_arn.clone(), deletion.approval_due))
            else {
                continue;
            };
            match self.owed_session_answer(&session_arn, due, now) {
                OwedSessionAnswer::Approved { at, answered } => {
                    if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                        team.record_deletion_approval(at, &answered);
                    }
                }
                OwedSessionAnswer::NothingYet => {}
                // The session ended before an approval was owed in it, or no longer
                // exists: this is a deletion the team did not approve, and an unapproved
                // deletion deletes nothing.
                OwedSessionAnswer::NeverApproved => {
                    if let Some(team) = self.approval_teams.get_mut(&team_arn) {
                        team.record_deletion_failure();
                    }
                }
            }
        }

        // A team whose APPROVED deletion's pending window has elapsed is gone. The window
        // runs from the approval ([`PendingTeamDeletion::removal_due`]), so a team that
        // was asked to be deleted and never approved it is never removed here.
        //
        // This removal is the action the team's deletion session approved being carried
        // out, and it takes that session with it: a session asks ONE team's approvers and
        // cannot outlive that team
        // ([`ComAmazonawsMpaAwsfluffycoreserviceState::remove_team`]), so there is no
        // record left to report the execution on — the session's own answer from here is
        // the one a session of a team this store no longer holds earns.
        let elapsed: Vec<String> = self
            .approval_teams
            .values()
            .filter(|team| {
                team.pending_deletion
                    .as_ref()
                    .and_then(PendingTeamDeletion::removal_due)
                    .is_some_and(|due| due <= now)
            })
            .map(|team| team.arn.clone())
            .collect();
        for arn in elapsed {
            self.remove_team(&arn);
        }

        // An identity source whose deletion `DeleteIdentitySource` started is gone once
        // that removal comes due: until then it is reported `DELETING`, afterwards
        // `ListIdentitySources` omits it. The removal is carried out only while the
        // condition that permits it still holds — a source an approver record this store
        // holds authenticates through is IN USE and is not removed at all, whether that
        // record belongs to a stored team or to one of its stored sessions — so the path
        // that really drops the record consults the one resolver that decides it
        // ([`ComAmazonawsMpaAwsfluffycoreserviceState::team_arn_using_identity_source`])
        // rather than trusting the request that scheduled the removal: a reference
        // recorded after that request was accepted keeps the source, so no read ever
        // reports an approver authenticated by a source this store no longer holds. The
        // removal stays owed and is carried out at the first instant nothing stored names
        // the source any more.
        //
        // It is the LAST thing this pass decides, after every other change the clock owes
        // at `now`, because what is owed is owed in the order it fell due and not in the
        // order this function walks the store: a change that drops the last reference to
        // the source — the activation of an approver set that no longer names it, or the
        // removal of the team holding it, which takes that team's sessions with it — is
        // materialised above, so this decision reads the store as it stands at `now`.
        let removable: Vec<String> = self
            .identity_sources
            .values()
            .filter(|source| {
                source.status == IdentitySourceStatus::Deleting
                    && source.deletion_due.is_some_and(|due| due <= now)
                    && self.team_arn_using_identity_source(&source.arn).is_none()
            })
            .map(|source| source.arn.clone())
            .collect();
        for arn in removable {
            self.remove_identity_source(&arn);
        }
    }
}
