// SPDX-License-Identifier: CC0-1.0

//! The sending events Amazon SES publishes for a message this account has ACCEPTED, and WHICH of
//! the account's destinations receives each of them — what a subscriber of an identity's
//! notification topic, and of a configuration set's event destination, is handed.
//!
//! THE RULE: a send produces the events of one message — it was accepted (`send`) and it reached
//! its recipients' mail servers (`delivery`) — and each event is published to every destination
//! the ACCOUNT has bound for it, and to no other:
//!
//! * every event destination of the configuration set the send named that is `Enabled` and whose
//!   `MatchingEventTypes` names that event's type ("sets whether Amazon SES publishes events to
//!   this destination when you send an email with the associated configuration set", "the type of
//!   email sending events to publish to the event destination");
//! * the Amazon SNS topic the notification class of that event is bound to on the identity the
//!   send is ATTRIBUTED to. `SetIdentityNotificationTopic` states which identity that is: "when
//!   you send an email that uses the chosen identity in the `Source` field, Amazon SES sends
//!   notifications to the topic you specified", and `SendEmail$Source` states that an address is
//!   usable as a source when it "must be either individually verified with Amazon SES, or from a
//!   domain that has been verified with Amazon SES" — so the identity a send uses is the most
//!   specific identity of the account that is VERIFIED for the address: the mailbox's own
//!   identity where that is verified, and otherwise the verified domain above it
//!   ([`super::ComAmazonawsSesSimpleemailserviceState::sending_identity`]). An identity whose
//!   verification was only REQUESTED is not one of them, so a topic bound to it takes no event of
//!   a send made under the domain that carried it.
//!
//! Every value in a published document is READ off the message as Amazon SES sent it, off the
//! send's own parameters and off the account's store; nothing is asserted. The message's header
//! block is read by the ONE reader of one this service has ([`super::receipt_event`]), so the
//! headers an outbound event reports and the ones a receipt report reports are read the same way
//! and bounded the same way.
//!
//! The documents are ASSEMBLED while this service's store is held ([`publications`]) and
//! PUBLISHED on a task of their own once the request has been answered ([`publish`]): a publish is
//! an in-process call into another service, and no store lock is held across one. The publish is
//! best effort — the message was accepted before any event of it existed — so a destination that
//! does not take an event leaves a line for an operator and the accepted send stands.
//!
//! What is NOT published from here, and why: a `CloudWatchDestination` takes no document at all —
//! what it receives is one datapoint of the metric named after the event — so it is not a
//! destination this publication reaches. The SES v2 surface publishes the events of ITS OWN sends
//! from its own crate (`service-com-amazonaws-sesv2-simpleemailservice-v2`'s
//! `state::event_publication`): the two surfaces hold their event destinations in separate stores,
//! under different modelled shapes and different `EventType` spellings, and only this surface has
//! identity notification topics at all, so each publishes over the store it owns.

use ::serde_json::{json, Map, Value};

/// The `MatchingEventTypes` entry for the acceptance of a message — "`send` — the call was
/// successful and Amazon SES is attempting to deliver the email" — as the model spells it (the
/// value set is [`crate::ops::types::EVENT_TYPE_VALUES`]).
const SEND_EVENT_TYPE: &str = "send";

/// The same for the message reaching its recipients — "`delivery` — Amazon SES successfully
/// delivered the email to the recipient's mail server".
const DELIVERY_EVENT_TYPE: &str = "delivery";

/// The published spelling of the acceptance, which is the value the document's own `eventType`
/// member carries.
const SEND_EVENT: &str = "Send";

/// The published spelling of the delivery, which is both the document's `eventType` and — for the
/// notification an identity's topic receives — its `notificationType`, since
/// [`super::NotificationType::Delivery`] is that same class of notification.
const DELIVERY_EVENT: &str = "Delivery";

/// The member a document published to an event destination names the event in.
const EVENT_TYPE_MEMBER: &str = "eventType";

/// The member a document published to an identity's notification topic names the notification
/// class in.
const NOTIFICATION_TYPE_MEMBER: &str = "notificationType";

/// The member the event's own facts are carried in, for each of the two events: a document names
/// that object after the event it is of.
const SEND_OBJECT: &str = "send";
const DELIVERY_OBJECT: &str = "delivery";

/// The message tag Amazon SES applies to every send made through a configuration set: the set
/// itself.
const CONFIGURATION_SET_TAG: &str = "ses:configuration-set";

