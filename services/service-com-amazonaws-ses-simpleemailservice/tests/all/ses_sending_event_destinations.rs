// SPDX-License-Identifier: CC0-1.0

//! Which of the account's destinations receives the events of a message Amazon SES has
//! ACCEPTED — end to end over the wire, with Amazon SNS mounted beside this service on ONE
//! engine exactly as the assembled router mounts them.
//!
//! THE RULE: a send produces the events of one message — it was accepted (`send`) and it reached
//! its recipients' mail servers (`delivery`) — and each event is published to every destination
//! the ACCOUNT has bound for it, and to no other:
//!
//! * every event destination of the configuration set the send named that is `Enabled` and whose
//!   `MatchingEventTypes` names that event's type;
//! * the Amazon SNS topic the matching notification class is bound to on the identity the send is
//!   ATTRIBUTED to — the most specific identity of the account that is VERIFIED for the `Source`,
//!   which is the mailbox's own identity where that is verified and the verified domain above it
//!   otherwise. A topic bound to an identity whose verification was only REQUESTED therefore
//!   takes no notification of a send that went out under the domain that carried it: all it was
//!   ever told is that it was validated when it was bound.
//!
//! What the rows span — what the rule generalises over: what the account holds for the mailbox
//! the send is made from (an identity whose verification is still pending, one that is verified,
//! and no identity of its own at all), whether the destination is on, which event types it
//! matches (both, one, neither), and whether the send names the configuration set at all. Every
//! row drives the SAME trace; only the account's state and the send differ.
//!
//! Every topic and subscription here is made through Amazon SNS's OWN operations over the
//! in-process callback, and what each row asserts is the message Amazon SNS itself recorded as
//! delivered to the subscription — so a row that passes is a row where the document really
//! reached the topic.
//!
//! Events are published AFTER the message is accepted, so every assertion waits for the
//! CONDITION — the documents being there — rather than for a span of time, and a row that must
//! see NO notification on a topic waits for the notification the SAME send owes another topic
//! first, so "not published" is told apart from "not published yet".

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use service_com_amazonaws_ses_simpleemailservice::state::notification_topics::TOPIC_VALIDATED_NOTIFICATION_TYPE;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    account, call, emulator_with_sns_and_engine, field, grant_production_access,
    settle_verifications, sns, Destination, Field, REGION,
};

/// The domain identity every row verifies, and therefore the domain every send below goes out
/// under unless the mailbox itself is verified.
const DOMAIN: &str = "events.example.com";

/// The mailbox every row sends from, which sits in [`DOMAIN`].
const SENDER: &str = "sender@events.example.com";

/// The mailbox every row sends to, which is outside this account altogether.
const RECIPIENT: &str = "someone@elsewhere.example.net";

/// The subject every row's message carries, which is what its `commonHeaders` reports.
const SUBJECT: &str = "the subject of the accepted message";

/// How long a row waits for the documents a send owes, and how often it looks.
///
/// Generously longer than an in-process publish takes: what a row asserts is the documents, never
/// how quickly they arrived, so a loaded host makes this wait more patient and never less.
const PUBLICATION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a row waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The `eventType` of the acceptance of a message, and of its delivery, as a published document
/// spells each.
const SEND_EVENT: &str = "Send";
const DELIVERY_EVENT: &str = "Delivery";

/// What the account holds for the mailbox a row sends from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressIdentity {
    /// The address was asked about and its verification has not completed.
    Pending,
    /// The address is verified in its own right.
    Verified,
    /// The account holds no identity for the address at all.
    Absent,
}

/// The identity a row's send is attributed to, and therefore whose topic its notification
/// reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attributed {
    /// The mailbox's own identity.
    Address,
    /// The domain above it.
    Domain,
}

/// One row: what the account holds, what the configuration set's destination takes, and what the
/// send names.
struct Row {
    case: &'static str,
    /// What the account holds for [`SENDER`].
    address_identity: AddressIdentity,
    /// `EventDestination.Enabled`.
    enabled: bool,
    /// `EventDestination.MatchingEventTypes`.
    event_types: &'static [&'static str],
    /// Whether the send names the configuration set at all.
    through_the_set: bool,
    /// The `eventType`s the set's destination must receive, in the order the events happen.
    expected_events: &'static [&'static str],
    /// Whose Delivery topic must receive the send's notification.
    attributed: Attributed,
}

