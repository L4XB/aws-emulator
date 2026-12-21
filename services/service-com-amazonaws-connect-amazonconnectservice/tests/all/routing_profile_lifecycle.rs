// SPDX-License-Identifier: CC0-1.0

//! `CreateRoutingProfile` and the read behind it, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a create of a routing profile mints an identifier inside the addressed
//! instance, stores the whole profile the request describes under the instance's own ARN plus
//! the routing-profile segment, and `DescribeRoutingProfile` reports that stored profile back
//! — so every member the create carried reads back as it was sent, and the counts the read
//! publishes are derived from the configurations the profile holds. A reference the instance
//! holds no queue for, and a channel concurrency outside the range the model documents for
//! that channel, are refused instead of stored.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one recorded call. The rows
//! differ along what the rule generalises over:
//!
//! * the channels a profile enables and the concurrency each carries, at the bounds the model
//!   documents per channel, with and without a cross-channel behaviour;
//! * how many queues it names and on how many channels, inbound and manual-assignment alike,
//!   at both ends of the priority and delay bounds — a queue reached on two channels being ONE
//!   associated queue;
//! * whether it carries tags, and which `AgentAvailabilityTimer` it asks for;
//! * the published length bounds of `Name` and `Description`;
//! * each way a request can name a resource the account does not hold, each way a concurrency
//!   can fall outside its channel's documented range, and a name the instance already holds.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    CHANNEL_CONCURRENCY_RANGES, DEFAULT_AGENT_AVAILABILITY_TIMER, ROUTING_PROFILE_SEGMENT,
};

use super::harness::{connect_managed, looks_like_a_uuid, Answer, Connect, ABSENT_ID};

/// The modelled `@length` bounds of `com.amazonaws.connect#RoutingProfileName`
/// (`smithy_query(query="operation",operation="CreateRoutingProfile")` -> `Name` length min 1
/// max 127).
const ROUTING_PROFILE_NAME_MAX_LENGTH: usize = 127;

/// The modelled `@length` bounds of `com.amazonaws.connect#RoutingProfileDescription`
/// (`smithy_query(query="operation",operation="CreateRoutingProfile")` -> `Description` length
/// min 1 max 250).
const ROUTING_PROFILE_DESCRIPTION_MAX_LENGTH: usize = 250;

/// The modelled `@range` bounds of `com.amazonaws.connect#Priority` and
/// `com.amazonaws.connect#Delay`, the shapes a queue configuration's order and wait target
/// (`smithy_query(query="shape",shape="RoutingProfileQueueConfig")` -> `Priority` range 1..99,
/// `Delay` range 0..9999).
const PRIORITY_MINIMUM: i64 = 1;
/// See [`PRIORITY_MINIMUM`].
const PRIORITY_MAXIMUM: i64 = 99;
/// See [`PRIORITY_MINIMUM`].
const DELAY_MINIMUM: i64 = 0;
/// See [`PRIORITY_MINIMUM`].
const DELAY_MAXIMUM: i64 = 9999;

/// The modelled `@range` maximum of `com.amazonaws.connect#Concurrency`, the shape every
/// channel's concurrency targets (`smithy_query(query="shape",shape="Concurrency")` -> range
/// min 0 max 10): a value past THIS bound is refused by the request boundary rather than by
/// the operation, whatever channel it is given for.
const CONCURRENCY_MODELLED_MAXIMUM: i64 = 10;

/// The sentence this service's `ResourceNotFoundException` carries, written out here rather
/// than read off the implementation so the suite pins the text itself.
const RESOURCE_NOT_FOUND: &str = "Resource not found";

/// The routing-profile calls this suite drives, on the shared fixture.
impl Connect {
    /// `CreateRoutingProfile`: `PUT /routing-profiles/{InstanceId}`.
    async fn create_routing_profile(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/routing-profiles/{instance_id}"),
            Some(body),
        )
        .await
    }

    /// `DescribeRoutingProfile`: `GET /routing-profiles/{InstanceId}/{RoutingProfileId}`.
    async fn describe_routing_profile(&self, instance_id: &str, routing_profile_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/routing-profiles/{instance_id}/{routing_profile_id}"),
            None,
        )
        .await
    }

    /// `CreateQueue`, handing back the identifier of the queue it minted — what a routing
    /// profile's queue references name.
    async fn routing_profile_queue_id(&self, instance_id: &str, name: &str) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/queues/{instance_id}"),
                Some(json!({ "Name": name, "HoursOfOperationId": ABSENT_ID })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateQueue {name}: got {} {}",
            created.status, created.body
        );
        created.body["QueueId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateQueue answers a QueueId, got {}", created.body))
            .to_string()
    }
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// One channel entry of a `MediaConcurrencies` list.
fn channel(name: &str, concurrency: i64) -> Value {
    json!({ "Channel": name, "Concurrency": concurrency })
}