/// The message tag naming the domain the message was sent from, which is the domain of the
/// sending identity's address.
const FROM_DOMAIN_TAG: &str = "ses:from-domain";

/// The reply the receiving side gives when it takes a message: the 2.0.0 enhanced status code of
/// RFC 3463, the one a message the receiver accepted earns. This emulator answers for the mail
/// servers a send here reaches, so this is its own reply rather than a value from elsewhere.
const DELIVERY_SMTP_RESPONSE: &str = "250 2.0.0 OK";

/// One message this account has accepted, as the publication reads it.
///
/// Every member is what the send itself settled: nothing here is looked up, so the same value
/// serves a send that composed its message from parts and one that carried its own.
#[derive(Debug, Clone, Copy)]
pub struct AcceptedSend<'a> {
    /// The id the send was accepted under, which is the `mail` object's `messageId`.
    pub message_id: &'a str,
    /// The addr-spec of the `Source` the message was sent from, which is the `mail` object's
    /// `source`.
    pub source: &'a str,
    /// The identity ARN the request authorized this send through, when it named one: such a send
    /// is made on behalf of the identity that ARN names, so that is the identity the events are
    /// attributed to and the ARN the `mail` object reports.
    pub source_arn: Option<&'a str>,
    /// The envelope recipients the message was accepted for, which the `mail` object reports as
    /// its `destination` and a delivery reports as its `recipients`.
    pub destinations: &'a [String],
    /// The message's RFC 5322 bytes AS AMAZON SES SENDS THEM, which the reported header block is
    /// read off.
    pub raw: &'a [u8],
    /// The configuration set the send named, when it named one.
    pub configuration_set: Option<&'a str>,
    /// The tags the request stamped the message with, in request order.
    pub tags: &'a [(String, String)],
    /// The instant the message was accepted, which the `mail` object is stamped with and a
    /// delivery's processing time is measured from.
    pub accepted_at: ::std::time::SystemTime,
}

/// One publication an accepted message owes: the document, and the resource of another service it
/// is published to.
///
/// Built from the store ([`publications`]) and carried out once the store is released
/// ([`publish`]), so the two halves of a publication cannot read different state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publication {
    /// A document published to an Amazon SNS topic: a configuration set's `SNSDestination`, or
    /// the topic an identity's notifications are bound to.
    Topic {
        /// The topic the document is published to.
        topic_arn: String,
        /// The document, as the message of one publish.
        message: String,
    },
    /// A document put on an Amazon Data Firehose delivery stream as one record: a configuration
    /// set's `KinesisFirehoseDestination`.
    Stream {
        /// The stream's own name, as Firehose's API addresses it.
        delivery_stream: String,
        /// The document, as the data of one record.
        record: String,
    },
}

