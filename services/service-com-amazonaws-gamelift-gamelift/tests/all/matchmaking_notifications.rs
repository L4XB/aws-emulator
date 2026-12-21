// SPDX-License-Identifier: CC0-1.0

//! The MATCHMAKING EVENTS a matchmaker publishes to the Amazon SNS topic its
//! `NotificationTarget` names, driven end to end with Amazon SNS and Amazon SQS mounted beside
//! GameLift on ONE engine — the shape `core/router/src/lib.rs` mounts them in — so each event
//! is asserted where a client really sees it: on the queue subscribed to that topic.
//!
//! THE RULE UNDER TEST: a matchmaking configuration whose `NotificationTarget` names a topic
//! ("[a]n SNS topic ARN that is set up to receive matchmaking notifications") publishes every
//! status its tickets REACH to that topic as it is reached — the request being processed, the
//! match proposed for it, and the match completing, each naming the ticket it is about — while
//! a configuration that names no target publishes nothing, until one is set, from which point
//! its tickets' later statuses are published like any other's. Grounded in that member and in
//! `StartMatchmaking`'s own doc: "[t]rack matchmaking events to respond as needed and acquire
//! game session connection information for successfully completed matches[;] ticket status
//! updates are tracked using event notification through Amazon Simple Notification Service,
//! which is defined in the matchmaking configuration."
//!
//! The table spans what the rule generalises over: how the matchmaker places its matches
//! (standalone, and in a game session its queue starts), whether the players must accept the
//! proposed match, and how many requests the match is built from (one, and two reported by one
//! event). The recorded case — a single request on a matchmaker with a notification target — is
//! one row.
//!
//! Every wait here is on the CONDITION the test is about: an event on the queue, a ticket's own
//! status, or the ABSENCE of an event over a window the positive rows show a delivery arrives
//! inside a fraction of. Nothing is asserted about how fast the host runs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::game_session_placements::queue_with;
use crate::hosting_loop::{create_fleet, ec2_fleet, gamelift_arn, GameLift, REGION};

/// How long a row looks for an event before giving up. Generous: far longer than every span
/// the matchmaking progression is owed at, so a loaded host slows the test down rather than
/// failing it.
const EVENT_WAIT: Duration = Duration::from_secs(90);

/// How often a row looks meanwhile.
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// How long an ABSENCE is watched for: any event at all for a matchmaker that names no target,
/// and a second copy of an event that was already published. This is the bound those
/// assertions test, and the positive rows show a delivery that does happen arrives well inside
/// it.
const WITHHELD_WINDOW: Duration = Duration::from_secs(3);

/// The service principal Amazon SNS delivers to a subscribed queue as, which the queue's own
/// policy has to allow the send for.
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// The Amazon SNS client a suite creates the matchmaker's notification topic with, over the
/// same in-process callback a handler publishes an event through.
fn sns(gamelift: &GameLift) -> ::aws_sdk_sns::Client {
    ::service_common::sns_client::sns_client(&gamelift.callback(), REGION)
}

/// The Amazon SQS client a suite reads the delivered events with.
fn sqs(gamelift: &GameLift) -> ::aws_sdk_sqs::Client {
    ::service_common::sqs_client::sqs_client_over_callback(&gamelift.callback(), REGION)
}

