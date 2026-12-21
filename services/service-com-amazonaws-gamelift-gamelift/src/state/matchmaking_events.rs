// SPDX-License-Identifier: CC0-1.0

//! The MATCHMAKING EVENTS a matchmaker publishes to the Amazon SNS topic its
//! `NotificationTarget` names.
//!
//! # The rule this module implements
//!
//! A matchmaking configuration's `NotificationTarget` is "[a]n SNS topic ARN that is set up
//! to receive matchmaking notifications", and `StartMatchmaking`'s own doc has the ticket's
//! progress reported through it rather than only by polling: "[t]rack matchmaking events to
//! respond as needed and acquire game session connection information for successfully
//! completed matches[;] ticket status updates are tracked using event notification through
//! Amazon Simple Notification Service, which is defined in the matchmaking configuration".
//! So every status a ticket of such a matchmaker REACHES is published to that topic as it is
//! reached, and a matchmaker that names no topic publishes nothing — until one is named, from
//! which point its tickets' later statuses are published like any other's.
//!
//! The publication is therefore keyed on the configuration's `NotificationTarget` AS IT
//! STANDS when the status is reached, not as it stood when the request was accepted: a target
//! set by `UpdateMatchmakingConfiguration` receives what happens after it was set, and
//! nothing is re-published for a status that was reached before.
//!
//! `CustomEventData` — "[i]nformation to attach to all events related to the matchmaking
//! configuration" — is attached to every one of them when the matchmaker carries it.
//!
//! # Which event a status is
//!
//! The ticket statuses `MatchmakingTicket$Status` documents are what the events report, one
//! event per status a ticket reaches ([`event_type_for_status`]):
//!
//! * `SEARCHING` ("the matchmaking request is currently being processed") —
//!   [`MATCHMAKING_EVENT_SEARCHING`];
//! * `REQUIRES_ACCEPTANCE` ("a match has been proposed and the players must accept the
//!   match") and `PLACING` ("the FlexMatch engine has matched players and is in the process
//!   of placing a new game session for the match") — [`MATCHMAKING_EVENT_POTENTIAL_MATCH`],
//!   the proposal of a match, which the matchmaker's acceptance requirement decides which of
//!   those two statuses the tickets wait in;
//! * `COMPLETED` ("players have been matched and a game session is ready to host the
//!   players") — [`MATCHMAKING_EVENT_SUCCEEDED`];
//! * `TIMED_OUT`, `CANCELLED` and `FAILED` — [`MATCHMAKING_EVENT_TIMED_OUT`],
//!   [`MATCHMAKING_EVENT_CANCELLED`] and [`MATCHMAKING_EVENT_FAILED`].
//!
//! `QUEUED` is the status the request is ACCEPTED in — the one the `StartMatchmaking`
//! response already carries — so nothing is published for it.
//!
//! A match is proposed to, and completed for, every ticket FlexMatch built it from at once,
//! so those two events are published ONCE for the match and name every one of its tickets;
//! the others are about one request, so they are published per ticket. Each is published only
//! once for the status it reports ([`MatchmakingTicketRecord::reported_event`]), and a ticket
//! that returns to `SEARCHING` after a proposal was dropped is searched for again, so it is
//! reported again.
//!
//! # When it is published, and by whom
//!
//! Every step of the progression is owed by the CLOCK at an instant stored on the ticket (see
//! [`super::matchmaking`]), and a client driven by these notifications makes no call that
//! would materialise it — that is the whole point of the event-driven shape. So a task
//! started by the request looks again at the store as each of those instants falls due
//! ([`publish_matchmaking_events_while_in_process`]), materialises what the clock owes, and
//! publishes whatever statuses were reached since it last looked, until the ticket it was
//! started for has stopped being processed. The task holds no lock across a publication and
//! nothing about the `StartMatchmaking` answer depends on it.
//!
//! The tasks in flight are CAPPED at [`MAX_CONCURRENT_MATCHMAKING_EVENT_PUMPS`]: a slot is
//! taken before one is spawned and held until it ends, so neither the work nor the in-process
//! calls grow with the rate requests arrive at. A request that finds no slot is matched
//! exactly as any other — its progression is materialised by the next call that reads it —
//! and says in the log that its events were not published, which is the same best-effort
//! answer as an emulator with no Amazon SNS mounted to publish to.
//!
//! Amazon SNS is reached the way every emulated service reaches another: the AWS SDK over the
//! framework's in-process callback, through the ONE client construction
//! [`::service_common::sns_client`] holds. Nothing here opens a socket, and the only thing
//! the address is built from is a Region, so no part of a caller's request is a destination.

