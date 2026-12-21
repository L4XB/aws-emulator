// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **a member the input shape does not mark `@required` is one a request may
//! leave out, so a call stating every member the model requires, each value inside the constraints
//! its member declares, is SERVED whatever optional member it omits — the idempotency token
//! (`ClientToken`, `@idempotencyToken`) among them. Stating it not at all asks for a
//! NON-IDEMPOTENT call: the resource is minted and reported, and nothing replays it.**
//!
//! Where the rule comes from: the model.
//! `smithy_query(query="operation", operation="CreateEventBus")` marks only `Name` `@required`,
//! and `smithy_query(query="shape", shape="CreateEventBusRequest")` documents the token member as
//! one a code-generated client fills in ("The SDK generates one automatically when the field is
//! omitted"), so the member's absence states nothing for this service to refuse. The member is
//! held to its OWN constraints while it IS stated: a value its `@length` 1..64 and `@pattern`
//! exclude — the empty string among them — earns AWS's constraint envelope
//! (`crate::idempotency_token_value_boundary`).
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone, and which calls those are is read off each
//!   operation's own input schema rather than listed by hand;
//! * what the request carries BESIDE the member: nothing but the members the model requires, each
//!   optional member the shape declares (a description, tags, a storage configuration at each
//!   published bound of its retention period) and the published bounds of the resource name —
//!   each served, because the payload is no part of the decision;
//! * the COMPLEMENT of every row: the same request stating a token is served too, and the two
//!   agree on everything but the token, so omitting the member changes nothing about the resource;
//! * what the ABSENCE of the token costs: a repeat of the same tokenless create is NOT replayed —
//!   it collides with the resource the first one minted — while a repeat carrying the token of the
//!   first IS;
//! * the ORDERING the absence no longer pre-empts: a tokenless create naming a bus that does not
//!   exist is refused for the BUS, the only thing wrong with it;
//! * what a served call left behind: the resource, readable through the service's own reads;
//! * the WIRE FORM itself: a hand-built body whose map states only the member the model requires,
//!   which is the only reading that says the bytes carry no such key at all;
//! * what the rule does NOT reach: a call whose input declares no such member, which is served
//!   without one.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, ListEventBusesInput, RotateWebhookCredentialsInput, StorageConfiguration,
};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, fresh_client_token,
    rendered, source_names, subscriber_names, unminted_arn, Wire, REGION,
    RESOURCE_NOT_FOUND_EXCEPTION, WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status this service's not-found is served on: `ResourceNotFoundException`'s own
/// `@httpError(404)`.
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// The error class a second create of a name already taken earns, and the status it is served
/// on.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` —
/// `ResourceAlreadyExistsException`, `httpError` 409.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const RESOURCE_ALREADY_EXISTS_STATUS: u16 = 409;

/// The published `@length` maximum of `EventBusName`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` — `Name` is
/// `@length` 1..256 with `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`.
const EVENT_BUS_NAME_MAX: usize = 256;

/// The published `@range` of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

/// The member every call that is idempotent on a token takes it in, as the model spells it on
/// the wire.
/// Source: `smithy_query(query="shape", shape="CreateEventBusRequest")`.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The calls whose input the model declares that member on, which are the ones the rows below
/// drive.
/// Source: each operation's own input schema, which is what
/// [`the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on`] asserts.
const CALLS_TAKING_THE_MEMBER: [&str; 4] = [
    "CreateEventBus",
    "CreateEventSource",
    "CreateSubscriber",
    "RotateWebhookCredentials",
];

/// An `EventBusArn` of the modelled grammar that this service never minted, for the rows about a
/// request naming a bus that is not there.
fn absent_bus() -> String {
    unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz")
}

// ---------------------------------------------------------------------------
// Which calls the member appears on at all
// ---------------------------------------------------------------------------