/// A topic a matchmaker can be pointed at, with a queue subscribed to it: the topic's ARN and
/// the url of that queue.
async fn given_topic_delivering_to_a_queue(
    gamelift: &GameLift,
    case: &str,
    name: &str,
) -> (String, String) {
    let queues = sqs(gamelift);
    let created = queues
        .create_queue()
        .queue_name(format!("{name}-queue"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateQueue({name}) failed: {error:?}"));
    let queue_url = created
        .queue_url()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue({name}) answered no QueueUrl"))
        .to_string();
    let queue_arn = queue_arn(gamelift, case, &queue_url).await;
    // "The Amazon SQS queue policy allows the Amazon SNS topic to send messages to the queue":
    // without it the subscribed queue is granted nothing and the delivery is refused.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowMatchmakingEventDelivery",
            "Effect": "Allow",
            "Principal": {"Service": SNS_PRINCIPAL},
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
        }],
    })
    .to_string();
    queues
        .set_queue_attributes()
        .queue_url(&queue_url)
        .attributes(::aws_sdk_sqs::types::QueueAttributeName::Policy, policy)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: SetQueueAttributes failed: {error:?}"));

    let topics = sns(gamelift);
    let topic = topics
        .create_topic()
        .name(format!("{name}-topic"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateTopic({name}) failed: {error:?}"));
    let topic_arn = topic
        .topic_arn()
        .unwrap_or_else(|| panic!("case {case:?}: CreateTopic({name}) answered no TopicArn"))
        .to_string();
    topics
        .subscribe()
        .topic_arn(&topic_arn)
        .protocol("sqs")
        .endpoint(&queue_arn)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: Subscribe({name}) failed: {error:?}"));
    (topic_arn, queue_url)
}

/// The ARN of the queue at `queue_url`, as Amazon SQS reports it.
async fn queue_arn(gamelift: &GameLift, case: &str, queue_url: &str) -> String {
    let attributes = sqs(gamelift)
        .get_queue_attributes()
        .queue_url(queue_url)
        .attribute_names(::aws_sdk_sqs::types::QueueAttributeName::QueueArn)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: GetQueueAttributes failed: {error:?}"));
    attributes
        .attributes()
        .and_then(|held| held.get(&::aws_sdk_sqs::types::QueueAttributeName::QueueArn))
        .unwrap_or_else(|| panic!("case {case:?}: the queue reports no QueueArn"))
        .to_string()
}

/// Receive everything waiting on the queue at `queue_url`, delete it, and hand back the events
/// its messages carried.
///
/// A notification Amazon SNS delivers to a queue arrives inside the notification envelope,
/// whose `Message` is the published body, so the event is read out of that member.
async fn delivered(gamelift: &GameLift, case: &str, queue_url: &str) -> Vec<Value> {
    let queues = sqs(gamelift);
    let received = queues
        .receive_message()
        .queue_url(queue_url)
        .max_number_of_messages(10)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: ReceiveMessage failed: {error:?}"));
    let mut held = Vec::new();
    for message in received.messages() {
        if let Some(handle) = message.receipt_handle() {
            queues
                .delete_message()
                .queue_url(queue_url)
                .receipt_handle(handle)
                .send()
                .await
                .unwrap_or_else(|error| panic!("case {case:?}: DeleteMessage failed: {error:?}"));
        }
        let body = message.body().unwrap_or_default();
        let parsed = serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: a delivered message is not JSON ({error}): {body:?}")
        });
        match parsed.get("Message").and_then(Value::as_str) {
            Some(enveloped) => held.push(
                serde_json::from_str::<Value>(enveloped).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: the notification's Message is not JSON ({error}): \
                         {enveloped:?}"
                    )
                }),
            ),
            None => held.push(parsed),
        }
    }
    held
}

