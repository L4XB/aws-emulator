// SPDX-License-Identifier: CC0-1.0

//! The FlexMatch engine: how the matchmaking requests submitted to a matchmaker become a
//! match, and how the ticket that tracks each request moves while that happens.
//!
//! `StartMatchmaking`'s doc has FlexMatch "create a game match for a group of players
//! based on custom matchmaking rules", and `MatchmakingRuleSet`'s doc says what those
//! rules decide: "A rule set must specify teams", each with the player counts it holds. So
//! a match is formed for a matchmaker as soon as the requests it is searching provide
//! enough players to fill every team the rule set declares to that team's `minPlayers`
//! without taking any team past its `maxPlayers` — and the players of ONE request go on the
//! same team, since "when a request is for multiple players, FlexMatch attempts to build a
//! match that includes all players in the request, placing them in the same team".
//!
//! `MatchmakingTicket$Status`' own doc is the progression a ticket then follows:
//!
//! * `REQUIRES_ACCEPTANCE` — "a match has been proposed and the players must accept the
//!   match[;] this status is used only with requests that use a matchmaking configuration
//!   with a player acceptance requirement";
//! * `PLACING` — "the FlexMatch engine has matched players and is in the process of placing
//!   a new game session for the match";
//! * `COMPLETED` — "players have been matched and a game session is ready to host the
//!   players[;] a ticket in this state contains the necessary connection information for
//!   players";
//! * `CANCELLED` — "this may be the result of a StopMatchmaking operation or a proposed
//!   match that one or more players failed to accept".
//!
//! `AcceptMatch`'s doc decides what a proposal that is not accepted does: "If the ticket
//! has one or more players who rejected the match or failed to respond, the ticket status
//! is set to CANCELLED and processing is terminated. If all players in the ticket accepted
//! the match, the ticket status is returned to SEARCHING to find a new match."
//!
//! Whether a match is placed in a game session is the matchmaker's `FlexMatchMode`:
//! `WITH_QUEUE` has FlexMatch "use the specified Amazon GameLift Servers queue to start a
//! game session for the match", so the match's session is started on that queue's
//! destinations and the completed tickets report its connection information, while
//! `STANDALONE` "forms matches and returns match information" without one.
//!
//! Every step of that progression is owed by the CLOCK at an instant stored on the ticket,
//! so each read reports the state the service would be in whether or not anybody polled,
//! and nothing here sleeps.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use super::{
    mint_uuid, ComAmazonawsGameliftGameliftState, MatchmakingTicketRecord, QueuedGameSession,
    FLEX_MATCH_MODE_STANDALONE, GAME_SESSION_STATUS_ACTIVE, MATCHMAKING_TICKET_STATUS_CANCELLED,
    MATCHMAKING_TICKET_STATUS_COMPLETED, MATCHMAKING_TICKET_STATUS_PLACING,
    MATCHMAKING_TICKET_STATUS_QUEUED, MATCHMAKING_TICKET_STATUS_REQUIRES_ACCEPTANCE,
    MATCHMAKING_TICKET_STATUS_SEARCHING, MAX_PLAYERS_PER_GAME_SESSION,
    PLAYER_GATEWAY_STATUS_DISABLED, WORKFLOW_DELAY,
};
use crate::ops::types::{MatchedPlayerSession, Player};

/// The span FlexMatch takes over one step of a match: looking at the requests a matchmaker
/// is searching, waiting for the players of a proposed match to accept it, and placing the
/// match's game session.
///
/// Each step is a transition the clock owes at an instant, and the span is never zero — so
/// a caller that reads a ticket straight after the call that started a step still sees the
/// status that step began in, with the state errors that status answers.
pub const MATCH_WORKFLOW_DELAY: Duration = Duration::from_secs(3);

/// The `StatusMessage` of a ticket a caller stopped: `StopMatchmaking`'s doc — "if
/// successful, work on the ticket is stopped, and the ticket status is changed to
/// CANCELLED" — and the "additional information about the current status" the service adds
/// is that the cancellation was asked for, which is what tells a stopped request apart from
/// one that timed out or lost its proposed match.
///
/// The whole sentence is fixed text: it names no part of the request.
pub const MATCHMAKING_CANCELLED_BY_REQUEST_MESSAGE: &str = "Cancelled by request.";

/// The `StatusReason` — "code to explain the current status" — of a ticket whose own players
/// did not accept the match proposed for it, which that member's own doc gives as the
/// example of when the service fills it: "a status reason may indicate when a ticket has
/// returned to SEARCHING status after a proposed match fails to receive player
/// acceptances".
pub const MATCH_NOT_ACCEPTED_STATUS_REASON: &str = "MATCH_ACCEPTANCE_FAILED";

/// The `StatusReason` of a ticket that is being searched for again because the match
/// proposed for it is gone, whatever became of it: the code states that much, and the
/// `StatusMessage` beside it says which of the two happened.
pub const MATCH_DROPPED_STATUS_REASON: &str = "PROPOSED_MATCH_DROPPED";