use std::time::{Duration, SystemTime};

use serde_json::{Map, Value};
use smithy_server_runtime::EmbeddedEmulator;

use super::{
    mint_uuid, to_date_time, ComAmazonawsGameliftGameliftState, MatchmakingTicketRecord,
    MATCHMAKING_TICKET_STATUS_CANCELLED, MATCHMAKING_TICKET_STATUS_COMPLETED,
    MATCHMAKING_TICKET_STATUS_FAILED, MATCHMAKING_TICKET_STATUS_PLACING,
    MATCHMAKING_TICKET_STATUS_REQUIRES_ACCEPTANCE, MATCHMAKING_TICKET_STATUS_SEARCHING,
    MATCHMAKING_TICKET_STATUS_TIMED_OUT,
};

/// The `detail-type` every matchmaking event carries: the one class of event this service
/// publishes about a matchmaking ticket, which is what a subscriber filters on.
pub const MATCHMAKING_EVENT_DETAIL_TYPE: &str = "GameLift Matchmaking Event";

/// The `source` every matchmaking event carries: the service the event is about.
pub const MATCHMAKING_EVENT_SOURCE: &str = "aws.gamelift";

/// The event a ticket being processed is reported with (`SEARCHING`).
pub const MATCHMAKING_EVENT_SEARCHING: &str = "MatchmakingSearching";

/// The event the proposal of a match is reported with (`REQUIRES_ACCEPTANCE`, `PLACING`).
pub const MATCHMAKING_EVENT_POTENTIAL_MATCH: &str = "PotentialMatchCreated";

/// The event a completed match is reported with (`COMPLETED`).
pub const MATCHMAKING_EVENT_SUCCEEDED: &str = "MatchmakingSucceeded";

/// The event a request that ran out of time is reported with (`TIMED_OUT`).
pub const MATCHMAKING_EVENT_TIMED_OUT: &str = "MatchmakingTimedOut";

/// The event a request that stopped being processed is reported with (`CANCELLED`).
pub const MATCHMAKING_EVENT_CANCELLED: &str = "MatchmakingCancelled";

/// The event a request that did not complete is reported with (`FAILED`).
pub const MATCHMAKING_EVENT_FAILED: &str = "MatchmakingFailed";

/// The `estimatedWaitMillis` a matchmaking event reports: `EstimatedWaitTime` is reported
/// only when "there is enough recent data", which this emulator keeps none of, so the event
/// states that the figure is unavailable rather than inventing one.
const ESTIMATED_WAIT_UNAVAILABLE: &str = "NOT_AVAILABLE";

/// The `reason` a timed-out request's event carries, which the event states as a code of its
/// own beside the `message` the ticket itself holds.
const TIMED_OUT_EVENT_REASON: &str = "TimedOut";

/// The `reason` a cancelled request's event carries. See [`TIMED_OUT_EVENT_REASON`].
const CANCELLED_EVENT_REASON: &str = "Cancelled";

/// How many matchmaking requests this process publishes events for AT ONCE.
///
/// Each one looks at the store as the instants its progression is owed at fall due and makes
/// an in-process call per status reached, so the work in flight grows with the rate requests
/// arrive at unless it is capped. The figure is well above the requests one caller has in
/// flight within a single transition span and far below the tickets this store holds at all
/// ([`super::MAX_MATCHMAKING_TICKETS_PER_ACCOUNT`]).
pub const MAX_CONCURRENT_MATCHMAKING_EVENT_PUMPS: usize = 64;

/// The slots those tasks take, one each, held until the task ends.
static PUMP_SLOTS: ::tokio::sync::Semaphore =
    ::tokio::sync::Semaphore::const_new(MAX_CONCURRENT_MATCHMAKING_EVENT_PUMPS);

/// The shortest pause between two looks at the store, which is also how much past a due
/// instant the status it brings about is published: it absorbs the coarseness of a timer
/// without making a notified client's status arrive later than a polling caller's.
const MIN_PUMP_PAUSE: Duration = Duration::from_millis(50);

