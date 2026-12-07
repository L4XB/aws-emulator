// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that CAN be idempotent on a token does when the request states
//! that member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the
//! store afterwards.
//!
//! The rule under test: **the idempotency token is an OPTIONAL member of every call that takes
//! it. A request that omits it is a legal call — one that is idempotent on nothing — so it is
//! SERVED and does exactly what the same call with a token does, except that it has no replay
//! key: the resource it minted reads back through that resource's own Describe, a second call
//! of the same shape mints a second resource (or collides with the first by NAME) rather than
//! replaying it, and nothing of the request stands ahead of resolving the resource the request
//! names, so a create whose event bus does not exist is answered about that bus. A value the
//! member CANNOT carry is a different matter: the member's own constraints exclude it and it
//! is refused in AWS's constraint envelope (`crate::idempotency_token_value_boundary`).**
//!
//! Why the member is optional: `smithy_query(query="shape",
//! shape="CreateEventBusRequest,CreateEventSourceRequest,CreateSubscriberRequest,RotateWebhookCredentialsRequest")`
//! shows `ClientToken` on exactly those four inputs — `@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$` — and marks NONE of them `@required`; the member's own
//! documentation says "The SDK generates one automatically when the field is omitted", so a
//! request that reaches the service without it asks for a create that is not idempotent, not
//! for a refusal. `CreateEventBus`'s own 400-class errors are `LimitExceededException` (a
//! quota) and the service-common `InvalidInputException` ("A request parameter is missing or
//! not valid."), neither of which is about an omitted optional member.
//!
//! The rows span what the rule generalises over:
//!
//! * every call that takes the member — the creates of a bus, of an EventSource and of a
//!   subscriber, and the rotation of a webhook credential — so the rule is keyed to no one
//!   operation and to creates alone;
//! * what the create carries BESIDE the member: nothing but the member the model requires,
//!   each optional member the shape declares (a description, tags, a storage configuration at
//!   each published bound of its retention period) and the published bounds of the resource
//!   name (the shortest the grammar admits, one of exactly the length maximum, and one
//!   carrying every punctuation character it allows);
//! * whether the resource the request names is there: a create on a live bus is served, and
//!   one on a bus that does not exist is answered about the BUS, which is what says an omitted
//!   token leaves nothing standing ahead of that resolution;
//! * what the absence COSTS the caller: two token-less creates of different names mint two
//!   resources and a repeat of one name collides, where the same create repeated with one
//!   token replays the first resource.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled
//! for that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::delete_event_bus::DeleteEventBus;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_event_source::DescribeEventSource;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, DeleteEventBusInput, DescribeEventBusInput, DescribeEventSourceInput,
    DescribeSubscriberInput, ListEventBusesInput, RotateWebhookCredentialsInput,
    StorageConfiguration, UpdateEventBusInput,
};
use eventsv2::ops::update_event_bus::UpdateEventBus;

use crate::modelled_input_refusal::{
    bus_names, create_bus, create_source, create_subscriber, encoded, fresh_client_token, refusal,
    rendered, source_names, subscriber_names, unminted_arn, Wire, REGION,
    RESOURCE_NOT_FOUND_EXCEPTION, WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The error code of a create whose NAME is already taken.
///
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` —
/// `ResourceAlreadyExistsException`, `@httpError` 409 ("A resource with the same name already
/// exists."). It is what a token-less repeat of a create earns, since there is no token for
/// the service to replay the first create under.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";

/// The status that refusal is served on: that shape's own `@httpError(409)`.
const ALREADY_EXISTS_STATUS: u16 = 409;

/// The published bounds of `EventBusName`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` — `Name` is
/// `@length` 1..256 with `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`.
const EVENT_BUS_NAME_MAX: usize = 256;

/// The published bounds of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — `@range` 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

// ---------------------------------------------------------------------------
// The rule, over every call that takes the member
// ---------------------------------------------------------------------------

/// Every create of this service omitting the member is served, and each resource it minted
/// reads back through that resource's own Describe.
#[tokio::test]
async fn every_create_omitting_the_token_is_served_and_reads_back() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "tokenless-host-bus")
        .await;

    let case = "a bus create omitting the member";
    let created = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("tokenless-bus", None))
        .await;
    let minted = created
        .event_bus_arn
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted EventBusArn, got {created:?}"));
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: minted.clone(),
            },
        )
        .await;
    assert_eq!(
        read.name.as_deref(),
        Some("tokenless-bus"),
        "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
        read.name
    );

    let case = "an event-source create omitting the member";
    let created = wire
        .ok::<CreateEventSource<InMemoryEngine>>(
            case,
            &create_source("tokenless-source", &host, None),
        )
        .await;
    let source_arn = created.event_source_arn.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected a minted EventSourceArn, got {created:?}")
    });
    let read = wire
        .ok::<DescribeEventSource<InMemoryEngine>>(
            case,
            &DescribeEventSourceInput {
                event_source_arn: source_arn,
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored source must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    let case = "a subscriber create omitting the member";
    let created = wire
        .ok::<CreateSubscriber<InMemoryEngine>>(
            case,
            &create_subscriber("tokenless-subscriber", &host, None),
        )
        .await;
    let subscriber_arn = created.subscriber_arn.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected a minted SubscriberArn, got {created:?}")
    });
    let read = wire
        .ok::<DescribeSubscriber<InMemoryEngine>>(case, &DescribeSubscriberInput { subscriber_arn })
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored subscriber must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    // And the enumerations report exactly what those creates minted.
    let case = "what the token-less creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        buses.contains(&"tokenless-bus".to_string()),
        "case {case:?}: the served create must mint its bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &host).await;
    assert_eq!(
        sources,
        vec!["tokenless-source".to_string()],
        "case {case:?}: the bus must hold the source the token-less create minted"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert_eq!(
        subscribers,
        vec!["tokenless-subscriber".to_string()],
        "case {case:?}: the bus must hold the subscriber the token-less create minted"
    );
}