/// One inbound queue configuration: the queue, the channel it is reached on, and the order and
/// wait a contact in it is handled with.
fn queue_config(queue_id: &str, channel_name: &str, priority: i64, delay: i64) -> Value {
    json!({
        "QueueReference": { "QueueId": queue_id, "Channel": channel_name },
        "Priority": priority,
        "Delay": delay,
    })
}

/// One manual-assignment queue configuration: the queue and the channel alone.
fn manual_queue_config(queue_id: &str, channel_name: &str) -> Value {
    json!({ "QueueReference": { "QueueId": queue_id, "Channel": channel_name } })
}

/// A `CreateRoutingProfile` body: the four required members, plus whichever optional ones the
/// row carries, each as the member name the model spells and the value it sends.
fn routing_profile_body(
    name: &str,
    description: &str,
    default_outbound_queue_id: &str,
    media_concurrencies: Value,
    extras: Vec<(&str, Value)>,
) -> Value {
    let mut body = json!({
        "Name": name,
        "Description": description,
        "DefaultOutboundQueueId": default_outbound_queue_id,
        "MediaConcurrencies": media_concurrencies,
    });
    let object = body.as_object_mut().expect("a request body object");
    for (member, value) in extras {
        object.insert(member.to_string(), value);
    }
    body
}

/// One row of the round-trip table: a profile to create and what the read behind it must
/// report.
struct Row {
    case: &'static str,
    description: String,
    media_concurrencies: Value,
    queue_configs: Option<Value>,
    manual_queue_configs: Option<Value>,
    agent_availability_timer: Option<&'static str>,
    tags: Option<Value>,
    /// How many DISTINCT queues the inbound configurations name.
    associated_queues: i64,
    /// The same count for the manual-assignment configurations.
    associated_manual_queues: i64,
}