/// The longest pause between two looks, so a status a CALL brought about — a player accepting
/// a proposed match, a caller stopping a request — is published promptly rather than at the
/// next instant the clock owes something.
const MAX_PUMP_PAUSE: Duration = Duration::from_secs(1);

/// One matchmaking event, rendered from the stored tickets and ready to publish.
#[derive(Debug, Clone)]
pub struct MatchmakingEvent {
    /// The Region the event is published in: the Region of the topic it goes to, since a
    /// publish only reaches "topics and endpoints in the same Amazon Web Services Region".
    region: String,
    /// The topic the matchmaker's `NotificationTarget` named.
    topic_arn: String,
    /// Which event this is, for the log.
    event_type: &'static str,
    /// The tickets it reports on, for the log.
    ticket_ids: Vec<String>,
    /// The JSON document the published message carries.
    document: Value,
}

impl MatchmakingEvent {
    /// The event document, as a subscriber receives it.
    #[must_use]
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Publish this event to the topic the matchmaker named, in that topic's Region.
    ///
    /// Call it with NO store lock held. Best effort: a failure is traced and the
    /// progression the event reports stands whatever became of the publication.
    pub async fn publish(&self, callback: &EmbeddedEmulator) {
        let client = ::service_common::sns_client::sns_client(callback, &self.region);
        let published = client
            .publish()
            .topic_arn(&self.topic_arn)
            .message(self.document.to_string())
            .send()
            .await;
        match published {
            Ok(_) => ::tracing::debug!(
                event_type = %self.event_type,
                tickets = ?self.ticket_ids,
                "a matchmaking event was published to its notification target"
            ),
            // The caller's own value is rendered in its escaped `Debug` form, so a topic ARN
            // carrying a newline cannot forge a log line.
            Err(error) => ::tracing::warn!(
                event_type = %self.event_type,
                topic = ?self.topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a matchmaking event could not be published to its notification target"
            ),
        }
    }
}

/// The event that reports `status`, or `None` for a status no event reports.
#[must_use]
pub fn event_type_for_status(status: &str) -> Option<&'static str> {
    match status {
        MATCHMAKING_TICKET_STATUS_SEARCHING => Some(MATCHMAKING_EVENT_SEARCHING),
        MATCHMAKING_TICKET_STATUS_REQUIRES_ACCEPTANCE | MATCHMAKING_TICKET_STATUS_PLACING => {
            Some(MATCHMAKING_EVENT_POTENTIAL_MATCH)
        }
        MATCHMAKING_TICKET_STATUS_COMPLETED => Some(MATCHMAKING_EVENT_SUCCEEDED),
        MATCHMAKING_TICKET_STATUS_TIMED_OUT => Some(MATCHMAKING_EVENT_TIMED_OUT),
        MATCHMAKING_TICKET_STATUS_CANCELLED => Some(MATCHMAKING_EVENT_CANCELLED),
        MATCHMAKING_TICKET_STATUS_FAILED => Some(MATCHMAKING_EVENT_FAILED),
        // `QUEUED` is the status the request was accepted in, which the response to the
        // request itself already reported.
        _ => None,
    }
}

/// Whether `event_type` reports a MATCH — which is proposed to, and completed for, every
/// ticket it was built from at once, so one event names them all — rather than the progress of
/// one request.
fn reports_a_match(event_type: &str) -> bool {
    event_type == MATCHMAKING_EVENT_POTENTIAL_MATCH || event_type == MATCHMAKING_EVENT_SUCCEEDED
}