/// Everything the acceptance of `send` publishes, in the order the events happen: the message was
/// accepted, and then it reached its recipients.
///
/// Read with this service's store HELD — every decision here is about that store: which identity
/// the send is attributed to, where that identity's notifications go, and which destinations of
/// the named configuration set take which event. Nothing is written.
///
/// `region` is the Region the accepting request was signed for, which is the Region the identity
/// the send is attributed to belongs to: no text of a request chooses the Region an ARN is built
/// in.
#[must_use]
pub fn publications(
    state: &super::ComAmazonawsSesSimpleemailserviceState,
    region: &str,
    send: &AcceptedSend<'_>,
) -> Vec<Publication> {
    // The identity the send is attributed to, which is what both halves of the rule turn on: the
    // ARN the events report, and whose notification topics receive them. Where the request
    // authorized the send through an identity ARN it is that ARN's identity
    // ([`super::send_parameters::weighed_identity`], the one reading of that pair this service
    // makes).
    let weighed = super::send_parameters::weighed_identity(send.source_arn, send.source);
    let attributed = state.sending_identity(weighed);
    let source_arn = match send.source_arn.map(str::trim).filter(|arn| !arn.is_empty()) {
        // "It is the ARN of the identity that is associated with the sending authorization
        // policy that permits you to send for the email address specified in the Source
        // parameter": a send made under such an authorization goes out under that identity, so
        // the document reports the ARN the request named.
        Some(arn) => arn.to_string(),
        None => crate::service::authorization::identity_arn(
            region,
            attributed.map_or(send.source, |identity| identity.name.as_str()),
        ),
    };
    let destinations = send
        .configuration_set
        .and_then(|name| state.configuration_sets.get(name))
        .map_or(&[][..], |set| set.event_destinations.as_slice());

    // When the message reached its recipients, which is what the delivery is stamped with and
    // what the time Amazon SES held the message is measured to.
    let delivered_at = ::std::time::SystemTime::now();
    let delivery = delivery(send, region, delivered_at);
    // An event destination receives the message's headers whatever the identity's notification
    // settings say: those settings are about the identity's own notifications
    // (`SetIdentityHeadersInNotificationsEnabled`), not about a configuration set's events.
    let event_mail = mail(send, &source_arn, true, Some(tags(send)));

    let mut publications = Vec::new();
    publications.extend(matching(
        destinations,
        SEND_EVENT_TYPE,
        &document(
            (EVENT_TYPE_MEMBER, SEND_EVENT),
            &event_mail,
            // "The call was successful and Amazon SES is attempting to deliver the email": the
            // acceptance itself is the whole event, so its own object carries nothing.
            (SEND_OBJECT, json!({})),
        ),
    ));
    publications.extend(matching(
        destinations,
        DELIVERY_EVENT_TYPE,
        &document(
            (EVENT_TYPE_MEMBER, DELIVERY_EVENT),
            &event_mail,
            (DELIVERY_OBJECT, delivery.clone()),
        ),
    ));

    // The identity's own notification for this class, published to the topic that identity has
    // bound for it — and to that identity's topic only, which is what the identity-precedence
    // rule above decides.
    if let Some(identity) = attributed {
        if let Some(topic_arn) = identity.notifications.topic(super::NotificationType::Delivery) {
            // "Sets whether Amazon SES includes the original email headers in the Amazon SNS
            // notifications of a specified type": a notification carries the header block only
            // where the identity asks for it.
            let headers = identity
                .notifications
                .headers_enabled(super::NotificationType::Delivery);
            publications.push(Publication::Topic {
                topic_arn: topic_arn.to_string(),
                message: document(
                    (NOTIFICATION_TYPE_MEMBER, DELIVERY_EVENT),
                    &mail(send, &source_arn, headers, None),
                    (DELIVERY_OBJECT, delivery),
                ),
            });
        }
    }
    publications
}

/// Carry out `publications`, each against the service that owns the resource it names, on the
/// runtime's own time.
///
/// The entry point a handler calls, with this service's store still held: an Amazon SES
/// notification is published ASYNCHRONOUSLY — the message is accepted and answered before any
/// event of it exists — so the publications are made on a task of their own rather than on the
/// request's own path, and no store lock is held across an in-process call into another service.
/// A publication that could not be carried out leaves a line for an operator and nothing else:
/// nothing a caller was told depends on it.
///
/// `region` is the Region the request was signed for, which is where the account's destinations
/// live; no text of a request chooses the endpoint a publish is made to.
///
/// What bounds the task: one request owes at most one event per destination of its configuration
/// set plus the identity's own notification, at most
/// [`MAX_IN_FLIGHT_PUBLICATION_TASKS`] tasks run at once, each publish is one await with no retry
/// loop behind it, and the whole publication is abandoned after [`PUBLICATION_DEADLINE`]
/// ([`super::background`]).
pub fn publish(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    publications: Vec<Publication>,
) {
    if publications.is_empty() {
        return;
    }
    // The callback is an owned handle into this same emulator, so the task that publishes the
    // documents outlives the request that produced them.
    let callback = ctx.callback().clone();
    let in_region = region.to_string();
    super::background::spawn(&PUBLICATIONS, PUBLICATION_DEADLINE, region, async move {
        carry_out(&callback, &in_region, &publications).await;
    });
}

/// How many publication tasks this process may have in flight at once.
///
/// An EMULATOR ceiling, not an AWS quota, for the reasons [`super::background`] gives: a caller
/// looping on sends must not be able to start publication tasks without end.
pub const MAX_IN_FLIGHT_PUBLICATION_TASKS: usize = 32;

/// How long one request's whole publication may take before it is abandoned.
///
/// An EMULATOR deadline as well: every publish behind it is in-process, with retries and the
/// SDK's own timeouts disabled, so this is what keeps a task waiting on a slow handler from
/// holding its permit for the life of the process.
pub const PUBLICATION_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(30);

/// The publications of this service as the ONE bounded background work of it knows them.
static PUBLICATIONS: super::background::Tasks = super::background::Tasks::new(
    "the Amazon SES notifications an accepted message owes",
    MAX_IN_FLIGHT_PUBLICATION_TASKS,
);