/// One row: a bus create that omits the token, described by what it carries BESIDE it.
struct BusRow {
    carries: &'static str,
    name: String,
    description: Option<String>,
    tags: Option<HashMap<String, String>>,
    retention: Option<i32>,
}

impl BusRow {
    /// The request this row sends: everything it carries, and no `ClientToken` at all.
    fn request(&self) -> CreateEventBusInput {
        CreateEventBusInput {
            name: self.name.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            storage_configuration: self.retention.map(|days| StorageConfiguration {
                retention_period_in_days: Some(days),
            }),
            client_token: None,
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

/// The rule over the PAYLOAD: a bus create omitting the member is served whatever else it
/// carries, and the bus it minted carries what the request asked for.
#[tokio::test]
async fn a_bus_create_omitting_the_token_is_served_whatever_else_it_carries() {
    let wire = Wire::new();

    for row in bus_rows() {
        let case = format!("a bus create carrying {} and no token", row.carries);
        let created = wire
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request())
            .await;
        let arn = created.event_bus_arn.clone().unwrap_or_else(|| {
            panic!("case {case:?}: expected a minted EventBusArn, got {created:?}")
        });

        let read = wire
            .ok::<DescribeEventBus<InMemoryEngine>>(
                &case,
                &DescribeEventBusInput {
                    event_bus_arn: arn.clone(),
                },
            )
            .await;
        assert_eq!(
            read.name.as_ref(),
            Some(&row.name),
            "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
            read.name
        );
        if let Some(asked) = row.description.as_ref() {
            assert_eq!(
                read.description.as_ref(),
                Some(asked),
                "case {case:?}: the stored bus must carry the description the create asked for, \
                 got {:?}",
                read.description
            );
        }
        if let Some(asked) = row.retention {
            let reported = read
                .storage_configuration
                .as_ref()
                .and_then(|storage| storage.retention_period_in_days);
            assert_eq!(
                reported,
                Some(asked),
                "case {case:?}: the stored bus must carry the retention period the create asked \
                 for, got {reported:?}"
            );
        }
    }

    let case = "what the token-less creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus, got {held:?}",
            row.carries
        );
    }
}

/// The resource the request names decides the call, because an omitted token stands nowhere
/// ahead of it: a create with no token on a bus that does not exist is answered about the BUS.
#[tokio::test]
async fn a_create_omitting_the_token_is_answered_about_the_bus_it_names() {
    let wire = Wire::new();
    let absent = unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz");

    for (case, operation, body) in [
        (
            "an event-source create omitting the token, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "orphan-source",
                &absent,
                None,
            )),
        ),
        (
            "a subscriber create omitting the token, on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            )),
        ),
    ] {
        let (status, body) = wire.send(operation, body).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the bus the request names to decide it, got {status} with \
             {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
        );
    }
}