#[tokio::test]
async fn every_created_routing_profile_reads_back_as_it_was_created() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("routing-profile-round-trip"))
        .await;
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;
    let first_queue_id = connect.routing_profile_queue_id(&instance_id, "Support").await;
    let second_queue_id = connect.routing_profile_queue_id(&instance_id, "Billing").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "voice only, no queues at all",
            description: "Outbound-only agents".to_string(),
            media_concurrencies: json!([channel("VOICE", 1)]),
            queue_configs: None,
            manual_queue_configs: None,
            agent_availability_timer: None,
            tags: None,
            associated_queues: 0,
            associated_manual_queues: 0,
        },
        Row {
            case: "one queue on one channel",
            description: "Chat agents".to_string(),
            media_concurrencies: json!([channel("CHAT", 5)]),
            queue_configs: Some(json!([queue_config(&first_queue_id, "CHAT", 1, 0)])),
            manual_queue_configs: None,
            agent_availability_timer: None,
            tags: None,
            associated_queues: 1,
            associated_manual_queues: 0,
        },
        Row {
            case: "one queue reached on two channels is one associated queue",
            description: "Blended agents".to_string(),
            media_concurrencies: json!([channel("VOICE", 1), channel("CHAT", 10)]),
            queue_configs: Some(json!([
                queue_config(&first_queue_id, "VOICE", 5, 30),
                queue_config(&first_queue_id, "CHAT", 5, 30),
            ])),
            manual_queue_configs: None,
            agent_availability_timer: None,
            tags: None,
            associated_queues: 1,
            associated_manual_queues: 0,
        },
        Row {
            case: "two queues at both ends of the priority and delay bounds",
            description: "Escalation agents".to_string(),
            media_concurrencies: json!([channel("CHAT", 1), channel("TASK", 10)]),
            queue_configs: Some(json!([
                queue_config(&first_queue_id, "CHAT", PRIORITY_MINIMUM, DELAY_MINIMUM),
                queue_config(&second_queue_id, "TASK", PRIORITY_MAXIMUM, DELAY_MAXIMUM),
            ])),
            manual_queue_configs: None,
            agent_availability_timer: None,
            tags: None,
            associated_queues: 2,
            associated_manual_queues: 0,
        },
        Row {
            case: "manual-assignment queues beside the inbound ones",
            description: "Pick-your-own agents".to_string(),
            media_concurrencies: json!([channel("TASK", 3)]),
            queue_configs: Some(json!([queue_config(&first_queue_id, "TASK", 2, 7)])),
            manual_queue_configs: Some(json!([
                manual_queue_config(&second_queue_id, "TASK"),
                manual_queue_config(&second_queue_id, "CHAT"),
            ])),
            agent_availability_timer: None,
            tags: None,
            associated_queues: 1,
            associated_manual_queues: 1,
        },
        Row {
            case: "the other availability timer, with tags",
            description: "Inbound-ordered agents".to_string(),
            media_concurrencies: json!([channel("VOICE", 1)]),
            queue_configs: None,
            manual_queue_configs: None,
            agent_availability_timer: Some("TIME_SINCE_LAST_INBOUND"),
            tags: Some(json!({ "team": "support", "tier": "gold" })),
            associated_queues: 0,
            associated_manual_queues: 0,
        },
        Row {
            case: "every channel the model declares, with a cross-channel behaviour",
            description: "All channels".to_string(),
            media_concurrencies: json!([
                {
                    "Channel": "VOICE",
                    "Concurrency": 1,
                    "CrossChannelBehavior": { "BehaviorType": "ROUTE_ANY_CHANNEL" },
                },
                channel("CHAT", 10),
                channel("TASK", 1),
                channel("EMAIL", 10),
            ]),
            queue_configs: Some(json!([queue_config(&outbound_queue_id, "EMAIL", 1, 0)])),
            manual_queue_configs: None,
            agent_availability_timer: Some("TIME_SINCE_LAST_ACTIVITY"),
            tags: None,
            associated_queues: 1,
            associated_manual_queues: 0,
        },
        Row {
            case: "a description at the published length maximum",
            description: "d".repeat(ROUTING_PROFILE_DESCRIPTION_MAX_LENGTH),
            media_concurrencies: json!([channel("CHAT", 1)]),
            queue_configs: None,
            manual_queue_configs: None,
            agent_availability_timer: None,
            tags: None,
            associated_queues: 0,
            associated_manual_queues: 0,
        },
    ];

    let mut minted: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // The last row also stands the `Name` bound up: a name at the published maximum is a
        // name the create takes.
        let name = if index + 1 == rows.len() {
            "n".repeat(ROUTING_PROFILE_NAME_MAX_LENGTH)
        } else {
            format!("profile-{index}")
        };
        let mut extras: Vec<(&str, Value)> = Vec::new();
        if let Some(configs) = row.queue_configs.clone() {
            extras.push(("QueueConfigs", configs));
        }
        if let Some(configs) = row.manual_queue_configs.clone() {
            extras.push(("ManualAssignmentQueueConfigs", configs));
        }
        if let Some(timer) = row.agent_availability_timer {
            extras.push(("AgentAvailabilityTimer", json!(timer)));
        }
        if let Some(tags) = row.tags.clone() {
            extras.push(("Tags", tags));
        }
        let body = routing_profile_body(
            &name,
            &row.description,
            &outbound_queue_id,
            row.media_concurrencies.clone(),
            extras,
        );
        let created = connect.create_routing_profile(&instance_id, body.clone()).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["RoutingProfileId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a RoutingProfileId, got {}",
                    created.body
                )
            })
            .to_string();
        let arn = created.body["RoutingProfileArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a RoutingProfileArn, got {}",
                    created.body
                )
            })
            .to_string();
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: expected an identifier of the minted form, got {id:?}"
        );
        assert_eq!(
            arn,
            format!("{instance_arn}/{ROUTING_PROFILE_SEGMENT}/{id}"),
            "case {case:?}: expected the instance's ARN plus the routing-profile segment, \
             got {arn:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: expected a fresh identifier, got {id:?} again"
        );
        minted.push(id.clone());

        // The round trip: what the create persisted is what the read reports, and reading it
        // twice reports the same thing.
        for pass in ["first read", "second read"] {
            let read = connect.describe_routing_profile(&instance_id, &id).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({pass}): expected HTTP 200, got {} {}",
                read.status,
                message_of(&read)
            );
            let profile = &read.body["RoutingProfile"];
            for (member, expected) in [
                ("RoutingProfileId", json!(id)),
                ("RoutingProfileArn", json!(arn)),
                ("InstanceId", json!(instance_id)),
                ("Name", json!(name)),
                ("Description", json!(row.description)),
                ("DefaultOutboundQueueId", json!(outbound_queue_id)),
                ("MediaConcurrencies", row.media_concurrencies.clone()),
                (
                    "AgentAvailabilityTimer",
                    json!(row
                        .agent_availability_timer
                        .unwrap_or(DEFAULT_AGENT_AVAILABILITY_TIMER)),
                ),
                ("NumberOfAssociatedQueues", json!(row.associated_queues)),
                (
                    "NumberOfAssociatedManualAssignmentQueues",
                    json!(row.associated_manual_queues),
                ),
                // No user is assigned to a profile this call creates.
                ("NumberOfAssociatedUsers", json!(0)),
                ("LastModifiedRegion", json!("us-east-1")),
            ] {
                assert_eq!(
                    profile[member], expected,
                    "case {case:?} ({pass}): expected {member} {expected}, got {profile}"
                );
            }
            // Tags are reported as sent, and a profile carrying none reports no `Tags` member
            // at all rather than an empty map.
            assert_eq!(
                profile.get("Tags").cloned(),
                row.tags.clone(),
                "case {case:?} ({pass}): expected the tags as sent, got {profile}"
            );
            // A created profile is not the instance's default one.
            assert_ne!(
                profile["IsDefault"],
                json!(true),
                "case {case:?} ({pass}): a created profile is not the default, got {profile}"
            );
            // The operation documents that it does not populate the associated queue ids.
            assert!(
                profile.get("AssociatedQueueIds").is_none(),
                "case {case:?} ({pass}): this read populates no AssociatedQueueIds, got \
                 {profile}"
            );
            // The instant the read reports is of the form the API expresses: epoch seconds
            // carrying at most the millisecond. The instant ITSELF is whenever the create
            // ran; only its form is asserted here.
            let last_modified = &profile["LastModifiedTime"];
            let rendered = last_modified.to_string();
            let fractional_digits = rendered
                .split_once('.')
                .map_or(0, |(_, digits)| digits.len());
            assert!(
                last_modified.is_number() && fractional_digits <= 3,
                "case {case:?} ({pass}): expected an epoch-seconds timestamp of at most \
                 millisecond precision, got {rendered}"
            );
        }
    }
}