/// Carry out every publication of one request, in order.
///
/// The clients are this service's ONE construction of each hop
/// ([`super::receipt_destinations::sns_client`], [`::service_common::firehose_client`]), built
/// once for the whole publication rather than once per document, and handed the callback rather
/// than the operation context because the task outlives the request.
async fn carry_out(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    publications: &[Publication],
) {
    let topics = super::receipt_destinations::sns_client(callback, region);
    let streams = ::service_common::firehose_client::firehose_client(callback, region);
    for publication in publications {
        match publication {
            Publication::Topic { topic_arn, message } => {
                let published = topics
                    .publish()
                    .topic_arn(topic_arn)
                    .message(message)
                    .send()
                    .await;
                if let Err(failure) = published {
                    ::tracing::warn!(
                        topic_arn = ?topic_arn,
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                        "an Amazon SES notification could not be published to the topic it is \
                         bound to"
                    );
                }
            }
            Publication::Stream {
                delivery_stream,
                record,
            } => {
                let built = ::aws_sdk_firehose::types::Record::builder()
                    .data(::aws_smithy_types::Blob::new(record.as_bytes()))
                    .build();
                let put = match built {
                    Ok(built) => streams
                        .put_record()
                        .delivery_stream_name(delivery_stream)
                        .record(built)
                        .send()
                        .await
                        .err()
                        .map(|failure| {
                            ::aws_smithy_types::error::display::DisplayErrorContext(failure)
                                .to_string()
                        }),
                    Err(failure) => Some(failure.to_string()),
                };
                if let Some(detail) = put {
                    ::tracing::warn!(
                        delivery_stream = ?delivery_stream,
                        error = %detail,
                        "an Amazon SES event could not be put on the delivery stream of the \
                         configuration set's event destination"
                    );
                }
            }
        }
    }
}

/// The publications `document` owes to those of `destinations` that receive the event type
/// `event_type`: the ones that are on, and whose `MatchingEventTypes` names it.
///
/// A destination may name a resource of more than one service over its lifetime, so each resource
/// it names receives the document. The event type is compared without regard to case, because
/// nothing normalises the spelling a stored destination carries.
fn matching(
    destinations: &[crate::ops::types::EventDestination],
    event_type: &str,
    document: &str,
) -> Vec<Publication> {
    let mut publications = Vec::new();
    for destination in destinations {
        // "Set to true to enable publishing to this destination; set to false to prevent
        // publishing to this destination": a destination that is off receives nothing.
        if !destination.enabled
            || !destination
                .matching_event_types
                .iter()
                .any(|matched| matched.trim().eq_ignore_ascii_case(event_type))
        {
            continue;
        }
        if let Some(sns) = &destination.sns_destination {
            publications.push(Publication::Topic {
                topic_arn: sns.topic_arn.clone(),
                message: document.to_string(),
            });
        }
        if let Some(firehose) = &destination.kinesis_firehose_destination {
            // The stream NAME out of the ARN, which is what Amazon Data Firehose's own API
            // addresses a stream by — read the way the pre-flight that resolved this destination
            // reads it ([`super::event_destination_targets`]).
            let named = ::service_common::arn::resource_id_of_type(
                firehose.delivery_stream_arn.trim(),
                super::event_destination_targets::DELIVERY_STREAM_RESOURCE_TYPE,
            )
            .filter(|name| !name.is_empty());
            if let Some(delivery_stream) = named {
                publications.push(Publication::Stream {
                    delivery_stream: delivery_stream.to_string(),
                    record: document.to_string(),
                });
            }
        }
    }
    publications
}

/// One published document: the member naming WHAT it reports and the name it reports — the
/// `eventType` of an event destination's event, or the `notificationType` of an identity's
/// notification — the `mail` object of the message, and the one object the event itself carries.
fn document(kind: (&str, &str), mail: &Value, facts: (&str, Value)) -> String {
    let mut document = Map::new();
    document.insert(kind.0.to_string(), json!(kind.1));
    document.insert("mail".to_string(), mail.clone());
    document.insert(facts.0.to_string(), facts.1);
    Value::Object(document).to_string()
}