/// The rows the table spans.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a pending address identity under a verified domain",
            address_identity: AddressIdentity::Pending,
            enabled: true,
            event_types: &["send", "delivery"],
            through_the_set: true,
            expected_events: &[SEND_EVENT, DELIVERY_EVENT],
            attributed: Attributed::Domain,
        },
        Row {
            case: "a verified address identity under a verified domain",
            address_identity: AddressIdentity::Verified,
            enabled: true,
            event_types: &["send", "delivery"],
            through_the_set: true,
            expected_events: &[SEND_EVENT, DELIVERY_EVENT],
            attributed: Attributed::Address,
        },
        Row {
            case: "a mailbox with no identity of its own under a verified domain",
            address_identity: AddressIdentity::Absent,
            enabled: true,
            event_types: &["send", "delivery"],
            through_the_set: true,
            expected_events: &[SEND_EVENT, DELIVERY_EVENT],
            attributed: Attributed::Domain,
        },
        Row {
            case: "a destination that is switched off",
            address_identity: AddressIdentity::Pending,
            enabled: false,
            event_types: &["send", "delivery"],
            through_the_set: true,
            expected_events: &[],
            attributed: Attributed::Domain,
        },
        Row {
            case: "a destination matching only event types this send does not produce",
            address_identity: AddressIdentity::Pending,
            enabled: true,
            event_types: &["bounce", "complaint", "open", "click"],
            through_the_set: true,
            expected_events: &[],
            attributed: Attributed::Domain,
        },
        Row {
            case: "a destination matching only the delivery",
            address_identity: AddressIdentity::Verified,
            enabled: true,
            event_types: &["delivery"],
            through_the_set: true,
            expected_events: &[DELIVERY_EVENT],
            attributed: Attributed::Address,
        },
        Row {
            case: "a destination matching only the acceptance",
            address_identity: AddressIdentity::Pending,
            enabled: true,
            event_types: &["send"],
            through_the_set: true,
            expected_events: &[SEND_EVENT],
            attributed: Attributed::Domain,
        },
        Row {
            case: "a send that names no configuration set",
            address_identity: AddressIdentity::Pending,
            enabled: true,
            event_types: &["send", "delivery"],
            through_the_set: false,
            expected_events: &[],
            attributed: Attributed::Domain,
        },
    ]
}

/// The ARN of the Amazon SES identity `name` in [`REGION`], which is what a published document
/// reports as the `sourceArn` of a send that went out under it.
fn identity_arn(name: &str) -> String {
    format!("arn:aws:ses:{REGION}:{}:identity/{name}", account())
}

/// One awsQuery call of this service that must be served.
async fn served(router: &MultiServiceRouter, action: &str, params: &[Field], case: &str) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must be served, got {status} with {body}"
    );
    body
}