/// The calls the rule is about are exactly the ones whose INPUT SHAPE declares the member —
/// read off each operation's own input schema, over every operation this service's model binds,
/// so a call that gains or loses the member is not left to review.
#[tokio::test]
async fn the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on() {
    macro_rules! declaring_the_member {
        ($($module:ident :: $operation:ident),+ $(,)?) => {{
            let mut declaring: Vec<&'static str> = Vec::new();
            $({
                type Op = eventsv2::ops::$module::$operation<InMemoryEngine>;
                let declares = <Op as Operation>::INPUT_SCHEMA
                    .members()
                    .iter()
                    .any(|member| member.member_name() == Some(CLIENT_TOKEN_MEMBER));
                if declares {
                    declaring.push(<Op as Operation>::NAME);
                }
            })+
            declaring
        }};
    }

    // Every operation the model binds.
    // Source: `smithy_query(query="digest")` — the 26 operations bound to `AWSEventsV2`.
    let declaring = declaring_the_member!(
        create_event_bus::CreateEventBus,
        create_event_source::CreateEventSource,
        create_subscriber::CreateSubscriber,
        delete_event_bus::DeleteEventBus,
        delete_event_source::DeleteEventSource,
        delete_resource_policy::DeleteResourcePolicy,
        delete_subscriber::DeleteSubscriber,
        describe_event_bus::DescribeEventBus,
        describe_event_source::DescribeEventSource,
        describe_subscriber::DescribeSubscriber,
        get_resource_policy::GetResourcePolicy,
        list_event_buses::ListEventBuses,
        list_event_sources::ListEventSources,
        list_resource_policies::ListResourcePolicies,
        list_subscribers::ListSubscribers,
        list_tags_for_resource::ListTagsForResource,
        put_events::PutEvents,
        put_raw_events::PutRawEvents,
        put_resource_policy::PutResourcePolicy,
        revoke_resource::RevokeResource,
        rotate_webhook_credentials::RotateWebhookCredentials,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_event_bus::UpdateEventBus,
        update_event_source::UpdateEventSource,
        update_subscriber::UpdateSubscriber,
    );

    let case = "the calls whose input declares the idempotency token";
    assert_eq!(
        declaring,
        CALLS_TAKING_THE_MEMBER.to_vec(),
        "case {case:?}: the rule must reach exactly the calls the model declares the member on, \
         got {declaring:?}"
    );
}

// ---------------------------------------------------------------------------
// The rule, over every create that takes the member
// ---------------------------------------------------------------------------

/// Every create whose input declares the member is SERVED when the request states it not at all,
/// and what each asked for is in the store afterwards — as it is for the same request stating a
/// token.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    let case = "a bus create stating the member not at all";
    let served = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("tokenless-bus", None))
        .await;
    assert_eq!(
        served.name.as_deref(),
        Some("tokenless-bus"),
        "case {case:?}: the served create must report the name it asked for, got {:?}",
        served.name
    );

    let case = "an event-source create stating the member not at all";
    let served = wire
        .ok::<CreateEventSource<InMemoryEngine>>(
            case,
            &create_source("tokenless-source", &host, None),
        )
        .await;
    assert_eq!(
        served.name.as_deref(),
        Some("tokenless-source"),
        "case {case:?}: the served create must report the name it asked for, got {:?}",
        served.name
    );

    let case = "a subscriber create stating the member not at all";
    let served = wire
        .ok::<CreateSubscriber<InMemoryEngine>>(
            case,
            &create_subscriber("tokenless-subscriber", &host, None),
        )
        .await;
    assert_eq!(
        served.name.as_deref(),
        Some("tokenless-subscriber"),
        "case {case:?}: the served create must report the name it asked for, got {:?}",
        served.name
    );

    // Each tokenless create minted a real resource, which the service's own reads report.
    let case = "what the tokenless creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        buses.contains(&"tokenless-bus".to_string()),
        "case {case:?}: a served create must mint its bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &host).await;
    assert!(
        sources.contains(&"tokenless-source".to_string()),
        "case {case:?}: a served create must mint its event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert!(
        subscribers.contains(&"tokenless-subscriber".to_string()),
        "case {case:?}: a served create must mint its subscriber, got {subscribers:?}"
    );

    // The complement: the same three creates, stating a token, are served and mint what they
    // asked for too — so the member's presence is no part of whether a create is served.
    let case = "the same three creates, each stating a token";
    wire.ok::<CreateEventBus<InMemoryEngine>>(
        case,
        &create_bus("tokened-bus", Some(&fresh_client_token())),
    )
    .await;
    wire.ok::<CreateEventSource<InMemoryEngine>>(
        case,
        &create_source("tokened-source", &host, Some(&fresh_client_token())),
    )
    .await;
    wire.ok::<CreateSubscriber<InMemoryEngine>>(
        case,
        &create_subscriber("tokened-subscriber", &host, Some(&fresh_client_token())),
    )
    .await;
    assert!(
        bus_names(&wire, case).await.contains(&"tokened-bus".to_string()),
        "case {case:?}: a create stating a token must mint its bus"
    );
    assert!(
        source_names(&wire, case, &host)
            .await
            .contains(&"tokened-source".to_string()),
        "case {case:?}: a create stating a token must mint its event source"
    );
    assert!(
        subscriber_names(&wire, case, &host)
            .await
            .contains(&"tokened-subscriber".to_string()),
        "case {case:?}: a create stating a token must mint its subscriber"
    );
}