/// What the absence COSTS the caller: a create with no token is idempotent on nothing, so a
/// second create of another name mints a second bus and a repeat of the SAME name collides,
/// where the same create repeated with ONE token replays the bus the first minted.
#[tokio::test]
async fn a_create_omitting_the_token_replays_nothing() {
    let wire = Wire::new();

    let case = "the first token-less create";
    let first = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replay-free-bus", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted EventBusArn"));

    let case = "a second token-less create of another name";
    let second = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replay-free-bus-2", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted EventBusArn"));
    assert_ne!(
        first, second,
        "case {case:?}: a create that is idempotent on nothing must mint a resource of its own"
    );

    let case = "a token-less repeat of a name already taken";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("replay-free-bus", None))
        .await;
    assert_eq!(
        status, ALREADY_EXISTS_STATUS,
        "case {case:?}: with no token to replay, the repeat must collide by name, got {status} \
         with {:?}",
        rendered(&body)
    );
    let (code, message) = refusal(case, &body);
    assert_eq!(
        code, RESOURCE_ALREADY_EXISTS_EXCEPTION,
        "case {case:?}: expected {RESOURCE_ALREADY_EXISTS_EXCEPTION}, got {code:?} with \
         {message:?}"
    );

    // The complement: the same repeat carrying ONE token replays the bus that token minted.
    let token = fresh_client_token();
    let case = "a create stating a token";
    let minted = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some(&token)))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted EventBusArn"));
    let case = "the same create stating the same token";
    let replayed = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some(&token)))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: expected the replayed EventBusArn"));
    assert_eq!(
        minted, replayed,
        "case {case:?}: a retry carrying the same token must replay the bus it minted"
    );
}

// ---------------------------------------------------------------------------
// The operations that take no token at all
// ---------------------------------------------------------------------------

/// An operation whose input declares no `ClientToken` is served without one too, so the rule
/// reaches exactly the calls that take the member: a listing, a read, an update and a delete,
/// each driven with no token anywhere in the request.
#[tokio::test]
async fn an_operation_that_takes_no_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let case = "the bus the read, the listing, the update and the delete address";
    let bus = wire.active_bus(case, "token-scope-bus").await;

    let case = "ListEventBuses";
    let listed = wire
        .ok::<ListEventBuses<InMemoryEngine>>(
            case,
            &ListEventBusesInput {
                max_results: WHOLE_PAGE,
                ..Default::default()
            },
        )
        .await;
    assert!(
        listed.event_buses.as_ref().is_some_and(|buses| buses
            .iter()
            .any(|held| held.event_bus_arn.as_deref() == Some(bus.as_str()))),
        "case {case:?}: expected the listing to hold the live bus, got {listed:?}"
    );

    let case = "DescribeEventBus";
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: bus.clone(),
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(bus.as_str()),
        "case {case:?}: expected the bus the read addressed, got {:?}",
        read.event_bus_arn
    );

    let case = "UpdateEventBus";
    let updated = wire
        .ok::<UpdateEventBus<InMemoryEngine>>(
            case,
            &UpdateEventBusInput {
                event_bus_arn: bus.clone(),
                description: Some("updated without an idempotency token".to_string()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        updated.description.as_deref(),
        Some("updated without an idempotency token"),
        "case {case:?}: expected the update to apply what it carried, got {:?}",
        updated.description
    );

    let case = "DeleteEventBus";
    let (status, body) = wire
        .call::<DeleteEventBus<InMemoryEngine>>(&DeleteEventBusInput {
            event_bus_arn: bus.clone(),
        })
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be served without a token, got {status} with {:?}",
        rendered(&body)
    );
}

// ---------------------------------------------------------------------------
// The rule on a call that is not a create
// ---------------------------------------------------------------------------

/// The one call that takes the token and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request omitting the member is served and does
/// rotate, and a rotation naming an EventSource that does not exist is answered about that
/// EventSource.
#[tokio::test]
async fn a_rotation_omitting_the_token_is_served() {
    let wire = Webhooks::new();
    let case = "the webhook EventSource the rotations address";
    let (source_arn, secret_arn) = wire
        .webhook_source(
            case,
            "tokenless-webhook",
            webhook(static_token(Some("the-first-token"))),
        )
        .await;

    let case = "a rotation omitting the member";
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
    assert_ne!(
        wire.credential(case, &secret_arn).await,
        before,
        "case {case:?}: a served rotation must replace the credential that was there"
    );

    // A well-formed `WebhookEventSourceArn` this service never minted: the modelled pattern
    // pins the identifier segment at 25 characters.
    // Source: `smithy_query(query="shape", shape="WebhookEventSourceArn")`.
    let absent = format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    );
    let case = "a rotation omitting the member, of an EventSource that does not exist";
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent,
            credential: None,
            client_token: None,
        })
        .await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the EventSource the request names to decide it, got {status} \
         with {:?}",
        rendered(&body)
    );
    let (code, message) = refusal(case, &body);
    assert_eq!(
        code, RESOURCE_NOT_FOUND_EXCEPTION,
        "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
    );
}