#[tokio::test]
async fn a_concurrency_outside_its_channel_documented_range_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-profile-concurrency"))
        .await;
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;

    // Every channel the model documents a range for, at each published bound and one past
    // each. A value inside the member's own modelled `@range` but outside its channel's
    // documented range is refused by the operation, naming the member it arrived under; one
    // past the member's own modelled maximum is refused by the request boundary, which words
    // its refusals differently, so only the status is asserted for it.
    let mut rows: Vec<(String, i64, bool, Option<&str>)> = Vec::new();
    for (name, minimum, maximum) in CHANNEL_CONCURRENCY_RANGES {
        let (minimum, maximum) = (i64::from(minimum), i64::from(maximum));
        rows.push((format!("{name} at its documented minimum"), minimum, true, None));
        rows.push((format!("{name} at its documented maximum"), maximum, true, None));
        rows.push((
            format!("{name} one below its documented minimum"),
            minimum - 1,
            false,
            Some("Invalid parameter: MediaConcurrencies"),
        ));
        let past_the_maximum = maximum + 1;
        rows.push((
            format!("{name} one past its documented maximum"),
            past_the_maximum,
            false,
            (past_the_maximum <= CONCURRENCY_MODELLED_MAXIMUM)
                .then_some("Invalid parameter: MediaConcurrencies"),
        ));
    }
    // A channel the model documents no range of its own for is held to the member's modelled
    // range alone, so a value inside that range is taken.
    rows.push(("EMAIL inside the modelled range".to_string(), 4, true, None));

    for (index, (case, concurrency, served, sentence)) in rows.iter().enumerate() {
        let channel_name = case.split(' ').next().expect("a channel name");
        let body = routing_profile_body(
            &format!("concurrency-{index}"),
            "Concurrency row",
            &outbound_queue_id,
            json!([channel(channel_name, *concurrency)]),
            Vec::new(),
        );
        let answer = connect.create_routing_profile(&instance_id, body).await;
        if *served {
            assert_eq!(
                answer.status,
                200,
                "case {case:?} ({concurrency}): expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?} ({concurrency}): expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if let Some(expected) = sentence {
            let actual = message_of(&answer);
            assert_eq!(
                answer.error_code, "InvalidParameterException",
                "case {case:?} ({concurrency}): expected InvalidParameterException, got {:?}",
                answer.error_code
            );
            assert_eq!(
                actual, *expected,
                "case {case:?} ({concurrency}): expected {expected:?}, got {actual:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_reference_the_account_does_not_hold_is_refused_and_nothing_is_stored() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-profile-references"))
        .await;
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;

    // Each way a request can name a resource the account does not hold: the instance itself,
    // the outbound queue, an inbound queue configuration and a manual-assignment one. Every
    // one is this service's one not-found sentence, which quotes nothing the request carried.
    let not_found: Vec<(&str, String, Value)> = vec![
        (
            "an instance this account does not hold",
            ABSENT_ID.to_string(),
            routing_profile_body(
                "absent-instance",
                "Row",
                &outbound_queue_id,
                json!([channel("VOICE", 1)]),
                Vec::new(),
            ),
        ),
        (
            "an outbound queue the instance does not hold",
            instance_id.clone(),
            routing_profile_body(
                "absent-outbound-queue",
                "Row",
                ABSENT_ID,
                json!([channel("VOICE", 1)]),
                Vec::new(),
            ),
        ),
        (
            "an inbound queue the instance does not hold",
            instance_id.clone(),
            routing_profile_body(
                "absent-inbound-queue",
                "Row",
                &outbound_queue_id,
                json!([channel("CHAT", 1)]),
                vec![(
                    "QueueConfigs",
                    json!([queue_config(ABSENT_ID, "CHAT", 1, 0)]),
                )],
            ),
        ),
        (
            "a manual-assignment queue the instance does not hold",
            instance_id.clone(),
            routing_profile_body(
                "absent-manual-queue",
                "Row",
                &outbound_queue_id,
                json!([channel("CHAT", 1)]),
                vec![(
                    "ManualAssignmentQueueConfigs",
                    json!([manual_queue_config(ABSENT_ID, "CHAT")]),
                )],
            ),
        ),
    ];
    for (case, addressed_instance, body) in not_found {
        let answer = connect.create_routing_profile(&addressed_instance, body).await;
        let actual = message_of(&answer);
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} {actual}",
            answer.status
        );
        assert_eq!(
            answer.error_code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.error_code
        );
        assert_eq!(
            actual, RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND:?}, got {actual:?}"
        );
    }

    // A label of no form this service ever minted is the bad parameter it is, whatever the
    // store holds, and it names the member it arrived under.
    for (case, label, member) in [
        ("an instance label of another form", "not-an-id", "InstanceId"),
        ("an empty-ish instance label", "0000", "InstanceId"),
    ] {
        let body = routing_profile_body(
            "malformed-label",
            "Row",
            &outbound_queue_id,
            json!([channel("VOICE", 1)]),
            Vec::new(),
        );
        let answer = connect.create_routing_profile(label, body).await;
        let actual = message_of(&answer);
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {actual}",
            answer.status
        );
        assert_eq!(
            actual,
            format!("Invalid parameter: {member}"),
            "case {case:?}: expected the member named, got {actual:?}"
        );
    }

    // A queue reference of no form this service ever minted is refused the same way, naming
    // the reference's own member rather than the resource it could not resolve.
    for (case, extras) in [
        (
            "an inbound queue reference of another form",
            vec![(
                "QueueConfigs",
                json!([queue_config("not-an-id", "CHAT", 1, 0)]),
            )],
        ),
        (
            "a manual-assignment queue reference of another form",
            vec![(
                "ManualAssignmentQueueConfigs",
                json!([manual_queue_config("not-an-id", "CHAT")]),
            )],
        ),
    ] {
        let body = routing_profile_body(
            "malformed-queue-reference",
            "Row",
            &outbound_queue_id,
            json!([channel("CHAT", 1)]),
            extras,
        );
        let answer = connect.create_routing_profile(&instance_id, body).await;
        let actual = message_of(&answer);
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {actual}",
            answer.status
        );
        assert_eq!(
            actual, "Invalid parameter: QueueId",
            "case {case:?}: expected the member named, got {actual:?}"
        );
    }

    // Nothing any refused row described was stored: the instance holds no routing profile
    // whose read answers, so every identifier this service could have minted for them is
    // still a resource that does not exist.
    for candidate in [ABSENT_ID.to_string(), instance_id.clone()] {
        let read = connect.describe_routing_profile(&instance_id, &candidate).await;
        assert_eq!(
            read.status,
            404,
            "a refused create stores nothing ({candidate}): got {} {}",
            read.status,
            message_of(&read)
        );
    }
}