/// One row: a bus create described by what it carries beside the token member.
struct BusRow {
    carries: &'static str,
    name: String,
    description: Option<String>,
    tags: Option<HashMap<String, String>>,
    retention: Option<i32>,
}

impl BusRow {
    /// The request this row sends: everything it carries, and the token member exactly as the
    /// case states it.
    fn request(&self, client_token: Option<String>) -> CreateEventBusInput {
        CreateEventBusInput {
            name: self.name.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            storage_configuration: self.retention.map(|days| StorageConfiguration {
                retention_period_in_days: Some(days),
            }),
            client_token,
            ..Default::default()
        }
    }
}

/// The rows, spanning the payload a bus create can carry and the published bounds of the name
/// grammar and of the retention period.
fn bus_rows() -> Vec<BusRow> {
    vec![
        BusRow {
            carries: "nothing but the name the model requires",
            name: "plain-create".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a description",
            name: "described-create".to_string(),
            description: Some("a bus the create described".to_string()),
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "tags",
            name: "tagged-create".to_string(),
            description: None,
            tags: Some(HashMap::from([("owner".to_string(), "orders".to_string())])),
            retention: None,
        },
        BusRow {
            carries: "a storage configuration at the published retention floor",
            name: "floor-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_FLOOR),
        },
        BusRow {
            carries: "a storage configuration at the published retention ceiling",
            name: "ceiling-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_CEILING),
        },
        BusRow {
            carries: "the shortest name the grammar admits",
            name: "a".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name of exactly the published length maximum",
            name: "n".repeat(EVENT_BUS_NAME_MAX),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name carrying every punctuation character the grammar allows",
            name: "a.b-c_d".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
    ]
}

/// The rule over the PAYLOAD: a bus create stating no token is served whatever else it carries,
/// and mints the bus it named — so the payload is no part of what decides the answer, and the
/// same payload stating a token answers the same thing.
#[tokio::test]
async fn a_bus_create_is_served_without_the_member_whatever_else_it_carries() {
    let wire = Wire::new();

    for row in bus_rows() {
        let case = format!("a bus create carrying {} and no token", row.carries);
        let served = wire
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request(None))
            .await;
        assert_eq!(
            served.name.as_ref(),
            Some(&row.name),
            "case {case:?}: the served create must report the name it asked for, got {:?}",
            served.name
        );
        assert_eq!(
            served.description, row.description,
            "case {case:?}: the served create must report the description it asked for, got {:?}",
            served.description
        );
        let reported = served
            .storage_configuration
            .as_ref()
            .and_then(|storage| storage.retention_period_in_days);
        let wanted = row.retention.unwrap_or(RETENTION_FLOOR);
        assert_eq!(
            reported,
            Some(wanted),
            "case {case:?}: the served create must report the retention period in effect \
             ({wanted}), got {reported:?}"
        );
    }

    // Every row's bus is in the store: each tokenless create minted what it named.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus, got {held:?}",
            row.carries
        );
    }

    // The complement, row for row: the same payload with a token on it is served too, on a
    // second emulator so the names do not collide with the buses above.
    let tokened = Wire::new();
    for row in bus_rows() {
        let case = format!("a bus create carrying {} and a token", row.carries);
        let served = tokened
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request(Some(fresh_client_token())))
            .await;
        assert_eq!(
            served.name.as_ref(),
            Some(&row.name),
            "case {case:?}: the served create must report the name it asked for, got {:?}",
            served.name
        );
    }
    let case = "what the creates stating a token left behind";
    let held = bus_names(&tokened, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus, got {held:?}",
            row.carries
        );
    }
}