/// The `StatusMessage` of a ticket whose own players did not all accept the proposed match,
/// and which is therefore cancelled: `AcceptMatch`'s doc — "if the ticket has one or more
/// players who rejected the match or failed to respond, the ticket status is set to
/// CANCELLED and processing is terminated".
pub const MATCH_NOT_ACCEPTED_STATUS_MESSAGE: &str =
    "The proposed match was not accepted by one or more players in this ticket.";

/// The `StatusMessage` of a ticket that is searched for again because the match proposed for
/// it was not accepted by another ticket's players: `AcceptMatch`'s doc — "if all players in
/// the ticket accepted the match, the ticket status is returned to SEARCHING to find a new
/// match".
pub const MATCH_DROPPED_STATUS_MESSAGE: &str =
    "The proposed match was dropped; the matchmaking request is being searched for a new \
     match.";

/// The `StatusMessage` of a ticket that is searched for again because another request the
/// match was built from stopped being processed — it was cancelled, retired by its own
/// request timeout, or replaced — so the match no longer holds the players it needs.
pub const MATCH_LOST_A_MEMBER_STATUS_MESSAGE: &str =
    "The proposed match no longer holds every request it was built from; the matchmaking \
     request is being searched for a new match.";

/// What `StartMatchBackfill` answers when the request carries no usable `GameSessionArn`
/// for a matchmaker whose matches are placed in a game session: the member's own doc —
/// "when using FlexMatch as a standalone matchmaking solution, this parameter is not
/// needed", so every other matchmaker needs it and a request without one has supplied no
/// valid value for it.
///
/// The whole sentence is this refusal's fixed text: it names neither the matchmaker nor the
/// value the request carried.
pub const GAME_SESSION_ARN_NOT_VALID_MESSAGE: &str = "GameSessionArn is not valid.";

/// What `StartMatchBackfill` answers when the request carries a `GameSessionArn` for a
/// matchmaker that places no match in a game session: the operation's doc — "when using
/// FlexMatch as a standalone component, request a backfill match by calling this operation
/// without a game session identifier" — so a standalone matchmaker has no session for the
/// identifier to name and the combination is refused.
///
/// The whole sentence is this refusal's fixed text: `GameSessionArn` is the modelled input
/// member, and nothing else in it comes from the request.
pub const GAME_SESSION_ARN_NOT_ALLOWED_MESSAGE: &str =
    "GameSessionArn is not allowed for standalone matchmaker configurations";

/// The `StatusMessage` of a backfill request a later one for the same game session took
/// over from: `StartMatchBackfill`'s doc — "each game session can have only one active
/// backfill request at a time; a subsequent request automatically replaces the earlier
/// request".
pub const MATCH_BACKFILL_REPLACED_STATUS_MESSAGE: &str =
    "Replaced by a later match backfill request for the same game session.";

/// A team a match is built from, as the matchmaker's rule set declares it.
///
/// `MatchmakingRuleSet`'s doc: "A rule set must specify teams", and a team definition names
/// itself and the player counts it holds — which is what decides when a match can be formed
/// and which team each matched player is assigned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamDefinition {
    /// `Player$Team`'s doc: "Name of the team that the player is assigned to in a match.
    /// Team names are defined in a matchmaking rule set."
    pub name: String,
    /// How many players the team must hold for a match to be formed; a team definition that
    /// declares none requires only one, since `maxPlayers` is at least one.
    pub min_players: usize,
    /// How many players the team can hold at most.
    pub max_players: usize,
}

/// The teams the rule set body `body` declares, in the order it declares them.
///
/// The body is "a collection of matchmaking rules, formatted as a JSON string" that
/// `CreateMatchmakingRuleSet` already refused unless it declares its teams, and
/// [`super::validate_rule_set_body`] is the one reading of a team definition in this crate:
/// this serves the matchmaker from THAT reading, so what the create accepted and what the
/// engine groups players by cannot drift. A body it cannot read teams out of yields none,
/// and a matchmaker whose rule set declares no team forms no match.
pub fn rule_set_teams(body: &str) -> Vec<TeamDefinition> {
    super::validate_rule_set_body(body).unwrap_or_default()
}

/// The players of a matchmaking request as the service reports them back.
///
/// `Player$PlayerAttributes` is "a collection of key:value pairs containing player
/// information for use in matchmaking", i.e. a MAP — so a request that supplied none
/// supplied an EMPTY map, and the ticket reports it as one rather than dropping the member:
/// a client that reads the attributes it submitted back finds the map it sent.
pub fn echoed_players(players: &[Player]) -> Vec<Player> {
    players
        .iter()
        .map(|player| Player {
            player_attributes: Some(player.player_attributes.clone().unwrap_or_default()),
            ..player.clone()
        })
        .collect()
}

/// A matchmaking request to persist a ticket for, as `StartMatchmaking` and
/// `StartMatchBackfill` each accepted it.
#[derive(Debug)]
pub struct NewMatchmakingTicket<'request> {
    /// "A unique identifier for a matchmaking ticket", which the caller tracks the request
    /// by.
    pub ticket_id: String,
    /// The matchmaker the request was submitted to, and its ARN.
    pub configuration_name: String,
    /// See [`Self::configuration_name`].
    pub configuration_arn: String,
    /// The players to find matches for, as the request supplied them.
    pub players: &'request [Player],
    /// The matchmaker's `RequestTimeoutSeconds`, which decides when the request stops being
    /// processed if no match is formed for it.
    pub request_timeout_seconds: i32,
    /// Whether this is a BACKFILL request, i.e. one filling the open slots of a game
    /// session already being played.
    pub backfill: bool,
    /// The game session a backfill request named, which the match it is part of fills.
    pub game_session_id: Option<String>,
}