#[tokio::test]
async fn a_name_the_instance_already_holds_is_the_modelled_conflict() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-profile-duplicate"))
        .await;
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("routing-profile-duplicate-other"))
        .await;
    let (other_outbound_queue_id, _) = connect.born_queue(&other_instance).await;

    let body = |name: &str, queue_id: &str| {
        routing_profile_body(
            name,
            "Row",
            queue_id,
            json!([channel("VOICE", 1)]),
            Vec::new(),
        )
    };

    // A name is unique WITHIN its instance: the same name in another instance is another
    // resource, and the rows differ along how the name is reused.
    for (case, name) in [
        ("a plain name", "Basic Routing Profile"),
        ("a name with punctuation", "Tier-1 / Overflow"),
    ] {
        let first = connect
            .create_routing_profile(&instance_id, body(name, &outbound_queue_id))
            .await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            first.status,
            message_of(&first)
        );
        let repeated = connect
            .create_routing_profile(&instance_id, body(name, &outbound_queue_id))
            .await;
        let actual = message_of(&repeated);
        assert_eq!(
            repeated.status, 409,
            "case {case:?}: expected HTTP 409, got {} {actual}",
            repeated.status
        );
        assert_eq!(
            repeated.error_code, "DuplicateResourceException",
            "case {case:?}: expected DuplicateResourceException, got {:?}",
            repeated.error_code
        );
        assert_eq!(
            actual,
            format!("A routing profile with the name {name} already exists"),
            "case {case:?}: expected the name quoted in the duplicate sentence, got {actual:?}"
        );

        // The same name in ANOTHER instance is a profile of its own.
        let elsewhere = connect
            .create_routing_profile(&other_instance, body(name, &other_outbound_queue_id))
            .await;
        assert_eq!(
            elsewhere.status,
            200,
            "case {case:?}: a name is unique within its instance, got {} {}",
            elsewhere.status,
            message_of(&elsewhere)
        );
        // And the profile each instance holds under that name is its own: the read of one
        // instance's identifier against the other instance resolves nothing.
        let crossed = connect
            .describe_routing_profile(
                &other_instance,
                first.body["RoutingProfileId"].as_str().expect("an id"),
            )
            .await;
        assert_eq!(
            crossed.status,
            404,
            "case {case:?}: a profile belongs to its own instance, got {} {}",
            crossed.status,
            message_of(&crossed)
        );
    }
}

#[tokio::test]
async fn reading_a_routing_profile_that_was_never_created_is_the_one_not_found_sentence() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-profile-reads"))
        .await;

    // The rows differ along WHICH resource of the pair resolves to nothing, and along the
    // form of the label: a label this service could have minted is the resource that is not
    // there, and one of another form is the bad parameter it is.
    for (case, instance_label, profile_label, status, sentence) in [
        (
            "a profile the instance does not hold",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            404,
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "an instance this account does not hold",
            ABSENT_ID.to_string(),
            ABSENT_ID.to_string(),
            404,
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "an instance label of another form",
            "not-an-id".to_string(),
            ABSENT_ID.to_string(),
            400,
            "Invalid parameter: InstanceId".to_string(),
        ),
        (
            "a profile label of another form",
            instance_id.clone(),
            "not-an-id".to_string(),
            400,
            "Invalid parameter: RoutingProfileId".to_string(),
        ),
    ] {
        let answer = connect
            .describe_routing_profile(&instance_label, &profile_label)
            .await;
        let actual = message_of(&answer);
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {actual}",
            answer.status
        );
        assert_eq!(
            actual, sentence,
            "case {case:?}: expected {sentence:?}, got {actual:?}"
        );
    }
}