// ---------------------------------------------------------------------------
// What the absence of the token costs: no replay
// ---------------------------------------------------------------------------

/// A call stating no token is idempotent on nothing: the SAME create sent twice without the
/// member mints once and then collides, while the second send carrying the token of the first is
/// replayed onto the resource that token minted.
#[tokio::test]
async fn a_tokenless_create_is_replayed_by_nothing() {
    let wire = Wire::new();

    let case = "the first tokenless create of a name";
    let first = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replay-probe-bus", None))
        .await;

    let case = "the same tokenless create, sent again";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("replay-probe-bus", None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_ALREADY_EXISTS_STATUS,
        RESOURCE_ALREADY_EXISTS_EXCEPTION,
        None,
    );

    // The complement: a create that DOES state a token is replayed by a retry carrying it, which
    // is what the member is for.
    let token = fresh_client_token();
    let case = "the first create of a name under a token";
    let tokened = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some(&token)))
        .await;
    let case = "the same create, sent again under the same token";
    let replayed = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some(&token)))
        .await;
    assert_eq!(
        replayed.event_bus_arn, tokened.event_bus_arn,
        "case {case:?}: a retry carrying the token must replay the bus that token minted, got \
         {:?}",
        replayed.event_bus_arn
    );
    assert_ne!(
        first.event_bus_arn, tokened.event_bus_arn,
        "case {case:?}: the two creates must have minted two buses"
    );
}

// ---------------------------------------------------------------------------
// The ordering: a tokenless create is answered by what is actually wrong with it
// ---------------------------------------------------------------------------

/// A create stating no token on a bus that does not exist is refused for the BUS — the only thing
/// wrong with it — and the refusal names the bus it could not resolve. The complement holds: the
/// same request stating a token is refused for the bus in exactly the same way.
#[tokio::test]
async fn a_tokenless_create_is_refused_for_the_bus_it_names() {
    let wire = Wire::new();
    let absent = absent_bus();

    let case = "an event-source create stating no token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source("orphan-source", &absent, None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );
    assert!(
        rendered(&body).contains("no-such-bus"),
        "case {case:?}: the refusal must name the bus it could not resolve, got {:?}",
        rendered(&body)
    );

    let case = "a subscriber create stating no token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "orphan-subscriber",
            &absent,
            None,
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );

    // The complement: with the member stated, the same two requests are answered the same way.
    let case = "an event-source create stating a token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source(
            "orphan-source",
            &absent,
            Some(&fresh_client_token()),
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );

    let case = "a subscriber create stating a token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "orphan-subscriber",
            &absent,
            Some(&fresh_client_token()),
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );
}