/// The `mail` object every document of one send carries: the message as this account accepted it.
///
/// `headers` says whether the message's own header block is reported, which is what an identity's
/// notification settings decide for a notification. `tags` are the message tags an EVENT reports,
/// which a notification does not carry.
fn mail(send: &AcceptedSend<'_>, source_arn: &str, headers: bool, tags: Option<Value>) -> Value {
    let mut mail = Map::new();
    mail.insert(
        "timestamp".to_string(),
        json!(super::receipt_event::stamp(send.accepted_at)),
    );
    mail.insert("source".to_string(), json!(send.source));
    mail.insert("sourceArn".to_string(), json!(source_arn));
    mail.insert(
        "sendingAccountId".to_string(),
        json!(::engine::EMULATOR_ACCOUNT_ID),
    );
    mail.insert("messageId".to_string(), json!(send.message_id));
    mail.insert("destination".to_string(), json!(send.destinations));
    if headers {
        let reported = super::receipt_event::reported_headers(send.raw);
        mail.insert("headersTruncated".to_string(), json!(reported.truncated));
        mail.insert(
            "headers".to_string(),
            json!(reported
                .headers
                .iter()
                .map(|(name, value)| json!({"name": name, "value": value}))
                .collect::<Vec<Value>>()),
        );
        mail.insert(
            "commonHeaders".to_string(),
            super::receipt_event::common_headers(&reported.headers),
        );
    }
    if let Some(tags) = tags {
        mail.insert("tags".to_string(), tags);
    }
    Value::Object(mail)
}

/// The `delivery` object: the message reaching the mail servers of the recipients it was accepted
/// for.
///
/// Every value is measured or read: the recipients are the ones the send was accepted for, the
/// processing time is the span between the two instants this service holds, and the reply and the
/// reporting mail server are this emulator's own, which answers for the mailboxes a send here
/// reaches.
fn delivery(
    send: &AcceptedSend<'_>,
    region: &str,
    delivered_at: ::std::time::SystemTime,
) -> Value {
    let held = delivered_at
        .duration_since(send.accepted_at)
        .unwrap_or_default()
        .as_millis();
    json!({
        "timestamp": super::receipt_event::stamp(delivered_at),
        "processingTimeMillis": u64::try_from(held).unwrap_or(u64::MAX),
        "recipients": send.destinations,
        "smtpResponse": DELIVERY_SMTP_RESPONSE,
        "reportingMTA": reporting_mta(region),
    })
}

/// The mail server a delivery is reported from: this emulator answers for every mailbox a send
/// here reaches, so the server is Amazon SES's own SMTP interface in the Region the send was made
/// in (`email-smtp.<region>.amazonaws.com`, the SMTP endpoint the Amazon SES Developer Guide
/// publishes for each Region).
fn reporting_mta(region: &str) -> String {
    format!("email-smtp.{region}.amazonaws.com")
}

/// The `tags` an event's `mail` object carries: the tags the send itself stamped the message with
/// ("a list of tags, in the form of name/value pairs, to apply to an email that you send using
/// SendEmail … so that you can publish email sending events"), plus the two Amazon SES stamps on
/// every send it can read off the send itself — the configuration set the message was sent
/// through, and the domain it was sent from.
///
/// Each value is a LIST, because one tag name may be applied more than once — which is what a send
/// that supplies a tag of a name Amazon SES also stamps does, and the document reports both.
fn tags(send: &AcceptedSend<'_>) -> Value {
    let mut applied: Vec<(&str, &str)> = Vec::new();
    if let Some(configuration_set) = send.configuration_set {
        applied.push((CONFIGURATION_SET_TAG, configuration_set));
    }
    applied.push((
        FROM_DOMAIN_TAG,
        super::identity_domain(super::addr_spec(send.source)),
    ));
    applied.extend(
        send.tags
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let mut tags: Map<String, Value> = Map::new();
    for (name, value) in applied {
        match tags.get_mut(name) {
            Some(Value::Array(values)) => values.push(json!(value)),
            _ => {
                tags.insert(name.to_string(), json!([value]));
            }
        }
    }
    Value::Object(tags)
}

#[cfg(test)]
mod tests {
    /// The two event types this publication is of are entries of the model's own value set, so a
    /// destination's stored `MatchingEventTypes` can name them: the set is
    /// `crate::ops::types::EVENT_TYPE_VALUES`, which the write path holds every stored entry to
    /// ([`crate::state::check_event_destination`]).
    #[test]
    fn the_published_event_types_are_the_models_own() {
        for event_type in [super::SEND_EVENT_TYPE, super::DELIVERY_EVENT_TYPE] {
            assert!(
                crate::ops::types::EVENT_TYPE_VALUES.contains(&event_type),
                "case {event_type:?}: expected an entry of the model's EventType value set, got \
                 {:?}",
                crate::ops::types::EVENT_TYPE_VALUES
            );
        }
    }
}