/// Look again at the queue until an event of `event_type` is there, appending everything seen
/// to `seen`, and answer that event.
async fn wait_for_event(
    gamelift: &GameLift,
    case: &str,
    queue_url: &str,
    event_type: &str,
    seen: &mut Vec<Value>,
) -> Value {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        if let Some(event) = seen.iter().find(|event| type_of(event) == event_type) {
            return event.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no {event_type} event reached the notification target, event types \
             seen: {:?}",
            types_seen(seen)
        );
        seen.extend(delivered(gamelift, case, queue_url).await);
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Keep reading the queue for [`WITHHELD_WINDOW`], appending everything that arrives to `seen`:
/// the window an ABSENCE is asserted over.
async fn drain_for_the_withheld_window(
    gamelift: &GameLift,
    case: &str,
    queue_url: &str,
    seen: &mut Vec<Value>,
) {
    let deadline = Instant::now() + WITHHELD_WINDOW;
    while Instant::now() < deadline {
        seen.extend(delivered(gamelift, case, queue_url).await);
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The `type` of one event, i.e. which matchmaking event it is.
fn type_of(event: &Value) -> &str {
    event["detail"]["type"].as_str().unwrap_or_default()
}

/// How many of each event type `events` holds, which is what the once-per-status rule is
/// asserted on.
fn types_seen(events: &[Value]) -> BTreeMap<String, usize> {
    let mut counted: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        *counted.entry(type_of(event).to_string()).or_default() += 1;
    }
    counted
}

/// The ticket ids one event names, in order.
fn tickets_of(event: &Value) -> Vec<String> {
    event["detail"]["tickets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|ticket| ticket["ticketId"].as_str().map(str::to_string))
        .collect()
}

/// A rule set body declaring `teams`, in the FlexMatch rule language
/// `CreateMatchmakingRuleSet` accepts.
fn rule_set_body(teams: &Value) -> String {
    json!({"ruleLanguageVersion": "1.0", "teams": teams}).to_string()
}

/// Create a rule set declaring `teams` and a matchmaking configuration on it, with `settings`
/// merged into the create request, and answer the configuration's name.
async fn matchmaker_with(gamelift: &GameLift, name: &str, teams: Value, settings: Value) -> String {
    gamelift
        .ok(
            "CreateMatchmakingRuleSet",
            json!({"Name": format!("{name}-rules"), "RuleSetBody": rule_set_body(&teams)}),
        )
        .await;
    let mut request = json!({
        "Name": name,
        "RuleSetName": format!("{name}-rules"),
        "RequestTimeoutSeconds": 43200,
        "AcceptanceRequired": false,
        "FlexMatchMode": "STANDALONE",
    });
    for (key, value) in settings.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    gamelift.ok("CreateMatchmakingConfiguration", request).await;
    name.to_string()
}

/// The ticket `DescribeMatchmaking` reports for `ticket_id`.
async fn describe(gamelift: &GameLift, ticket_id: &str) -> Value {
    let described = gamelift
        .ok("DescribeMatchmaking", json!({"TicketIds": [ticket_id]}))
        .await;
    described["TicketList"][0].clone()
}

/// Look again until the ticket `ticket_id` names reads one of `wanted`, and answer it.
async fn wait_for_status(gamelift: &GameLift, case: &str, ticket_id: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        let ticket = describe(gamelift, ticket_id).await;
        if ticket["Status"].as_str() == Some(wanted) {
            return ticket;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: ticket {ticket_id:?} must reach {wanted} before the deadline, got \
             {ticket}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// One row: a matchmaker, the requests submitted to it, and whether its proposed match has to
/// be accepted before it is placed.
struct Row {
    case: &'static str,
    /// The teams the matchmaker's rule set declares.
    teams: Value,
    /// The members this row adds to the create request (`FlexMatchMode`,
    /// `GameSessionQueueArns`, `AcceptanceRequired`, `AcceptanceTimeoutSeconds`).
    settings: Value,
    /// The requests the match is built from: a ticket id and the players it is for.
    tickets: Vec<(&'static str, Value)>,
    /// Whether the players of the proposed match have to accept it.
    accepted: bool,
    /// Whether the match runs in a game session, i.e. whether the succeeded event reports the
    /// connection information of one.
    hosted: bool,
}

/// RULE: a matchmaker whose `NotificationTarget` names a topic publishes each status its
/// tickets reach to that topic — the request being processed, the match proposed for it, and
/// the match completing — once each, naming the tickets it is about.
#[tokio::test]
async fn a_matchmakers_notification_target_receives_the_events_of_its_tickets() {
    let gamelift = GameLift::new();
    // A fleet and the queue that places matches on it, for the row whose matchmaker hosts its
    // match in a game session. Nothing waits for the fleet here: the match is not proposed for
    // a span yet, and a placement no destination can host is retried until one can.
    let fleet_id = create_fleet(&gamelift, ec2_fleet("notified-match-fleet")).await;
    let queue = queue_with(
        &gamelift,
        "notified-match-queue",
        &[gamelift_arn(&format!("fleet/{fleet_id}"))],
    )
    .await;

    let rows = [
        Row {
            case: "a standalone matchmaker, one request fills the match",
            teams: json!([{"name": "crew", "minPlayers": 1, "maxPlayers": 1}]),
            settings: json!({}),
            tickets: vec![("notified-solo", json!([{"PlayerId": "notified-player-1"}]))],
            accepted: false,
            hosted: false,
        },
        Row {
            case: "the players must accept the proposed match",
            teams: json!([{"name": "crew", "minPlayers": 1, "maxPlayers": 1}]),
            settings: json!({"AcceptanceRequired": true, "AcceptanceTimeoutSeconds": 600}),
            tickets: vec![(
                "notified-accepted",
                json!([{"PlayerId": "notified-player-2"}]),
            )],
            accepted: true,
            hosted: false,
        },
        Row {
            case: "two requests fill one match, reported by one event",
            teams: json!([
                {"name": "red", "minPlayers": 1, "maxPlayers": 1},
                {"name": "blue", "minPlayers": 1, "maxPlayers": 1},
            ]),
            settings: json!({}),
            tickets: vec![
                ("notified-red", json!([{"PlayerId": "notified-player-3"}])),
                ("notified-blue", json!([{"PlayerId": "notified-player-4"}])),
            ],
            accepted: false,
            hosted: false,
        },
        Row {
            case: "a queued matchmaker, whose match runs in a game session",
            teams: json!([{"name": "crew", "minPlayers": 2, "maxPlayers": 2}]),
            settings: json!({
                "FlexMatchMode": "WITH_QUEUE",
                "GameSessionQueueArns": [gamelift_arn(&format!("gamesessionqueue/{queue}"))],
            }),
            tickets: vec![(
                "notified-hosted",
                json!([
                    {"PlayerId": "notified-player-5"},
                    {"PlayerId": "notified-player-6"},
                ]),
            )],
            accepted: false,
            hosted: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("notified-matchmaker-{index}");
        let (topic_arn, queue_url) = given_topic_delivering_to_a_queue(&gamelift, case, &name).await;
        let mut settings = row.settings.clone();
        settings["NotificationTarget"] = Value::from(topic_arn.as_str());
        let configuration =
            matchmaker_with(&gamelift, &name, row.teams.clone(), settings).await;
        let configuration_arn = gamelift_arn(&format!("matchmakingconfiguration/{configuration}"));

        for (ticket_id, players) in &row.tickets {
            gamelift
                .ok(
                    "StartMatchmaking",
                    json!({
                        "TicketId": ticket_id,
                        "ConfigurationName": &configuration,
                        "Players": players,
                    }),
                )
                .await;
        }

        let mut seen: Vec<Value> = Vec::new();
        // "The matchmaking request is currently being processed": the first thing a subscriber
        // learns, once per request.
        let searching = wait_for_event(
            &gamelift,
            case,
            &queue_url,
            "MatchmakingSearching",
            &mut seen,
        )
        .await;
        assert_eq!(
            searching["detail-type"].as_str(),
            Some("GameLift Matchmaking Event"),
            "case {case:?}: an event must say which class of event it is, got {searching}"
        );
        assert_eq!(
            searching["source"].as_str(),
            Some("aws.gamelift"),
            "case {case:?}: an event must name the service it is about, got {searching}"
        );
        assert_eq!(
            searching["account"].as_str(),
            Some(engine::emulator_account_id()),
            "case {case:?}: an event must name the account it is about, got {searching}"
        );
        assert_eq!(
            searching["region"].as_str(),
            Some(REGION),
            "case {case:?}: an event must name the Region it is about, got {searching}"
        );
        assert_eq!(
            searching["resources"],
            json!([configuration_arn]),
            "case {case:?}: an event must name the matchmaker it is about, got {searching}"
        );
        assert!(
            searching["id"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: an event must carry an id, got {searching}"
        );

        // "A match has been proposed": one event for the match, naming every ticket of it.
        let proposed = wait_for_event(
            &gamelift,
            case,
            &queue_url,
            "PotentialMatchCreated",
            &mut seen,
        )
        .await;
        let expected_tickets: Vec<String> = row
            .tickets
            .iter()
            .map(|(ticket_id, _)| (*ticket_id).to_string())
            .collect();
        let mut proposed_tickets = tickets_of(&proposed);
        proposed_tickets.sort();
        let mut wanted = expected_tickets.clone();
        wanted.sort();
        assert_eq!(
            proposed_tickets, wanted,
            "case {case:?}: the proposal must name every request the match was built from, got \
             {proposed}"
        );
        assert_eq!(
            proposed["detail"]["acceptanceRequired"].as_bool(),
            Some(row.accepted),
            "case {case:?}: the proposal must say whether the players have to accept it, got \
             {proposed}"
        );
        if row.accepted {
            assert_eq!(
                proposed["detail"]["acceptanceTimeout"].as_i64(),
                Some(600),
                "case {case:?}: a proposal that must be accepted must say by when, got {proposed}"
            );
            assert!(
                proposed["detail"]["matchId"]
                    .as_str()
                    .is_some_and(|match_id| !match_id.is_empty()),
                "case {case:?}: the proposal must name the match it is for, got {proposed}"
            );
            for (ticket_id, players) in &row.tickets {
                wait_for_status(&gamelift, case, ticket_id, "REQUIRES_ACCEPTANCE").await;
                let player_ids: Vec<Value> = players
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|player| player["PlayerId"].clone())
                    .collect();
                gamelift
                    .ok(
                        "AcceptMatch",
                        json!({
                            "TicketId": ticket_id,
                            "PlayerIds": player_ids,
                            "AcceptanceType": "ACCEPT",
                        }),
                    )
                    .await;
            }
        }

        // "Players have been matched and a game session is ready to host the players."
        let succeeded =
            wait_for_event(&gamelift, case, &queue_url, "MatchmakingSucceeded", &mut seen).await;
        let mut succeeded_tickets = tickets_of(&succeeded);
        succeeded_tickets.sort();
        assert_eq!(
            succeeded_tickets, wanted,
            "case {case:?}: the success must name every request of the match, got {succeeded}"
        );
        for (ticket_id, players) in &row.tickets {
            let reported = describe(&gamelift, ticket_id).await;
            assert_eq!(
                reported["Status"].as_str(),
                Some("COMPLETED"),
                "case {case:?}: the event and a read of ticket {ticket_id:?} must agree, got \
                 {reported}"
            );
            let event_ticket = succeeded["detail"]["tickets"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|ticket| ticket["ticketId"].as_str() == Some(*ticket_id))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {ticket_id:?} must be named by {succeeded}")
                });
            assert_eq!(
                event_ticket["players"].as_array().map(Vec::len),
                players.as_array().map(Vec::len),
                "case {case:?}: the event must name every player of {ticket_id:?}, got \
                 {event_ticket}"
            );
            // "Team information is added after a match has been successfully completed."
            for player in event_ticket["players"].as_array().cloned().unwrap_or_default() {
                assert!(
                    player["team"].as_str().is_some_and(|team| !team.is_empty()),
                    "case {case:?}: a matched player must carry its team, got {event_ticket}"
                );
                assert!(
                    player["playerId"]
                        .as_str()
                        .is_some_and(|player_id| !player_id.is_empty()),
                    "case {case:?}: a matched player must be named, got {event_ticket}"
                );
            }
        }
        let session = &succeeded["detail"]["gameSessionInfo"];
        assert!(
            session["players"]
                .as_array()
                .is_some_and(|players| !players.is_empty()),
            "case {case:?}: the success must name the matched players, got {succeeded}"
        );
        if row.hosted {
            // "A ticket in this state contains the necessary connection information for
            // players", which the event carries off the session itself.
            let reported = wait_for_status(&gamelift, case, row.tickets[0].0, "COMPLETED").await;
            assert_eq!(
                session["gameSessionArn"].as_str(),
                reported["GameSessionConnectionInfo"]["GameSessionArn"].as_str(),
                "case {case:?}: the event and the ticket must name one game session, got \
                 {succeeded} and {reported}"
            );
            assert!(
                session["ipAddress"]
                    .as_str()
                    .is_some_and(|ip| !ip.is_empty())
                    && session["port"].as_i64().is_some_and(|port| port > 0),
                "case {case:?}: the success must report where the match is hosted, got {succeeded}"
            );
            for player in session["players"].as_array().cloned().unwrap_or_default() {
                assert!(
                    player["playerSessionId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {case:?}: a player of a hosted match holds its player session, got \
                     {succeeded}"
                );
            }
        } else {
            assert!(
                session["gameSessionArn"].is_null(),
                "case {case:?}: a standalone match runs in no game session, got {succeeded}"
            );
        }

        // Each status is published ONCE: one proposal and one success for the match, and one
        // searching event per request, with nothing more arriving afterwards.
        drain_for_the_withheld_window(&gamelift, case, &queue_url, &mut seen).await;
        let counted = types_seen(&seen);
        assert_eq!(
            counted.get("MatchmakingSucceeded").copied(),
            Some(1),
            "case {case:?}: the match must be reported as succeeded once, got {counted:?}"
        );
        assert_eq!(
            counted.get("PotentialMatchCreated").copied(),
            Some(1),
            "case {case:?}: the match must be proposed once, got {counted:?}"
        );
        assert_eq!(
            counted.get("MatchmakingSearching").copied(),
            Some(row.tickets.len()),
            "case {case:?}: each request must be reported as searching once, got {counted:?}"
        );
    }
}

/// RULE (the other half): a matchmaker that names NO notification target publishes nothing,
/// and one that is given a target publishes the statuses reached from then on.
#[tokio::test]
async fn a_matchmaker_publishes_nothing_until_a_notification_target_is_set() {
    let case = "a matchmaker with no notification target";
    let gamelift = GameLift::new();
    let (topic_arn, queue_url) =
        given_topic_delivering_to_a_queue(&gamelift, case, "unwired-matchmaker").await;
    let configuration = matchmaker_with(
        &gamelift,
        "unwired-matchmaker",
        json!([{"name": "crew", "minPlayers": 1, "maxPlayers": 1}]),
        json!({}),
    )
    .await;

    gamelift
        .ok(
            "StartMatchmaking",
            json!({
                "TicketId": "unwired-ticket",
                "ConfigurationName": &configuration,
                "Players": [{"PlayerId": "unwired-player"}],
            }),
        )
        .await;
    // The request runs its whole course — the ticket really does complete — and still nothing
    // is published, because the matchmaker names no topic to publish it to.
    wait_for_status(&gamelift, case, "unwired-ticket", "COMPLETED").await;
    let mut seen: Vec<Value> = Vec::new();
    drain_for_the_withheld_window(&gamelift, case, &queue_url, &mut seen).await;
    assert!(
        seen.is_empty(),
        "case {case:?}: a matchmaker that names no notification target publishes nothing, got \
         {:?}",
        types_seen(&seen)
    );

    // Set one, and the statuses reached from now on are published to it.
    let wired = "the same matchmaker, once a notification target is set";
    gamelift
        .ok(
            "UpdateMatchmakingConfiguration",
            json!({"Name": &configuration, "NotificationTarget": &topic_arn}),
        )
        .await;
    gamelift
        .ok(
            "StartMatchmaking",
            json!({
                "TicketId": "wired-ticket",
                "ConfigurationName": &configuration,
                "Players": [{"PlayerId": "wired-player"}],
            }),
        )
        .await;
    let succeeded = wait_for_event(
        &gamelift,
        wired,
        &queue_url,
        "MatchmakingSucceeded",
        &mut seen,
    )
    .await;
    assert_eq!(
        tickets_of(&succeeded),
        vec!["wired-ticket".to_string()],
        "case {wired:?}: the event must name the request it is about, got {succeeded}"
    );
    // Nothing is published RETROACTIVELY: the request that ran before the target was set
    // reached its statuses when there was nowhere to publish them to.
    assert!(
        seen.iter()
            .all(|event| !tickets_of(event).iter().any(|ticket| ticket == "unwired-ticket")),
        "case {wired:?}: no event for the request that ran before the target was set, got {:?}",
        seen
    );
}