// ---------------------------------------------------------------------------
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all is served and
/// really does replace the credential, as does the same request stating a token.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_served() {
    let wire = Webhooks::new();
    let case = "the webhook EventSource the rotation addresses";
    let (source_arn, secret_arn) = wire
        .webhook_source(
            case,
            "token-rule-webhook",
            webhook(static_token(Some("the-first-token"))),
        )
        .await;

    let case = "a rotation stating the member not at all";
    let before = wire.credential(case, &secret_arn).await;
    let rotated = wire
        .ok::<RotateWebhookCredentials<InMemoryEngine>>(
            case,
            &RotateWebhookCredentialsInput {
                event_source_arn: source_arn.clone(),
                credential: None,
                client_token: None,
            },
        )
        .await;
    assert_eq!(
        rotated.secret_arn, secret_arn,
        "case {case:?}: a rotation leaves the SecretArn unchanged, got {:?}",
        rotated.secret_arn
    );
    let after_tokenless = wire.credential(case, &secret_arn).await;
    assert_ne!(
        after_tokenless, before,
        "case {case:?}: a served rotation must replace the credential that was there"
    );

    // The complement: the same rotation stating a token is served, and replaces it again.
    let case = "the same rotation stating a token";
    wire.ok::<RotateWebhookCredentials<InMemoryEngine>>(
        case,
        &RotateWebhookCredentialsInput {
            event_source_arn: source_arn,
            credential: None,
            client_token: Some("a-rotation-token".to_string()),
        },
    )
    .await;
    assert_ne!(
        wire.credential(case, &secret_arn).await,
        after_tokenless,
        "case {case:?}: a served rotation must replace the credential that was there"
    );
}

// ---------------------------------------------------------------------------
// The same rule, read off the bytes a client puts on the wire
// ---------------------------------------------------------------------------

/// The rule over the WIRE FORM rather than over a typed input: a body whose map states only the
/// one member the model requires is served, and so is one that states that member beside a usable
/// token — the member's absence from the body is no part of the answer.
///
/// The bodies are built by hand because a typed input cannot state the difference: a `None` token
/// is simply not encoded, so this is the only reading that says the bytes a client sends carry no
/// such key.
#[tokio::test]
async fn a_body_stating_only_the_required_member_is_served() {
    let wire = Wire::new();

    /// One `rpcv2Cbor` map entry: the key as a definite-length text string, then the item.
    fn text_entry(key: &str, value: &str, body: &mut Vec<u8>) {
        body.push(0x60 | u8::try_from(key.len()).expect("the harness keys are short"));
        body.extend_from_slice(key.as_bytes());
        body.push(0x60 | u8::try_from(value.len()).expect("the harness values are short"));
        body.extend_from_slice(value.as_bytes());
    }

    // (case, the entries the body's map holds)
    let rows: [(&str, &[(&str, &str)]); 2] = [
        (
            "a body stating the required member alone",
            &[("Name", "wire-tokenless-bus")],
        ),
        (
            "a body stating the required member and a usable token",
            &[("Name", "wire-tokened-bus"), (CLIENT_TOKEN_MEMBER, "a-token")],
        ),
    ];

    for (case, entries) in rows {
        let mut body =
            vec![0xa0 | u8::try_from(entries.len()).expect("the harness bodies are small")];
        for (key, value) in entries {
            text_entry(key, value, &mut body);
        }
        let (status, response) = wire
            .send(CreateEventBus::<InMemoryEngine>::NAME, body)
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: a body stating every member the model requires must be served, got \
             {status} with {:?}",
            rendered(&response)
        );
    }

    let case = "what the hand-built creates left behind";
    let held = bus_names(&wire, case).await;
    for name in ["wire-tokenless-bus", "wire-tokened-bus"] {
        assert!(
            held.contains(&name.to_string()),
            "case {case:?}: the served create of {name:?} must mint its bus, got {held:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// What the rule does NOT reach
// ---------------------------------------------------------------------------

/// A call whose input declares no such member states no token and is served: the rule reaches the
/// calls the model declares the member on, and no others.
#[tokio::test]
async fn a_call_that_takes_no_token_is_served_without_one() {
    let wire = Wire::new();
    let case = "a listing, whose input declares no idempotency token";
    let (status, body) = wire
        .call::<ListEventBuses<InMemoryEngine>>(&ListEventBusesInput {
            max_results: WHOLE_PAGE,
            ..Default::default()
        })
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: a call that takes no token must be served without one, got {status} \
         with {:?}",
        rendered(&body)
    );
}