impl ComAmazonawsGameliftGameliftState {
    /// Persist a matchmaking request as the ticket that tracks it.
    ///
    /// Shared by `StartMatchmaking` and `StartMatchBackfill`: both "create a matchmaking
    /// ticket" for a request against one matchmaker, so both are tracked by the same record
    /// and move through the same progression — a backfill request differing only in the game
    /// session its match fills.
    pub fn insert_matchmaking_ticket(&mut self, request: NewMatchmakingTicket<'_>, now: SystemTime) {
        let timeout = Duration::from_secs(
            u64::try_from(request.request_timeout_seconds).unwrap_or_default(),
        );
        let record = MatchmakingTicketRecord {
            ticket_id: request.ticket_id.clone(),
            configuration_name: request.configuration_name,
            configuration_arn: request.configuration_arn,
            // "If successful, a matchmaking ticket is returned with status set to QUEUED."
            status: MATCHMAKING_TICKET_STATUS_QUEUED.to_string(),
            status_reason: None,
            status_message: None,
            start_time: now,
            end_time: None,
            players: echoed_players(request.players),
            // "SEARCHING -- the matchmaking request is currently being processed": the
            // ticket is picked up a span after it is accepted, so a caller reading it
            // straight after this call still sees the QUEUED status.
            searching_at: Some(now + WORKFLOW_DELAY),
            // "The maximum duration, in seconds, that a matchmaking ticket can remain in
            // process before timing out", counted from the instant the request was
            // received.
            timeout_at: now + timeout,
            backfill: request.backfill,
            game_session_id: request.game_session_id,
            matched_player_sessions: Vec::new(),
            proposed_match_id: None,
            proposable_at: None,
            accepted_players: Vec::new(),
            rejected: false,
            acceptance_deadline: None,
            placing_at: None,
            // In no match yet, and no status of it reported: the status the request was
            // accepted in is the one the response to the request itself carries.
            match_id: None,
            reported_event: None,
        };
        self.matchmaking_tickets.insert(request.ticket_id, record);
    }

    /// The ticket `ticket_id` names as the modelled `MatchmakingTicket`, with the connection
    /// information read from the game session its match runs in.
    pub fn matchmaking_ticket_view(
        &self,
        ticket_id: &str,
    ) -> Option<crate::ops::types::MatchmakingTicket> {
        let ticket = self.matchmaking_tickets.get(ticket_id)?;
        let session = ticket
            .game_session_id
            .as_ref()
            .and_then(|game_session_id| self.game_sessions.get(game_session_id));
        // "Even if a fleet has PlayerGatewayMode configured as ENABLED, player gateway
        // might not be available in a specific location": the status is the one the fleet
        // location hosting the session carries, and a session this service is hosting none
        // of has player gateway available nowhere.
        let player_gateway_status = session.map_or_else(
            || PLAYER_GATEWAY_STATUS_DISABLED.to_string(),
            |session| self.session_player_gateway_status(&session.fleet_id, &session.location),
        );
        Some(ticket.to_modelled(session, &player_gateway_status))
    }