/// A topic of this account, and a subscription to it, through Amazon SNS's own operations.
///
/// Answers the pair `(topic ARN, subscription ARN)`: the subscription is what Amazon SNS records
/// each delivered notification against, so it is what a row reads the published documents from.
async fn subscribed_topic(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sns(router)
        .create_topic()
        .name(name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: creating the topic {name}: {error}"));
    let topic_arn = created
        .topic_arn()
        .unwrap_or_else(|| panic!("case {case:?}: the created topic has an ARN"))
        .to_string();
    let subscribed = sns(router)
        .subscribe()
        .topic_arn(&topic_arn)
        .protocol("sqs")
        .endpoint(format!("arn:aws:sqs:{REGION}:{}:{name}-queue", account()))
        .return_subscription_arn(true)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: subscribing to {topic_arn}: {error}"));
    let subscription_arn = subscribed
        .subscription_arn()
        .unwrap_or_else(|| panic!("case {case:?}: the subscription has an ARN"))
        .to_string();
    (topic_arn, subscription_arn)
}

/// The messages Amazon SNS has delivered to `subscription_arn`, in the order it delivered them,
/// read out of Amazon SNS's OWN store.
fn delivered(engine: &Arc<engine::InMemoryEngine>, subscription_arn: &str) -> Vec<String> {
    let state = service_com_amazonaws_sns_amazonsimplenotificationservice::state::service_state(
        &**engine,
    )
    .expect("Amazon SNS has a store on the engine it is mounted on");
    let held = state.lock();
    held.delivered
        .get(subscription_arn)
        .map(|messages| {
            messages
                .iter()
                .map(|message| message.message.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Look at what `subscription_arn` has been delivered until it holds at least `wanted` messages,
/// or [`PUBLICATION_DEADLINE`] passes; answers everything delivered by then.
///
/// A POLL LOOP, not a wait: it ends as soon as the documents are there, so the deadline only
/// decides when documents that never arrive are a failure rather than how long a row takes.
async fn delivered_eventually(
    engine: &Arc<engine::InMemoryEngine>,
    subscription_arn: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + PUBLICATION_DEADLINE;
    loop {
        let held = delivered(engine, subscription_arn);
        if held.len() >= wanted || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `message` as the JSON document a subscriber parses.
fn document(case: &str, message: &str) -> Value {
    serde_json::from_str(message)
        .unwrap_or_else(|error| panic!("case {case:?}: {message:?} must be JSON: {error}"))
}

/// The string at `member` of `document`.
fn member(case: &str, document: &Value, member: &str) -> String {
    document
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: {document} must carry a {member}"))
        .to_string()
}

/// Put the account into the state `row` describes and answer the Region-scoped identity name the
/// send is attributed to.
async fn given_identities(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>, row: &Row) {
    served(
        router,
        "VerifyDomainIdentity",
        &[field("Domain", DOMAIN)],
        row.case,
    )
    .await;
    if row.address_identity == AddressIdentity::Verified {
        served(
            router,
            "VerifyEmailIdentity",
            &[field("EmailAddress", SENDER)],
            row.case,
        )
        .await;
    }
    // The verification the clock owes every identity recorded SO FAR is carried through here, so
    // an identity recorded after this call is the one that is still pending.
    settle_verifications(engine);
    if row.address_identity == AddressIdentity::Pending {
        served(
            router,
            "VerifyEmailIdentity",
            &[field("EmailAddress", SENDER)],
            row.case,
        )
        .await;
    }
}

/// Bind `topic_arn` as the Delivery topic of `identity`.
async fn bind_delivery_topic(
    router: &MultiServiceRouter,
    case: &str,
    identity: &str,
    topic_arn: &str,
) {
    served(
        router,
        "SetIdentityNotificationTopic",
        &[
            field("Identity", identity),
            field("NotificationType", "Delivery"),
            field("SnsTopic", topic_arn),
        ],
        case,
    )
    .await;
}

#[tokio::test]
async fn a_sends_events_reach_only_the_destinations_bound_for_them() {
    for (index, row) in rows().iter().enumerate() {
        // One engine per row, so what a row observes is what its OWN send published.
        let (router, engine) = emulator_with_sns_and_engine();
        grant_production_access(&engine);
        given_identities(&router, &engine, row).await;

        // Three destinations, each with its own subscription: the configuration set's event
        // destination, the domain identity's Delivery topic, and the mailbox's own.
        let (event_topic, event_subscription) =
            subscribed_topic(&router, row.case, &format!("ses-events-{index}")).await;
        let (domain_topic, domain_subscription) =
            subscribed_topic(&router, row.case, &format!("ses-domain-{index}")).await;
        let (address_topic, address_subscription) =
            subscribed_topic(&router, row.case, &format!("ses-address-{index}")).await;

        bind_delivery_topic(&router, row.case, DOMAIN, &domain_topic).await;
        if row.address_identity != AddressIdentity::Absent {
            bind_delivery_topic(&router, row.case, SENDER, &address_topic).await;
        }
        // Every topic has been told it was validated by the call that bound it; the documents a
        // row is about are the ones the SEND publishes, so the notices are taken off the count
        // here.
        let notices_on_domain = delivered_eventually(&engine, &domain_subscription, 1)
            .await
            .len();
        let notices_on_address = delivered_eventually(
            &engine,
            &address_subscription,
            usize::from(row.address_identity != AddressIdentity::Absent),
        )
        .await
        .len();

        let configuration_set = format!("events-{index}");
        served(
            &router,
            "CreateConfigurationSet",
            &[field("ConfigurationSet.Name", &configuration_set)],
            row.case,
        )
        .await;
        let (status, body) = crate::harness::create_event_destination(
            &router,
            &configuration_set,
            "to-the-topic",
            row.enabled,
            row.event_types,
            &Destination::Sns(event_topic.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the event destination must be created, got {status} with {body}",
            row.case
        );

        let mut params = vec![
            field("Source", SENDER),
            field("Destination.ToAddresses.member.1", RECIPIENT),
            field("Message.Subject.Data", SUBJECT),
            field("Message.Body.Text.Data", "the body of the accepted message"),
            field("Tags.member.1.Name", "campaign"),
            field("Tags.member.1.Value", "spring"),
        ];
        if row.through_the_set {
            params.push(field("ConfigurationSetName", &configuration_set));
        }
        let body = served(&router, "SendEmail", &params, row.case).await;
        let message_id = crate::harness::element(&body, "MessageId")
            .unwrap_or_else(|| panic!("case {:?}: the send answers with a MessageId", row.case));

        // The identity the send went out under, which decides BOTH halves of the rule: the ARN
        // every document reports, and which topic the notification reaches.
        let (attributed, notified, notified_notices, bypassed, bypassed_notices) =
            match row.attributed {
                Attributed::Domain => (
                    DOMAIN,
                    &domain_subscription,
                    notices_on_domain,
                    &address_subscription,
                    notices_on_address,
                ),
                Attributed::Address => (
                    SENDER,
                    &address_subscription,
                    notices_on_address,
                    &domain_subscription,
                    notices_on_domain,
                ),
            };

        // 1. The attributed identity's topic receives the send's Delivery notification.
        let on_notified =
            delivered_eventually(&engine, notified, notified_notices + 1).await;
        assert_eq!(
            on_notified.len(),
            notified_notices + 1,
            "case {:?}: {attributed:?}'s Delivery topic must receive exactly one notification of \
             this send, got {on_notified:?}",
            row.case
        );
        let notification = document(row.case, &on_notified[notified_notices]);
        assert_eq!(
            (
                member(row.case, &notification, "notificationType"),
                notification.get("eventType").cloned(),
            ),
            (DELIVERY_EVENT.to_string(), None),
            "case {:?}: an identity's notification names its notification class and no event \
             type, got {notification}",
            row.case
        );
        assert_eq!(
            (
                member(row.case, &notification["mail"], "messageId"),
                member(row.case, &notification["mail"], "sourceArn"),
                member(row.case, &notification["mail"], "source"),
            ),
            (
                message_id.clone(),
                identity_arn(attributed),
                SENDER.to_string()
            ),
            "case {:?}: the notification must report this message, sent under {attributed:?}, got \
             {notification}",
            row.case
        );
        assert_eq!(
            notification["delivery"]["recipients"],
            serde_json::json!([RECIPIENT]),
            "case {:?}: the delivery must name the recipients the send was accepted for, got \
             {notification}",
            row.case
        );
        // "Sets whether Amazon SES includes the original email headers in the Amazon SNS
        // notifications of a specified type": nothing asked for them here.
        assert_eq!(
            notification["mail"].get("headers"),
            None,
            "case {:?}: a notification carries the header block only where the identity asks for \
             it, got {notification}",
            row.case
        );

        // 2. The set's event destination receives exactly the events it matches, in order.
        let on_destination =
            delivered_eventually(&engine, &event_subscription, row.expected_events.len()).await;
        let events: Vec<String> = on_destination
            .iter()
            .map(|message| member(row.case, &document(row.case, message), "eventType"))
            .collect();
        assert_eq!(
            events,
            row.expected_events,
            "case {:?}: the event destination must receive exactly the events it matches, got \
             {on_destination:?}",
            row.case
        );
        for message in &on_destination {
            let event = document(row.case, message);
            assert_eq!(
                (
                    member(row.case, &event["mail"], "messageId"),
                    member(row.case, &event["mail"], "sourceArn"),
                ),
                (message_id.clone(), identity_arn(attributed)),
                "case {:?}: every event must report this message, sent under {attributed:?}, got \
                 {event}",
                row.case
            );
            assert_eq!(
                event["mail"]["tags"]["ses:configuration-set"],
                serde_json::json!([configuration_set]),
                "case {:?}: an event names the configuration set the send was made through, got \
                 {event}",
                row.case
            );
            assert_eq!(
                event["mail"]["tags"]["campaign"],
                serde_json::json!(["spring"]),
                "case {:?}: an event carries the tags the send stamped the message with, got \
                 {event}",
                row.case
            );
            // An event destination receives the message's headers whatever an identity's
            // notification settings say.
            assert_eq!(
                event["mail"]["commonHeaders"]["subject"],
                serde_json::json!(SUBJECT),
                "case {:?}: an event reports the message's own header block, got {event}",
                row.case
            );
        }

        // 3. The identity the send was NOT attributed to receives nothing of it. Read after the
        //    notification above, which the same send owed: a topic that has still only been told
        //    it was validated by the time that one arrived is a topic this send bypassed.
        let on_bypassed = delivered(&engine, bypassed);
        assert_eq!(
            on_bypassed.len(),
            bypassed_notices,
            "case {:?}: the Delivery topic of the identity this send was not attributed to must \
             receive nothing of it, got {on_bypassed:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn binding_a_notification_topic_tells_that_topic_it_was_validated() {
    // The other half of what a topic bound to an identity's notifications receives: Amazon SES
    // validates the topic as it binds it and says so on the topic itself, for every class of
    // notification — and a call that CLEARS the topic binds nothing, so it publishes nothing.
    let (router, engine) = emulator_with_sns_and_engine();
    served(
        &router,
        "VerifyDomainIdentity",
        &[field("Domain", DOMAIN)],
        "the validated topics",
    )
    .await;
    settle_verifications(&engine);

    for (index, notification_type) in ["Bounce", "Complaint", "Delivery"].iter().enumerate() {
        let case = format!("the {notification_type} topic");
        let (topic_arn, subscription) =
            subscribed_topic(&router, &case, &format!("ses-validated-{index}")).await;
        served(
            &router,
            "SetIdentityNotificationTopic",
            &[
                field("Identity", DOMAIN),
                field("NotificationType", *notification_type),
                field("SnsTopic", &topic_arn),
            ],
            &case,
        )
        .await;
        let notices = delivered_eventually(&engine, &subscription, 1).await;
        assert_eq!(
            notices.len(),
            1,
            "case {case:?}: a topic bound to an identity's notifications is told it was \
             validated, got {notices:?}"
        );
        let notice = document(&case, &notices[0]);
        assert_eq!(
            member(&case, &notice, "notificationType"),
            TOPIC_VALIDATED_NOTIFICATION_TYPE,
            "case {case:?}: the notice names the succeeded subscription, got {notice}"
        );
        // What the notice tells a subscriber it has been wired up FOR: the topic that was
        // validated, the identity whose notifications it now takes, and the class it was bound
        // for — each taken from the call that bound it.
        let message = member(&case, &notice, "message");
        for part in [topic_arn.as_str(), DOMAIN, *notification_type] {
            assert!(
                message.contains(part),
                "case {case:?}: the notice must name {part:?}, got {message:?}"
            );
        }

        // Clearing the topic binds nothing: the subscription holds exactly what the binding
        // published, read against a pipe already known to have delivered.
        served(
            &router,
            "SetIdentityNotificationTopic",
            &[
                field("Identity", DOMAIN),
                field("NotificationType", *notification_type),
                field("SnsTopic", ""),
            ],
            &case,
        )
        .await;
        let after = delivered(&engine, &subscription);
        assert_eq!(
            after.len(),
            1,
            "case {case:?}: clearing the topic publishes nothing, got {after:?}"
        );
    }
}

#[tokio::test]
async fn a_notification_carries_the_header_block_the_identity_asks_for() {
    // `SetIdentityHeadersInNotificationsEnabled`: "sets whether Amazon SES includes the original
    // email headers in the Amazon SNS notifications of a specified type", so the identity's own
    // setting decides whether the notification its topic receives carries the message's headers.
    let (router, engine) = emulator_with_sns_and_engine();
    grant_production_access(&engine);
    let case = "headers in a delivery notification";
    served(
        &router,
        "VerifyDomainIdentity",
        &[field("Domain", DOMAIN)],
        case,
    )
    .await;
    settle_verifications(&engine);
    let (topic_arn, subscription) = subscribed_topic(&router, case, "ses-headers").await;
    bind_delivery_topic(&router, case, DOMAIN, &topic_arn).await;
    served(
        &router,
        "SetIdentityHeadersInNotificationsEnabled",
        &[
            field("Identity", DOMAIN),
            field("NotificationType", "Delivery"),
            field("Enabled", "true"),
        ],
        case,
    )
    .await;
    let published_by_the_binding = delivered_eventually(&engine, &subscription, 1).await.len();

    served(
        &router,
        "SendEmail",
        &[
            field("Source", SENDER),
            field("Destination.ToAddresses.member.1", RECIPIENT),
            field("Message.Subject.Data", SUBJECT),
            field("Message.Body.Text.Data", "the body of the accepted message"),
        ],
        case,
    )
    .await;

    let held = delivered_eventually(&engine, &subscription, published_by_the_binding + 1).await;
    let notification = document(
        case,
        held.get(published_by_the_binding)
            .unwrap_or_else(|| panic!("case {case:?}: the send must publish one notification")),
    );
    assert_eq!(
        (
            notification["mail"]["headersTruncated"].clone(),
            notification["mail"]["commonHeaders"]["subject"].clone(),
        ),
        (serde_json::json!(false), serde_json::json!(SUBJECT)),
        "case {case:?}: the notification must carry the message's own header block, got \
         {notification}"
    );
    let from = notification["mail"]["headers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the headers are a list, got {notification}"))
        .iter()
        .find(|header| header["name"] == serde_json::json!("From"))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the message writes a From line, got {notification}"));
    assert_eq!(
        from["value"],
        serde_json::json!(SENDER),
        "case {case:?}: the reported From line is the one the message carries, got {notification}"
    );
}