impl ComAmazonawsGameliftGameliftState {
    /// Every event the statuses reached since the last look owe their matchmakers' notification
    /// targets, marking each ticket as reported so no event is published twice.
    ///
    /// Call it with the clock already applied ([`ComAmazonawsGameliftGameliftState::tick`]):
    /// what is reported is the state the service is in at `now`, whether or not anybody polled
    /// it. A ticket whose matchmaker names no target is marked reported and nothing is
    /// published for it — the status was reached, and only the delivery is owed to a target
    /// that exists.
    pub(crate) fn drain_due_matchmaking_events(&mut self, now: SystemTime) -> Vec<MatchmakingEvent> {
        // The tickets owing an event, grouped by what each event reports and in a stable
        // order, so one match is reported by one event naming every ticket of it.
        let mut groups: Vec<(String, &'static str, Vec<String>)> = Vec::new();
        let mut ticket_ids: Vec<String> = self.matchmaking_tickets.keys().cloned().collect();
        ticket_ids.sort();
        for ticket_id in ticket_ids {
            let Some(ticket) = self.matchmaking_tickets.get(&ticket_id) else {
                continue;
            };
            let Some(event_type) = event_type_for_status(&ticket.status) else {
                continue;
            };
            let key = reported_event_key(ticket, event_type);
            if ticket.reported_event.as_deref() == Some(key.as_str()) {
                continue;
            }
            match groups.iter_mut().find(|(held, _, _)| *held == key) {
                Some((_, _, members)) => members.push(ticket_id),
                None => groups.push((key, event_type, vec![ticket_id])),
            }
        }

        let mut events = Vec::new();
        for (key, event_type, members) in groups {
            for ticket_id in &members {
                if let Some(ticket) = self.matchmaking_tickets.get_mut(ticket_id) {
                    ticket.reported_event = Some(key.clone());
                }
            }
            // Only a matchmaker that names a topic owes a delivery, and an event is
            // identified by an id, so one is minted only for an event there is to publish.
            if !self.notifies_about(&members) {
                continue;
            }
            let event_id = mint_uuid(&mut self.minted_ids, "matchmaking-event");
            if let Some(event) = self.render_matchmaking_event(&event_id, event_type, &members, now)
            {
                events.push(event);
            }
        }
        events
    }

    /// When the next instant this store owes the ticket `ticket_id` names falls due, so a task
    /// publishing its events looks again then rather than on a fixed cadence.
    pub(crate) fn next_matchmaking_instant(&self, ticket_id: &str) -> Option<SystemTime> {
        let ticket = self.matchmaking_tickets.get(ticket_id)?;
        let session_active_at = ticket
            .game_session_id
            .as_ref()
            .and_then(|game_session_id| self.game_sessions.get(game_session_id))
            .and_then(|session| session.active_at);
        [
            ticket.searching_at,
            ticket.proposable_at,
            ticket.acceptance_deadline,
            ticket.placing_at,
            Some(ticket.timeout_at),
            session_active_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Whether the matchmaker the tickets in `members` were submitted to names a notification
    /// target at all.
    fn notifies_about(&self, members: &[String]) -> bool {
        members
            .first()
            .and_then(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .and_then(|ticket| self.matchmaking_configurations.get(&ticket.configuration_name))
            .and_then(|configuration| configuration.notification_target.as_deref())
            .is_some_and(|target| !target.is_empty())
    }

    /// The event `event_type` reports for the tickets in `members`, or `None` when their
    /// matchmaker names no topic to publish it to.
    fn render_matchmaking_event(
        &self,
        event_id: &str,
        event_type: &'static str,
        members: &[String],
        now: SystemTime,
    ) -> Option<MatchmakingEvent> {
        let first = self.matchmaking_tickets.get(members.first()?)?;
        let configuration = self
            .matchmaking_configurations
            .get(&first.configuration_name)?;
        let topic_arn = configuration
            .notification_target
            .clone()
            .filter(|target| !target.is_empty())?;
        // The Region of the topic the event goes to, read off its ARN and admitted only when
        // it is shaped like a Region identifier: the value reaches the address the in-process
        // publish is sent to, so nothing else of the caller-supplied ARN is reflected into it.
        // A target carrying no such Region leaves the event published in the Region the
        // matchmaker itself lives in.
        let region = ::service_common::arn::region_of(&topic_arn, "sns")
            .unwrap_or(configuration.region.as_str())
            .to_string();

        let tickets: Vec<Value> = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .map(ticket_detail)
            .collect();
        let players: Vec<Value> = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .flat_map(player_details)
            .collect();

        let mut detail = Map::new();
        detail.insert("type".to_string(), Value::from(event_type));
        detail.insert("tickets".to_string(), Value::from(tickets));
        match event_type {
            MATCHMAKING_EVENT_SEARCHING | MATCHMAKING_EVENT_POTENTIAL_MATCH => {
                detail.insert(
                    "estimatedWaitMillis".to_string(),
                    Value::from(ESTIMATED_WAIT_UNAVAILABLE),
                );
            }
            MATCHMAKING_EVENT_TIMED_OUT => {
                detail.insert(
                    "reason".to_string(),
                    Value::from(TIMED_OUT_EVENT_REASON),
                );
            }
            MATCHMAKING_EVENT_CANCELLED => {
                detail.insert(
                    "reason".to_string(),
                    Value::from(CANCELLED_EVENT_REASON),
                );
            }
            _ => {}
        }
        // "A match has been proposed": the proposal names the match it is for and says
        // whether the players have to accept it, and by when when they do.
        if event_type == MATCHMAKING_EVENT_POTENTIAL_MATCH {
            if let Some(match_id) = &first.match_id {
                detail.insert("matchId".to_string(), Value::from(match_id.as_str()));
            }
            detail.insert(
                "acceptanceRequired".to_string(),
                Value::from(configuration.acceptance_required),
            );
            if configuration.acceptance_required {
                if let Some(seconds) = configuration.acceptance_timeout_seconds {
                    detail.insert("acceptanceTimeout".to_string(), Value::from(seconds));
                }
            }
        }
        // The "additional information about the current status" the ticket itself holds, which
        // is what a subscriber reads for WHY a request stopped being processed.
        if let Some(message) = &first.status_message {
            detail.insert("message".to_string(), Value::from(message.as_str()));
        }
        detail.insert(
            "gameSessionInfo".to_string(),
            self.game_session_info(members, players),
        );
        // "Information to attach to all events related to the matchmaking configuration."
        if let Some(custom_event_data) = &configuration.custom_event_data {
            detail.insert(
                "customEventData".to_string(),
                Value::from(custom_event_data.as_str()),
            );
        }

        let mut document = Map::new();
        document.insert("version".to_string(), Value::from("0"));
        document.insert("id".to_string(), Value::from(event_id));
        document.insert(
            "detail-type".to_string(),
            Value::from(MATCHMAKING_EVENT_DETAIL_TYPE),
        );
        document.insert("source".to_string(), Value::from(MATCHMAKING_EVENT_SOURCE));
        document.insert(
            "account".to_string(),
            Value::from(::engine::emulator_account_id()),
        );
        document.insert("time".to_string(), Value::from(instant_text(now)));
        document.insert(
            "region".to_string(),
            Value::from(configuration.region.as_str()),
        );
        // The resource the event is about: the matchmaker the requests were submitted to.
        document.insert(
            "resources".to_string(),
            Value::from(vec![Value::from(configuration.configuration_arn.as_str())]),
        );
        document.insert("detail".to_string(), Value::Object(detail));

        Some(MatchmakingEvent {
            region,
            topic_arn,
            event_type,
            ticket_ids: members.to_vec(),
            document: Value::Object(document),
        })
    }

    /// The `gameSessionInfo` the event carries: the players the event is about, and the game
    /// session hosting their match once there is one — "a ticket in this state contains the
    /// necessary connection information for players", read from the session itself so the
    /// event and a read of the ticket can only agree.
    fn game_session_info(&self, members: &[String], players: Vec<Value>) -> Value {
        let game_session_id = members
            .iter()
            .filter_map(|ticket_id| self.matchmaking_tickets.get(ticket_id))
            .find_map(|ticket| ticket.game_session_id.clone());
        let session =
            game_session_id
                .as_ref()
                .and_then(|game_session_id| self.game_sessions.get(game_session_id));
        let mut info = Map::new();
        if let Some(game_session_id) = &game_session_id {
            info.insert(
                "gameSessionArn".to_string(),
                Value::from(game_session_id.as_str()),
            );
        }
        if let Some(session) = session {
            if let Some(ip_address) = &session.ip_address {
                info.insert("ipAddress".to_string(), Value::from(ip_address.as_str()));
            }
            if let Some(dns_name) = &session.dns_name {
                info.insert("dnsName".to_string(), Value::from(dns_name.as_str()));
            }
            if let Some(port) = session.port {
                info.insert("port".to_string(), Value::from(port));
            }
        }
        info.insert("players".to_string(), Value::from(players));
        Value::Object(info)
    }
}

/// The key under which `event_type` is reported for `ticket`: what makes a status reported
/// once.
///
/// An event about a MATCH is keyed by that match, so every ticket of it is reported under the
/// one key and a later match is a later event; an event about one request is keyed by its
/// ticket.
fn reported_event_key(ticket: &MatchmakingTicketRecord, event_type: &str) -> String {
    let subject = match (reports_a_match(event_type), &ticket.match_id) {
        (true, Some(match_id)) => match_id.as_str(),
        _ => ticket.ticket_id.as_str(),
    };
    format!("{event_type}#{subject}")
}

/// One ticket as a matchmaking event reports it: the request's own id, when it was received,
/// and the players it is for.
fn ticket_detail(ticket: &MatchmakingTicketRecord) -> Value {
    let mut detail = Map::new();
    detail.insert(
        "ticketId".to_string(),
        Value::from(ticket.ticket_id.as_str()),
    );
    detail.insert(
        "startTime".to_string(),
        Value::from(instant_text(ticket.start_time)),
    );
    detail.insert(
        "players".to_string(),
        Value::from(player_details(ticket).collect::<Vec<Value>>()),
    );
    Value::Object(detail)
}

/// The players of `ticket` as an event reports them: each player's id, the team the match
/// assigned it to once there is one ("team information is added after a match has been
/// successfully completed"), and the player session reserved for it in the match's game
/// session ("a successful match automatically creates new player sessions for every player ID
/// in the original matchmaking request").
fn player_details(ticket: &MatchmakingTicketRecord) -> impl Iterator<Item = Value> + '_ {
    ticket.players.iter().map(|player| {
        let mut detail = Map::new();
        if let Some(player_id) = &player.player_id {
            detail.insert("playerId".to_string(), Value::from(player_id.as_str()));
            let player_session_id = ticket
                .matched_player_sessions
                .iter()
                .find(|matched| matched.player_id.as_deref() == Some(player_id.as_str()))
                .and_then(|matched| matched.player_session_id.as_deref());
            if let Some(player_session_id) = player_session_id {
                detail.insert(
                    "playerSessionId".to_string(),
                    Value::from(player_session_id),
                );
            }
        }
        if let Some(team) = &player.team {
            detail.insert("team".to_string(), Value::from(team.as_str()));
        }
        Value::Object(detail)
    })
}

/// An instant as an event states it: the same millisecond precision every `Timestamp` member
/// of this service reports ([`to_date_time`]), written the way an event's `time` is.
fn instant_text(at: SystemTime) -> String {
    to_date_time(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// Publish the events the ticket `ticket_id` names owes its matchmaker's notification target,
/// as the instants its progression is owed at fall due, until it has stopped being processed.
///
/// Call it with NO store lock held, from the request that created the ticket: the request's
/// own answer does not wait for anything this does, and nothing about it changes whatever
/// becomes of the publications.
pub fn publish_matchmaking_events_while_in_process(
    store: ::engine::ServiceState<ComAmazonawsGameliftGameliftState>,
    callback: EmbeddedEmulator,
    ticket_id: String,
) {
    let Ok(slot) = PUMP_SLOTS.try_acquire() else {
        ::tracing::warn!(
            ticket_id = ?ticket_id,
            "this process is already publishing the events of \
             {MAX_CONCURRENT_MATCHMAKING_EVENT_PUMPS} matchmaking requests, so this request's \
             events are not published"
        );
        return;
    };
    ::tokio::spawn(async move {
        // Held for the whole run and given back when this task ends, however it ends, so the
        // cap above counts what is really in flight.
        let _slot = slot;
        loop {
            // The guard is given up before anything is published and before this task waits,
            // so no publication and no pause is made under the store's lock.
            let (events, in_process, pause) = {
                let mut state = store.lock();
                let now = SystemTime::now();
                state.tick(now);
                let events = state.drain_due_matchmaking_events(now);
                let in_process = state
                    .matchmaking_tickets
                    .get(&ticket_id)
                    .is_some_and(MatchmakingTicketRecord::is_in_process);
                let pause = state
                    .next_matchmaking_instant(&ticket_id)
                    .and_then(|due| due.duration_since(now).ok())
                    .unwrap_or(MIN_PUMP_PAUSE)
                    .clamp(MIN_PUMP_PAUSE, MAX_PUMP_PAUSE);
                (events, in_process, pause)
            };
            for event in events {
                event.publish(&callback).await;
            }
            // A ticket the store no longer holds, or one that has stopped being processed, has
            // had the last of its statuses reported above: there is nothing further to wait for.
            if !in_process {
                return;
            }
            ::tokio::time::sleep(pause).await;
        }
    });
}