    /// Stop work on the ticket `ticket_id` names, reporting whether it was still being
    /// processed.
    ///
    /// `StopMatchmaking`'s doc: "if successful, work on the ticket is stopped, and the ticket
    /// status is changed to CANCELLED" — so a request still being processed leaves the
    /// progression the clock drives (it is neither searched for, nor accepted, nor placed,
    /// nor timed out afterwards) and is stamped with the "time stamp indicating when the
    /// matchmaking request stopped being processed". A request the service has ALREADY
    /// stopped processing keeps the status it ended in: there is nothing left to stop.
    ///
    /// `StatusReason` is the "code to explain the current status", which the service fills
    /// for a request that did not complete on its own; a request the CALLER stopped carries
    /// none, and says so in its `StatusMessage`.
    pub fn cancel_matchmaking_ticket(&mut self, ticket_id: &str, now: SystemTime) -> bool {
        let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) else {
            return false;
        };
        if !ticket.is_in_process() {
            return false;
        }
        ticket.status = MATCHMAKING_TICKET_STATUS_CANCELLED.to_string();
        ticket.searching_at = None;
        ticket.proposable_at = None;
        ticket.acceptance_deadline = None;
        ticket.placing_at = None;
        ticket.end_time = Some(now);
        ticket.status_reason = None;
        ticket.status_message = Some(MATCHMAKING_CANCELLED_BY_REQUEST_MESSAGE.to_string());
        // A ticket the caller stopped is no longer one of the match it was proposed to, so
        // that match is short of the players it was built from: the tickets left in it are
        // searched for again.
        self.advance_proposed_matches(now);
        true
    }

    /// Retire the backfill request a game session already has in process, because a new one
    /// has arrived for it.
    ///
    /// `StartMatchBackfill`'s doc: "Each game session can have only one active backfill
    /// request at a time; a subsequent request automatically replaces the earlier request" —
    /// so the earlier request stops being processed, which is the modelled `CANCELLED`
    /// status, stamped with the instant it stopped and saying why.
    pub fn replace_active_backfill(&mut self, game_session_id: &str, now: SystemTime) {
        let replaced: Vec<String> = self
            .matchmaking_tickets
            .values()
            .filter(|ticket| {
                ticket.backfill
                    && ticket.game_session_id.as_deref() == Some(game_session_id)
                    && ticket.is_in_process()
            })
            .map(|ticket| ticket.ticket_id.clone())
            .collect();
        for ticket_id in replaced {
            if let Some(ticket) = self.matchmaking_tickets.get_mut(&ticket_id) {
                ticket.status = MATCHMAKING_TICKET_STATUS_CANCELLED.to_string();
                ticket.searching_at = None;
                ticket.proposable_at = None;
                ticket.acceptance_deadline = None;
                ticket.placing_at = None;
                ticket.end_time = Some(now);
                ticket.status_reason = None;
                ticket.status_message = Some(MATCH_BACKFILL_REPLACED_STATUS_MESSAGE.to_string());
            }
        }
        // A replaced request is no longer one of the match it was proposed to.
        self.advance_proposed_matches(now);
    }

    /// Register `player_ids`' response to the match proposed for the ticket `ticket_id`
    /// names, and advance that match if the response settled it.
    ///
    /// `AcceptMatch`'s doc: "to register acceptance, specify the ticket ID, one or more
    /// players, and an acceptance response[;] when all players have accepted, Amazon
    /// GameLift Servers advances the matchmaking tickets to status PLACING". A rejection
    /// drops the proposed match at once — "if any player rejects the match [...] the
    /// proposed match is dropped".
    pub fn register_match_acceptance(
        &mut self,
        ticket_id: &str,
        player_ids: &[String],
        accepted: bool,
        now: SystemTime,
    ) {
        if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
            if accepted {
                for player_id in player_ids {
                    if !ticket.accepted_players.iter().any(|held| held == player_id) {
                        ticket.accepted_players.push(player_id.clone());
                    }
                }
            } else {
                ticket.rejected = true;
            }
        }
        self.advance_proposed_matches(now);
    }

    /// Whether `ticket` is one FlexMatch can build a match from at `now`: a request it is
    /// searching for a match, which it is not already holding a proposed match for, and
    /// which it has been searching for at least a span.
    fn is_searched_for(ticket: &MatchmakingTicketRecord, now: SystemTime) -> bool {
        ticket.status == MATCHMAKING_TICKET_STATUS_SEARCHING
            && ticket.proposed_match_id.is_none()
            && ticket.proposable_at.is_none_or(|due| now >= due)
    }

    /// Build every match the requests each matchmaker is searching can fill.
    pub(crate) fn propose_matchmaking_matches(&mut self, now: SystemTime) {
        let mut matchmakers: Vec<String> = self
            .matchmaking_tickets
            .values()
            .filter(|ticket| Self::is_searched_for(ticket, now))
            .map(|ticket| ticket.configuration_name.clone())
            .collect();
        matchmakers.sort();
        matchmakers.dedup();
        for configuration_name in matchmakers {
            // One matchmaker can be searching enough requests for several matches at once,
            // so matches are built until the requests left cannot fill another.
            while self.propose_one_match(&configuration_name, now) {}
        }
    }

    /// Build ONE match for the matchmaker `configuration_name`, reporting whether it could.
    fn propose_one_match(&mut self, configuration_name: &str, now: SystemTime) -> bool {
        let Some(configuration) = self.matchmaking_configurations.get(configuration_name) else {
            return false;
        };
        let acceptance_required = configuration.acceptance_required;
        let acceptance_timeout_seconds = configuration.acceptance_timeout_seconds;
        // "Matchmaking configurations determine how players are grouped into a match": the
        // rule set is what declares the teams, so a matchmaker whose rule set is gone
        // groups nobody.
        let Some(rule_set) = self.matchmaking_rule_sets.get(&configuration.rule_set_name) else {
            return false;
        };
        let teams = rule_set_teams(&rule_set.rule_set_body);
        if teams.is_empty() {
            return false;
        }

        // The requests the matchmaker is searching, oldest first, so the longest-waiting
        // request is the one a match is built around.
        let mut candidates: Vec<&MatchmakingTicketRecord> = self
            .matchmaking_tickets
            .values()
            .filter(|ticket| {
                ticket.configuration_name == configuration_name && Self::is_searched_for(ticket, now)
            })
            .collect();
        candidates.sort_by(|left, right| {
            left.start_time
                .cmp(&right.start_time)
                .then_with(|| left.ticket_id.cmp(&right.ticket_id))
        });

        let mut occupancy: Vec<usize> = vec![0; teams.len()];
        let mut members: Vec<(String, Vec<usize>)> = Vec::new();
        let mut backfills = 0_usize;
        let mut requests = 0_usize;
        for ticket in candidates {
            // A backfill request names the game session the match fills, so one match
            // fills at most one session.
            if ticket.backfill && backfills > 0 {
                continue;
            }
            let Some((placement, filled)) = team_placement(&teams, &occupancy, ticket) else {
                continue;
            };
            occupancy = filled;
            members.push((ticket.ticket_id.clone(), placement));
            if ticket.backfill {
                backfills += 1;
            } else {
                requests += 1;
            }
            let fillable = occupancy
                .iter()
                .zip(&teams)
                .all(|(held, team)| *held >= team.min_players);
            // `StartMatchBackfill` "finds new players to fill open slots in an existing game
            // session", and the players a backfill request carries are the ones already in
            // that session — so the match that fills it needs the players of another
            // request.
            if fillable && (backfills == 0 || requests > 0) {
                return self.form_match(
                    &members,
                    &teams,
                    acceptance_required,
                    acceptance_timeout_seconds,
                    now,
                );
            }
        }
        false
    }

    /// Propose the match `members` fill to every ticket it was built from.
    fn form_match(
        &mut self,
        members: &[(String, Vec<usize>)],
        teams: &[TeamDefinition],
        acceptance_required: bool,
        acceptance_timeout_seconds: Option<i32>,
        now: SystemTime,
    ) -> bool {
        let match_id = mint_uuid(&mut self.minted_ids, "matchmaking-match");
        // The game session a backfill request among the members named: every ticket of the
        // match is for THAT session.
        let game_session_id = members.iter().find_map(|(ticket_id, _)| {
            self.matchmaking_tickets
                .get(ticket_id)
                .and_then(|ticket| ticket.game_session_id.clone())
        });
        for (ticket_id, placement) in members {
            let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) else {
                continue;
            };
            // "Team information is added after a match has been successfully completed":
            // each matched player now carries the team the match assigned it to.
            for (player, team) in ticket.players.iter_mut().zip(placement) {
                player.team = teams.get(*team).map(|team| team.name.clone());
            }
            ticket.proposed_match_id = Some(match_id.clone());
            // The match the events of this proposal — and of the completion it leads to —
            // name, which outlives the proposal itself.
            ticket.match_id = Some(match_id.clone());
            ticket.proposable_at = None;
            ticket.accepted_players.clear();
            ticket.rejected = false;
            ticket.status_reason = None;
            ticket.status_message = None;
            if game_session_id.is_some() {
                ticket.game_session_id = game_session_id.clone();
            }
            if acceptance_required {
                // "A match has been proposed and the players must accept the match."
                ticket.status = MATCHMAKING_TICKET_STATUS_REQUIRES_ACCEPTANCE.to_string();
                // "The length of time (in seconds) to wait for players to accept a proposed
                // match, if acceptance is required": a matchmaker that set none waits as
                // long as the request itself may run.
                ticket.acceptance_deadline = Some(acceptance_timeout_seconds.map_or(
                    ticket.timeout_at,
                    |seconds| now + Duration::from_secs(u64::try_from(seconds).unwrap_or_default()),
                ));
            } else {
                // "The FlexMatch engine has matched players and is in the process of
                // placing a new game session for the match."
                ticket.status = MATCHMAKING_TICKET_STATUS_PLACING.to_string();
                ticket.placing_at = Some(now + MATCH_WORKFLOW_DELAY);
            }
        }
        true
    }

    /// Carry every proposed match the clock has moved forward: the acceptances its players
    /// owe it, the game session it is placed in, and the completion of the tickets it was
    /// built from.
    pub(crate) fn advance_proposed_matches(&mut self, now: SystemTime) {
        let mut proposed: Vec<String> = self
            .matchmaking_tickets
            .values()
            .filter_map(|ticket| ticket.proposed_match_id.clone())
            .collect();
        proposed.sort();
        proposed.dedup();
        for match_id in proposed {
            self.advance_proposed_match(&match_id, now);
        }
    }

    /// Carry ONE proposed match forward.
    fn advance_proposed_match(&mut self, match_id: &str, now: SystemTime) {
        let mut members: Vec<String> = self
            .matchmaking_tickets
            .values()
            .filter(|ticket| ticket.proposed_match_id.as_deref() == Some(match_id))
            .map(|ticket| ticket.ticket_id.clone())
            .collect();
        members.sort();
        let statuses: Vec<String> = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .map(|ticket| ticket.status.clone())
            .collect();
        if statuses.is_empty() {
            return;
        }

        // A ticket the clock retired or the caller stopped is no longer one of the match,
        // which is then short of the players it was built from: the proposal is dropped and
        // the tickets still being processed are searched for a new match.
        let lost_a_member = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .any(|ticket| !ticket.is_in_process());
        if lost_a_member {
            self.drop_proposed_match(&members, &[], MATCH_LOST_A_MEMBER_STATUS_MESSAGE, now);
            return;
        }

        if statuses
            .iter()
            .any(|status| status == MATCHMAKING_TICKET_STATUS_REQUIRES_ACCEPTANCE)
        {
            self.advance_match_acceptance(&members, now);
            return;
        }
        if statuses
            .iter()
            .all(|status| status == MATCHMAKING_TICKET_STATUS_PLACING)
        {
            self.place_proposed_match(&members, now);
        }
    }

    /// Settle the acceptances a proposed match is waiting for.
    fn advance_match_acceptance(&mut self, members: &[String], now: SystemTime) {
        let deadline_passed = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .any(|ticket| ticket.acceptance_deadline.is_some_and(|due| now >= due));
        // "If the ticket has one or more players who rejected the match or failed to
        // respond, the ticket status is set to CANCELLED and processing is terminated."
        let unaccepted: Vec<String> = members
            .iter()
            .filter(|ticket_id| {
                self.matchmaking_tickets
                    .get(*ticket_id)
                    .is_some_and(|ticket| {
                        ticket.rejected || (deadline_passed && !accepted_by_every_player(ticket))
                    })
            })
            .cloned()
            .collect();
        if !unaccepted.is_empty() {
            self.drop_proposed_match(members, &unaccepted, MATCH_DROPPED_STATUS_MESSAGE, now);
            return;
        }

        // "When all players have accepted, Amazon GameLift Servers advances the matchmaking
        // tickets to status PLACING, and attempts to create a new game session for the
        // match."
        let accepted = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .all(accepted_by_every_player);
        if !accepted {
            return;
        }
        for ticket_id in members {
            if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                ticket.status = MATCHMAKING_TICKET_STATUS_PLACING.to_string();
                ticket.acceptance_deadline = None;
                ticket.placing_at = Some(now + MATCH_WORKFLOW_DELAY);
            }
        }
    }

    /// Drop a proposed match: the tickets in `cancelled` are the ones whose own players did
    /// not accept it, and every other member is searched for a new match, saying in its
    /// `StatusMessage` (`dropped_message`) why the match it was in is gone.
    fn drop_proposed_match(
        &mut self,
        members: &[String],
        cancelled: &[String],
        dropped_message: &str,
        now: SystemTime,
    ) {
        for ticket_id in members {
            let is_cancelled = cancelled.iter().any(|held| held == ticket_id);
            let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) else {
                continue;
            };
            ticket.proposed_match_id = None;
            ticket.accepted_players.clear();
            ticket.rejected = false;
            ticket.acceptance_deadline = None;
            ticket.placing_at = None;
            if !ticket.is_in_process() {
                continue;
            }
            if is_cancelled {
                ticket.status = MATCHMAKING_TICKET_STATUS_CANCELLED.to_string();
                ticket.end_time = Some(now);
                ticket.status_reason = Some(MATCH_NOT_ACCEPTED_STATUS_REASON.to_string());
                ticket.status_message = Some(MATCH_NOT_ACCEPTED_STATUS_MESSAGE.to_string());
                continue;
            }
            // "If all players in the ticket accepted the match, the ticket status is
            // returned to SEARCHING to find a new match", with the "code to explain the
            // current status" and the message saying what became of the match it was in.
            ticket.status = MATCHMAKING_TICKET_STATUS_SEARCHING.to_string();
            // In no match again, so the next one it is built into is a match of its own.
            ticket.match_id = None;
            ticket.proposable_at = Some(now + MATCH_WORKFLOW_DELAY);
            ticket.status_reason = Some(MATCH_DROPPED_STATUS_REASON.to_string());
            ticket.status_message = Some(dropped_message.to_string());
            // A backfill request still names the session it was made to fill, and its
            // players are the ones already in it; every other request is in no match now,
            // so it is in neither that match's game session nor its teams.
            if !ticket.backfill {
                ticket.game_session_id = None;
                for player in &mut ticket.players {
                    player.team = None;
                }
            }
        }
    }

    /// Place a proposed match whose players have all accepted it, and complete its tickets
    /// once the game session that hosts the match is running.
    fn place_proposed_match(&mut self, members: &[String], now: SystemTime) {
        let Some(due) = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .filter_map(|ticket| ticket.placing_at)
            .min()
        else {
            return;
        };
        if now < due {
            return;
        }
        let Some(configuration_name) = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .map(|ticket| ticket.configuration_name.clone())
            .next()
        else {
            return;
        };
        let Some(configuration) = self.matchmaking_configurations.get(&configuration_name) else {
            return;
        };

        // "STANDALONE -- FlexMatch forms matches and returns match information, including
        // players and team assignments": no game session is started for the match, so the
        // tickets complete on the match itself.
        if configuration.flex_match_mode.as_deref() == Some(FLEX_MATCH_MODE_STANDALONE) {
            self.complete_match(members, None, due);
            return;
        }

        // "WITH_QUEUE -- FlexMatch forms matches and uses the specified Amazon GameLift
        // Servers queue to start a game session for the match."
        let held = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .find_map(|ticket| ticket.game_session_id.clone())
            .filter(|game_session_id| self.game_sessions.contains_key(game_session_id));
        let Some(game_session_id) = held.or_else(|| self.start_match_game_session(members, now))
        else {
            // No destination of the matchmaker's queue can host the match yet: the next
            // attempt is one span away, until the request timeout retires the tickets.
            for ticket_id in members {
                if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                    ticket.placing_at = Some(now + MATCH_WORKFLOW_DELAY);
                }
            }
            return;
        };
        for ticket_id in members {
            if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                ticket.game_session_id = Some(game_session_id.clone());
            }
        }
        // "A ticket in this state contains the necessary connection information for
        // players", which a session carries once it is running.
        let running = self
            .game_sessions
            .get(&game_session_id)
            .is_some_and(|session| session.status == GAME_SESSION_STATUS_ACTIVE);
        if running {
            self.complete_match(members, Some(game_session_id), now);
        } else {
            for ticket_id in members {
                if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                    ticket.placing_at = Some(now + WORKFLOW_DELAY);
                }
            }
        }
    }

    /// Start the game session a match runs in, on the first destination of the matchmaker's
    /// queue that can host one.
    ///
    /// The queue's destinations are walked and judged by the one reading of what a queue
    /// can host a session on ([`ComAmazonawsGameliftGameliftState::start_queued_game_session`]),
    /// which is what places a game session placement too; `None` means none of them could.
    fn start_match_game_session(&mut self, members: &[String], now: SystemTime) -> Option<String> {
        let tickets: Vec<MatchmakingTicketRecord> = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id).cloned())
            .collect();
        let configuration_name = tickets.first()?.configuration_name.clone();
        let configuration = self.matchmaking_configurations.get(&configuration_name)?;
        // "A matchmaking configuration supports only one queue."
        let queue_name = configuration
            .game_session_queue_arns
            .iter()
            .find_map(|queue_arn| self.resolve_queue_name(queue_arn))?;
        // `AdditionalPlayerCount` is "the number of player slots in a match to keep open
        // for future players", so the session holds the matched players and those slots.
        let matched_players: usize = tickets.iter().map(|ticket| ticket.players.len()).sum();
        let additional = configuration
            .additional_player_count
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or_default();
        let slots = i32::try_from(matched_players + additional)
            .unwrap_or(MAX_PLAYERS_PER_GAME_SESSION)
            .min(MAX_PLAYERS_PER_GAME_SESSION);
        // "A set of custom properties for a game session, formatted as key:value pairs[,]
        // used with a game session created for a successful match."
        let request = QueuedGameSession {
            queue_name: &queue_name,
            // A matched session is named by the service, not by a caller.
            name: None,
            maximum_player_session_count: slots,
            game_properties: configuration.game_properties.clone(),
            game_session_data: configuration.game_session_data.clone(),
        };
        self.start_queued_game_session(request, now)
            .map(|(game_session_id, _region)| game_session_id)
    }

    /// Complete every ticket of a match, reserving a player slot in `game_session_id` for
    /// each player the match added to it.
    ///
    /// "A successful match automatically creates new player sessions for every player ID in
    /// the original matchmaking request", which a backfill request has none of: the players
    /// it carries are the ones already in the session it filled.
    fn complete_match(
        &mut self,
        members: &[String],
        game_session_id: Option<String>,
        at: SystemTime,
    ) {
        for ticket_id in members {
            let reserve = self
                .matchmaking_tickets
                .get(ticket_id)
                .is_some_and(|ticket| !ticket.backfill);
            let matched = match (&game_session_id, reserve) {
                (Some(game_session_id), true) => {
                    self.reserve_matched_player_sessions(ticket_id, game_session_id, at)
                }
                _ => Vec::new(),
            };
            if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                // "COMPLETED -- Players have been matched and a game session is ready to
                // host the players."
                ticket.status = MATCHMAKING_TICKET_STATUS_COMPLETED.to_string();
                // "Time stamp indicating when the matchmaking request stopped being
                // processed due to successful completion."
                ticket.end_time = Some(at);
                ticket.placing_at = None;
                ticket.proposed_match_id = None;
                ticket.acceptance_deadline = None;
                ticket.status_reason = None;
                ticket.status_message = None;
                ticket.matched_player_sessions = matched;
            }
        }
    }

    /// Reserve a slot in `game_session_id` for each player of the ticket `ticket_id` names,
    /// and answer the player sessions the ticket reports for them.
    ///
    /// The slots and the session's player count are accounted for by the one reading of that
    /// accounting ([`ComAmazonawsGameliftGameliftState::reserve_player_sessions`]), which a
    /// fulfilled game session placement reserves its own slots through; this reports them in
    /// the shape a matchmaking ticket carries. "A matched player brings no player data": the
    /// match carried none.
    fn reserve_matched_player_sessions(
        &mut self,
        ticket_id: &str,
        game_session_id: &str,
        at: SystemTime,
    ) -> Vec<MatchedPlayerSession> {
        let Some(ticket) = self.matchmaking_tickets.get(ticket_id).cloned() else {
            return Vec::new();
        };
        let players: Vec<(String, Option<String>)> = ticket
            .players
            .iter()
            .filter_map(|player| Some((player.player_id.clone()?, None)))
            .collect();
        self.reserve_player_sessions(game_session_id, &players, at)
            .into_iter()
            .map(|(player_id, player_session_id)| MatchedPlayerSession {
                player_id: Some(player_id),
                player_session_id: Some(player_session_id),
            })
            .collect()
    }
}

/// Whether every player of `ticket` has accepted the match proposed for it.
fn accepted_by_every_player(ticket: &MatchmakingTicketRecord) -> bool {
    ticket.players.iter().all(|player| {
        player.player_id.as_ref().is_some_and(|player_id| {
            ticket
                .accepted_players
                .iter()
                .any(|accepted| accepted == player_id)
        })
    })
}

/// Which team each player of `ticket` takes in a match whose teams already hold
/// `occupancy`, and the occupancy that leaves — or `None` when the match has no room for
/// the request.
///
/// A player the REQUEST already assigned to a team the rule set declares stays on it: a
/// backfill request's players are the ones already in the match being filled. The rest go
/// on ONE team with room for all of them, since "when a request is for multiple players,
/// FlexMatch attempts to build a match that includes all players in the request, placing
/// them in the same team".
fn team_placement(
    teams: &[TeamDefinition],
    occupancy: &[usize],
    ticket: &MatchmakingTicketRecord,
) -> Option<(Vec<usize>, Vec<usize>)> {
    let mut held: Vec<usize> = occupancy.to_vec();
    let mut placement: Vec<Option<usize>> = Vec::with_capacity(ticket.players.len());
    let declared: HashMap<&str, usize> = teams
        .iter()
        .enumerate()
        .map(|(index, team)| (team.name.as_str(), index))
        .collect();
    for player in &ticket.players {
        let named = player
            .team
            .as_deref()
            .and_then(|team| declared.get(team).copied());
        match named {
            Some(index) if held[index] < teams[index].max_players => {
                held[index] += 1;
                placement.push(Some(index));
            }
            Some(_) => return None,
            None => placement.push(None),
        }
    }
    let unassigned = placement.iter().filter(|team| team.is_none()).count();
    if unassigned > 0 {
        let index = (0..teams.len())
            .find(|&index| held[index] + unassigned <= teams[index].max_players)?;
        for team in placement.iter_mut().filter(|team| team.is_none()) {
            *team = Some(index);
        }
        held[index] += unassigned;
    }
    let placement: Vec<usize> = placement.into_iter().flatten().collect();
    Some((placement, held))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule set body declaring `teams`, as `CreateMatchmakingRuleSet` stores it.
    fn body(teams: serde_json::Value) -> String {
        serde_json::json!({"ruleLanguageVersion": "1.0", "teams": teams}).to_string()
    }

    /// The teams a stored rule set body declares are read out of it with the player counts
    /// it gave them, and a body that declares none yields none.
    #[test]
    fn the_teams_of_a_rule_set_are_read_from_its_body() {
        let cases: Vec<(&str, String, Vec<TeamDefinition>)> = vec![
            (
                "one team with both player counts",
                body(serde_json::json!([{"name": "solo", "minPlayers": 1, "maxPlayers": 2}])),
                vec![TeamDefinition {
                    name: "solo".to_string(),
                    min_players: 1,
                    max_players: 2,
                }],
            ),
            (
                // "A team must hold at least one player", so a team that declares no
                // minimum needs one.
                "a team that declares no minimum",
                body(serde_json::json!([{"name": "crew", "maxPlayers": 4}])),
                vec![TeamDefinition {
                    name: "crew".to_string(),
                    min_players: 1,
                    max_players: 4,
                }],
            ),
            (
                "three teams, in the order the body declares them",
                body(serde_json::json!([
                    {"name": "red", "minPlayers": 2, "maxPlayers": 5},
                    {"name": "blue", "minPlayers": 2, "maxPlayers": 5},
                    {"name": "spectators", "minPlayers": 0, "maxPlayers": 10},
                ])),
                vec![
                    TeamDefinition {
                        name: "red".to_string(),
                        min_players: 2,
                        max_players: 5,
                    },
                    TeamDefinition {
                        name: "blue".to_string(),
                        min_players: 2,
                        max_players: 5,
                    },
                    TeamDefinition {
                        name: "spectators".to_string(),
                        min_players: 0,
                        max_players: 10,
                    },
                ],
            ),
            (
                "a body that is not a rule set at all",
                "not a rule set".to_string(),
                Vec::new(),
            ),
            (
                "a body that declares no teams",
                serde_json::json!({"ruleLanguageVersion": "1.0"}).to_string(),
                Vec::new(),
            ),
        ];
        for (label, body, expected) in cases {
            let teams = rule_set_teams(&body);
            assert_eq!(
                teams, expected,
                "case {label:?}: expected {expected:?}, got {teams:?}"
            );
        }
    }

    /// A request's players are reported with the `PlayerAttributes` map they were submitted
    /// with — the EMPTY map when the request supplied none.
    #[test]
    fn a_player_is_echoed_with_the_attribute_map_it_was_submitted_with() {
        let supplied = vec![
            Player {
                player_id: Some("with-none".to_string()),
                ..Player::default()
            },
            Player {
                player_id: Some("with-one".to_string()),
                player_attributes: Some(
                    [(
                        "skill".to_string(),
                        crate::ops::types::AttributeValue {
                            n: Some(42.5),
                            ..crate::ops::types::AttributeValue::default()
                        },
                    )]
                    .into_iter()
                    .collect(),
                ),
                ..Player::default()
            },
        ];
        let echoed = echoed_players(&supplied);
        assert_eq!(
            echoed[0].player_attributes.as_ref().map(HashMap::len),
            Some(0),
            "case \"no attributes supplied\": expected an empty map, got {:?}",
            echoed[0].player_attributes
        );
        assert_eq!(
            echoed[1].player_attributes.as_ref().map(HashMap::len),
            Some(1),
            "case \"one attribute supplied\": expected the submitted map, got {:?}",
            echoed[1].player_attributes
        );
    }
}
