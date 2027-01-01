// SPDX-License-Identifier: CC0-1.0

//! The voice-call EVENTS an accepted `SendVoiceMessage` publishes to its configuration set's
//! event destinations.
//!
//! `SendVoiceMessage` is asynchronous: the `MessageId` it answers says only that the call was
//! accepted, and what the call then DID is reported on the event destinations the named
//! configuration set holds — "an event destination is a location that you publish information
//! about your voice calls to", and "if the event destination is enabled, then Amazon Pinpoint
//! sends response data to the specified event destination"
//! (`smithy_query(query="shape",shape="EventDestinationDefinition",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`).
//! That publication is this module.
//!
//! It holds the three readings publication is:
//!
//! * WHICH events an accepted call produces ([`call_events`]): the call this emulator places
//!   is dialled, rings, is answered and runs to completion, so it reports those four
//!   `EventType` values ([`COMPLETED_CALL_EVENT_TYPES`]) in the order the call reaches them,
//!   the last one carrying the `isFinal` marker a consumer waits for.
//! * WHICH destinations report one ([`reports`]): a destination whose `Enabled` says so, whose
//!   `MatchingEventTypes` — "the types of events that are sent to the event destination" —
//!   name that event's type. This model's `EventType` enum declares the seven call events and
//!   nothing else (no `ALL`, no per-family value), so covering an event is naming it.
//! * WHAT is written ([`VoiceEvent::record`]): one JSON document per event, whose fixed parts
//!   are the record envelope (`eventType`, `eventVersion`, `eventTimestamp`, `isFinal`) and
//!   whose variable parts — the `MessageId` the send was answered with, the numbers the
//!   request named, the country the destination number belongs to and the account this
//!   emulator serves — come from that send and from this emulator's own state. EVERY number
//!   the request named is one of them: `SendVoiceMessage` binds three (`CallerId`,
//!   `DestinationPhoneNumber`, `OriginationPhoneNumber`), each a different fact about the call
//!   — who it reaches, where it goes out from and what the recipient sees — so each is written
//!   under its own member, and a member the send has no value for is left out rather than
//!   written as null. The publication is the only place a send's values are observable at all:
//!   the operation answers nothing but a `MessageId`.
//!
//! ## Where a record goes, and how it gets there
//!
//! One hand-over per destination KIND the stored destination names, each through the one
//! construction of that client this workspace holds: an Amazon SNS topic is published to
//! ([`::service_common::sns_client`]), an Amazon Data Firehose delivery stream is handed one
//! data record per event, and a CloudWatch Logs log group takes the records as log events
//! through CloudWatch Logs' own ingest path
//! ([`::service_common::cloudwatch_logs::delivered_into_held_group`]), so a published event
//! and what `FilterLogEvents` reports cannot disagree. The group, the stream and the topic are
//! the ACCOUNT's, named by the ARN the destination carries, so none of them is created here.
//!
//! WHICH MEMBER NAMES THE TARGET: a stored destination is read VALUE-FIRST — the target is
//! whichever of that destination's ARN-bearing members carries an ARN of the resource that kind
//! publishes into ([`delivery_stream_named`], [`log_group_named`]), not the member whose NAME
//! sounds like it. That is the rule this crate already states where it reads the same members as
//! a passed role (`ops::types::authorization`): a member name is no evidence of what its value
//! is, and this model's own documentation of `KinesisFirehoseDestination` crosses its two
//! members over. So the same value cannot be a stored destination under one member and nothing
//! at all under the other. `SnsDestination` declares a single ARN-bearing member, so for a topic
//! there is nothing to tell apart and the value that member carries is the topic
//! ([`topic_named`]).
//!
//! WHAT A DESTINATION CAN ADDRESS: every hop is the AWS SDK driven over this emulator's own
//! in-process transport, through the operation callback
//! ([`::smithy_server_runtime::OperationContext::callback`]) — no socket is opened, no name is
//! resolved and nothing outside this process is reachable from it. The ARN a caller stored
//! therefore selects a resource OF THIS EMULATOR and can never be an address: each client's
//! endpoint is built from the Region alone, and WHICHEVER value that Region comes from — the
//! destination ARN's own Region field or the Region the send was signed for — is read as a
//! `[a-z0-9-]` LABEL before it gets there ([`endpoint_region`]), so nothing in it can
//! re-point or truncate an authority.
//!
//! Delivery is BEST EFFORT, as every publication to a customer-owned destination is: a topic,
//! stream or group the account does not hold takes nothing and is traced, and never fails the
//! send the caller has already been answered for.
//!
//! ## What this module covers of the published set, and what it does not
//!
//! The four events of a call that completes. The other three `EventType` values — `BUSY`,
//! `FAILED` and `NO_ANSWER` — are the outcomes of a call that reached no answer, which this
//! emulator never places: a destination watching only those takes nothing rather than being
//! reported an outcome nothing produced. Each belongs here, as the event a send that ends that
//! way reports, in the change that models such a call.

use std::time::SystemTime;

use super::{
    CloudWatchLogsDest, EventDestinationRecord, KinesisFirehoseDest, SentVoiceMessage, SnsDest,
};

/// The version of the event-record layout a published record names, as AWS's own SMS and voice
/// event records carry it.
const EVENT_VERSION: &str = "1.0";

/// The `EventType` values a call that was placed, rang, was answered and ran to completion
/// reports, in the order the call reaches them.
///
/// Source: this model's own `EventType` enum
/// (`smithy_query(query="shape",shape="EventType",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`),
/// of whose seven values these four are the progress of a call that ends in an answer; the
/// remaining three (`BUSY`, `FAILED`, `NO_ANSWER`) are the outcomes of one that does not.
/// The LAST value is the call's outcome, which is what carries the `isFinal` marker.
pub const COMPLETED_CALL_EVENT_TYPES: &[&str] =
    &["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"];

/// One voice-call event, as a destination records it.
///
/// Every variable member is read from the send that produced it and from this emulator's own
/// state; the envelope members are the record layout's own.
#[derive(Debug, Clone)]
pub struct VoiceEvent {
    /// The `EventType` this event is reported under.
    pub event_type: &'static str,
    /// Whether this is the LAST event of the call: a consumer waits for this marker to learn
    /// the call's outcome.
    pub is_final: bool,
    /// The `MessageId` the send was answered with, which is what correlates an event with the
    /// call a client placed.
    pub message_id: String,
    /// The `DestinationPhoneNumber` the send named.
    pub destination_phone_number: String,
    /// The `OriginationPhoneNumber` the send named, where it named one.
    pub origination_phone_number: Option<String>,
    /// The `CallerId` the send named, where it named one.
    ///
    /// It is a number of the send in its own right, not a restatement of
    /// [`Self::origination_phone_number`]: the model documents `CallerId` as "the phone number
    /// that appears on recipients' devices when they receive the message" and
    /// `OriginationPhoneNumber` as the number the service places the call from, which "isn't
    /// necessarily the phone number that appears on recipients' devices … because you can
    /// specify a CallerId parameter in the request"
    /// (`smithy_query(query="doc",shape="SendVoiceMessageRequest",member="CallerId",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`).
    /// So a record that published only the origination number would report the number the
    /// recipient did NOT see and drop the one it did.
    pub caller_id: Option<String>,
    /// The ISO 3166-1 alpha-2 code of the country the destination number belongs to, where its
    /// digits name one ([`iso_country_code`]).
    pub iso_country_code: Option<&'static str>,
    /// The account this emulator serves, which is the account the call was placed by.
    pub aws_account_id: String,
    /// When the event happened.
    pub at: SystemTime,
}

impl VoiceEvent {
    /// This event as the JSON document one record carries.
    ///
    /// A member whose value the send does not have is left OUT of the document rather than
    /// written as null: a reader selects on a member's value (`FilterLogEvents` with
    /// `{ $.messageId = "…" }`, an Amazon SNS subscription filter policy), so a member that is
    /// not there is one the record does not claim.
    ///
    /// WHEN the event happened is written in epoch MILLISECONDS, and that reading of an instant
    /// is the one this workspace states once
    /// ([`::service_common::cloudwatch_logs::epoch_millis`]) rather than a second one here — the
    /// same reading the log event this very record is ingested as carries
    /// ([`::service_common::cloudwatch_logs::delivered_into_held_group`]), so the two halves of
    /// one publication cannot stamp it differently.
    #[must_use]
    pub fn record(&self) -> String {
        let mut document = ::serde_json::Map::new();
        document.insert("eventType".to_string(), self.event_type.into());
        document.insert("eventVersion".to_string(), EVENT_VERSION.into());
        document.insert(
            "eventTimestamp".to_string(),
            ::service_common::cloudwatch_logs::epoch_millis(self.at).into(),
        );
        document.insert("isFinal".to_string(), self.is_final.into());
        document.insert("messageId".to_string(), self.message_id.clone().into());
        document.insert(
            "destinationPhoneNumber".to_string(),
            self.destination_phone_number.clone().into(),
        );
        if let Some(origination_phone_number) = self.origination_phone_number.clone() {
            document.insert(
                "originationPhoneNumber".to_string(),
                origination_phone_number.into(),
            );
        }
        // The third number of the send, under the record layout's own spelling of the member
        // the request binds it as — the same lowerCamelCase of the request member's name the
        // two numbers above are written under.
        if let Some(caller_id) = self.caller_id.clone() {
            document.insert("callerId".to_string(), caller_id.into());
        }
        if let Some(iso_country_code) = self.iso_country_code {
            document.insert("isoCountryCode".to_string(), iso_country_code.into());
        }
        document.insert(
            "awsAccountId".to_string(),
            self.aws_account_id.clone().into(),
        );
        ::serde_json::Value::Object(document).to_string()
    }
}

/// The ISO 3166-1 alpha-2 code of the country `phone_number` belongs to, or `None` when its
/// digits name no country at all.
///
/// A call event reports the country of the number the call was placed TO, which is the country
/// whose numbering plan that number is in. That is the number's own leading digits read against
/// the published E.164 country-code assignments ([`::service_common::e164_numbering_plan`]), so
/// every number resolves the same way rather than only the ones a table here happened to name,
/// and this service and every other one that reads a country off a number cannot disagree.
///
/// `DestinationPhoneNumber` targets `NonEmptyString`, whose form admits a value whose content is
/// surrounded by whitespace (`ops::types::member_form::is_non_empty_string`) and which is stored
/// exactly as sent — so what is read here is the NUMBER that value names, its surrounding
/// whitespace not being part of it, and two sends naming one E.164 number report one country
/// however either wrote it.
#[must_use]
pub fn iso_country_code(phone_number: &str) -> Option<&'static str> {
    ::service_common::e164_numbering_plan::iso_country_code(phone_number)
}

/// Every event the accepted call `message` produces, in the order the call reaches them.
///
/// The call this emulator places is dialled, rings, is answered and runs to completion
/// ([`COMPLETED_CALL_EVENT_TYPES`]), and the last of those events carries the `isFinal` marker
/// because no further event follows it. Each one reports the send itself: no send is accepted
/// without a `DestinationPhoneNumber` (`ops::send_voice_message` refuses one that binds no
/// usable value), so a record always names the number the call went to.
#[must_use]
pub fn call_events(message: &SentVoiceMessage) -> Vec<VoiceEvent> {
    let destination = message
        .destination_phone_number
        .clone()
        .unwrap_or_default();
    let iso_country_code = iso_country_code(&destination);
    let outcome = COMPLETED_CALL_EVENT_TYPES.len().saturating_sub(1);
    COMPLETED_CALL_EVENT_TYPES
        .iter()
        .enumerate()
        .map(|(position, event_type)| VoiceEvent {
            event_type,
            is_final: position == outcome,
            message_id: message.message_id.clone(),
            destination_phone_number: destination.clone(),
            origination_phone_number: message.origination_phone_number.clone(),
            caller_id: message.caller_id.clone(),
            iso_country_code,
            aws_account_id: ::engine::emulator_account_id().to_string(),
            at: message.sent_at,
        })
        .collect()
}

/// Whether `matching_event_types` — one destination's `MatchingEventTypes`, "the types of
/// events that are sent to the event destination" — covers `event_type`.
///
/// This model's `EventType` enum declares the seven call events and nothing else: there is no
/// `ALL` value and no per-family value, so a destination covers exactly the types it names, and
/// one naming none covers nothing.
#[must_use]
pub fn covers(matching_event_types: &[String], event_type: &str) -> bool {
    matching_event_types
        .iter()
        .any(|matching| matching == event_type)
}

/// Whether `destination` reports the event of type `event_type`.
///
/// Both halves of the stored definition decide it: `Enabled`, because response data is sent to
/// the destination only "if the event destination is enabled" — so a destination that never
/// said it is enabled is not one, which is what an absent member leaves — and
/// `MatchingEventTypes` ([`covers`]).
#[must_use]
pub fn reports(destination: &EventDestinationRecord, event_type: &str) -> bool {
    destination.enabled == Some(true)
        && covers(
            destination.matching_event_types.as_deref().unwrap_or(&[]),
            event_type,
        )
}

/// The log stream one destination's records go in: the destination that wrote them, within the
/// configuration set that holds it, within the REGION that set belongs to.
///
/// All THREE name the destination, because that is what identifies one here: this store
/// partitions configuration sets per region and a `ConfigurationSetName` is the identity of a
/// set only together with a region ([`crate::state`]), so two regions can each hold a set of
/// one name, each holding an event destination of one name, and those are two DIFFERENT
/// destinations. A stream named for the set and the destination alone would be the same stream
/// for both of them, so two such destinations pointed at ONE log group would run their records
/// together — and a record names neither its set nor its region, so no consumer could tell
/// them apart again.
///
/// None of the parts before the last can carry the `/` this joins with: the region is read as a
/// `[a-z0-9-]` LABEL first ([`stream_region`]) and a `ConfigurationSetName` is word characters
/// with delimiters (`ops::types::member_form::is_word_characters_with_delimiters`), so the
/// parts cannot run together and two destinations pointed at ONE log group keep their records
/// apart.
///
/// EVERY part is written as a value CloudWatch Logs can hold a stream under, because none of
/// the names this store keeps is bounded to one: the name travels as a `LogStreamName`, which
/// that service bounds at `^[^:*]*$` and at
/// [`::service_common::cloudwatch_logs::MAX_LOG_STREAM_NAME_CHARS`] characters, while an
/// `EventDestinationName` is any `NonEmptyString` (`ops::types::member_form`), stored exactly
/// as sent, and neither name shape carries a `@length`. A destination named with the colon
/// CloudWatch Logs addresses with or the wildcard it matches with — or named at length — would
/// otherwise compose a name no stream can have, and since the stream is created on the way in
/// ([`::service_common::cloudwatch_logs::delivered_into_held_group`]), EVERY record of that one
/// destination would be lost while the send is answered and the destination still reads back as
/// enabled. So each part is written through [`stream_name_text`], which keeps the excluded
/// characters out without running two destinations together, and the composed name is held to
/// the length bound ([`held_to_stream_name_length`]).
#[must_use]
pub fn log_stream(
    region: &str,
    configuration_set_name: &str,
    event_destination_name: &str,
) -> String {
    held_to_stream_name_length(format!(
        "{}/{}/{}",
        stream_region(region),
        stream_name_text(configuration_set_name),
        stream_name_text(event_destination_name)
    ))
}

/// The characters a part of a stream name is percent-encoded over: the colon CloudWatch Logs
/// addresses a stream with and the wildcard it matches one with, which its `LogStreamName`
/// pattern (`^[^:*]*$`) excludes, together with the `%` the encoding writes them WITH — that one
/// has to be encoded too, or the writing would not be one-to-one. The ASCII control characters
/// are encoded with them, since a name carrying one spells no name either.
const EXCLUDED_FROM_A_STREAM_NAME: &::percent_encoding::AsciiSet =
    &::percent_encoding::CONTROLS.add(b':').add(b'*').add(b'%');

/// `value` written as the part of a stream name it is: RFC 3986 percent-encoding over
/// [`EXCLUDED_FROM_A_STREAM_NAME`], the characters a `LogStreamName` has no room for, computed
/// by the one encoder this workspace writes such a form with.
///
/// Encoding the `%` too is what keeps this ONE-TO-ONE, which is what a stream name is for here:
/// a destination named `to%3Aevents` and one named `to:events` are two destinations, so their
/// records stay in two streams. A name written with spaces, dots, underscores or slashes reaches
/// the stream name with every one of them; a character outside ASCII reaches it as the bytes it
/// encodes to, which this encoder writes in the same form.
fn stream_name_text(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, EXCLUDED_FROM_A_STREAM_NAME).to_string()
}

/// `name` held to the number of characters CloudWatch Logs has room for in a stream name,
/// through the one helper this workspace states that rule in
/// ([`::service_common::cloudwatch_logs::log_stream_name_within_length`]).
///
/// Neither name a stream is composed from is length-bounded by its own shape, so the composed
/// name can pass that ceiling — a name CloudWatch Logs holds no stream under, which loses that
/// destination's records exactly as an excluded character does.
fn held_to_stream_name_length(name: String) -> String {
    ::service_common::cloudwatch_logs::log_stream_name_within_length(name)
}

/// The Region the send was signed for read as a `[a-z0-9-]` LABEL, and [`DEFAULT_REGION`] where
/// that value is no label at all: the ONE reading of that value this module holds.
///
/// Both readings of a signing Region are this one. [`endpoint_region`] calls it for the Region a
/// publication is ADDRESSED in where the destination's ARN names none, and [`log_stream`] calls
/// it for the Region a record's stream name REPORTS the publication was made in, so a stream
/// names the Region its publication was actually addressed in rather than a second, differently
/// written value: a region the label grammar does not admit names no Region any endpoint has, so
/// the publication is made in this service's own [`DEFAULT_REGION`] and the stream says so.
/// Stating the fallback once is what keeps the two from drifting apart.
///
/// The value needs reading at all because this service's store keeps the signing Region exactly
/// as signed ([`crate::state::request_region`]), while it reaches both an endpoint URL's
/// AUTHORITY and a stream name, a `LogStreamName`, which CloudWatch Logs bounds at `^[^:*]*$`.
///
/// [`DEFAULT_REGION`]: crate::state::DEFAULT_REGION
fn stream_region(signed_for: &str) -> &str {
    ::service_common::arn::region_label(signed_for).unwrap_or(super::DEFAULT_REGION)
}

/// The service namespace an Amazon SNS topic ARN carries, which is also the host its in-process
/// endpoint is addressed by.
pub const SNS_VENDOR: &str = "sns";

/// The service namespace an Amazon Data Firehose ARN carries.
pub const FIREHOSE_VENDOR: &str = "firehose";

/// The resource type a delivery stream's ARN names
/// (`arn:<partition>:firehose:<region>:<account>:deliverystream/<name>`).
const DELIVERY_STREAM_RESOURCE_TYPE: &str = "deliverystream";

/// The service namespace a CloudWatch Logs log group ARN carries.
pub const LOGS_VENDOR: &str = "logs";

/// The Amazon SNS topic an event destination publishes its records to, or `None` when its one
/// member names nothing.
///
/// The same value-first reading as [`delivery_stream_named`] and [`log_group_named`] reduced to
/// what `SnsDestination` declares: a SINGLE ARN-bearing member, so there is no second value a
/// topic could have been filed under and no member name to be misled by.
#[must_use]
pub fn topic_named(sns: &SnsDest) -> Option<&str> {
    [sns.topic_arn.as_deref()].into_iter().find_map(named)
}

/// The delivery stream an Amazon Data Firehose event destination hands its records to: the ARN
/// of whichever of that destination's members carries one, together with the stream's own NAME
/// — or `None` when no member of it names a delivery stream at all.
///
/// WHICH VALUE decides, not which member carries it, exactly as this crate reads the same pair
/// of members when it decides a passed role (`ops::types::authorization::pass_role_denial`):
/// the question is which delivery stream the stored destination names, so EVERY ARN-bearing
/// member of the destination is read through the one value predicate — an ARN whose resource is
/// a [`DELIVERY_STREAM_RESOURCE_TYPE`] carrying a name. Keying the reading to member names would
/// make the same value a destination records reach under one member and nothing at all under the
/// other, which it is not: this model's own member documentation crosses the two over
/// (`smithy_query(query="shape",shape="KinesisFirehoseDestination",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`
/// documents `DeliveryStreamArn` as "the ARN of an IAM role" and `IamRoleArn` as "the Amazon
/// Kinesis Data Firehose destination that you want to use in the event destination"), so no
/// member name is evidence of what its value is.
///
/// The members are read in the order the model declares them — the order the pass-role scan
/// reads them in too — so a destination whose members both name a delivery stream names the
/// same one on every publication.
#[must_use]
pub fn delivery_stream_named(firehose: &KinesisFirehoseDest) -> Option<(&str, &str)> {
    [
        firehose.delivery_stream_arn.as_deref(),
        firehose.iam_role_arn.as_deref(),
    ]
    .into_iter()
    .filter_map(named)
    .find_map(|arn| {
        ::service_common::arn::resource_id_of_type(arn, DELIVERY_STREAM_RESOURCE_TYPE)
            .filter(|stream| !stream.is_empty())
            .map(|stream| (arn, stream))
    })
}

/// The CloudWatch Logs log group an event destination writes its records into: the ARN of
/// whichever of that destination's members carries one, together with the group's own NAME — or
/// `None` when no member of it names a log group at all.
///
/// The same value-first reading as [`delivery_stream_named`], for the same reason, with the
/// value predicate of a log group's ARN
/// ([`::service_common::cloudwatch_logs::log_group_of_arn`], which reads both forms of it).
#[must_use]
pub fn log_group_named(logs: &CloudWatchLogsDest) -> Option<(&str, &str)> {
    [logs.iam_role_arn.as_deref(), logs.log_group_arn.as_deref()]
        .into_iter()
        .filter_map(named)
        .find_map(|arn| {
            ::service_common::cloudwatch_logs::log_group_of_arn(arn).map(|group| (arn, group))
        })
}

/// The Region the client reaching the target `arn` names is addressed in: the Region that ARN
/// carries, the Region the send was signed for where the ARN names none, and [`DEFAULT_REGION`]
/// where neither is a Region label.
///
/// The one reading of that Region for all three destination kinds, because a Region ends up in
/// the endpoint URL's AUTHORITY of every client below — the one place a Region is not just
/// data, since a value carrying `/`, `@`, `:`, `?` or `#` would re-point or truncate that
/// authority. BOTH candidates are therefore held to the same `[a-z0-9-]` label grammar, the one
/// this workspace states once in [`::service_common::arn::region_label`]: the ARN's own field
/// through [`::service_common::arn::region_of`], and the signing Region through [`stream_region`]
/// — the one reading of that value this module holds, so the Region a publication is addressed
/// in and the Region its records' stream name reports cannot be two different readings. The
/// signing Region is read out of the SigV4 credential scope, whose parser admits any non-empty
/// field, so this service's store uses it exactly as signed
/// ([`crate::state::request_region`]) and nothing puts it in an authority unread. A value
/// outside the grammar names no Region any endpoint has, so the publication is addressed in
/// this service's own [`DEFAULT_REGION`] rather than at a host the request's text chose.
///
/// [`DEFAULT_REGION`]: crate::state::DEFAULT_REGION
#[must_use]
pub fn endpoint_region<'value>(
    arn: &'value str,
    vendor: &str,
    signed_for: &'value str,
) -> &'value str {
    ::service_common::arn::region_of(arn, vendor).unwrap_or_else(|| stream_region(signed_for))
}

/// Publish `events` to every event destination of `destinations` that reports them.
///
/// `region` is the Region the send was signed for, which is where a destination whose ARN names
/// none is reached — as a Region LABEL, which is what [`endpoint_region`] holds every value
/// reaching a client's endpoint to — and which `destinations` BELONG to, since the
/// configuration set holding them is the one that region's partition holds under
/// `configuration_set_name`: so it is part of the identity a record's stream names
/// ([`log_stream`]). Each destination takes the records of exactly the events it
/// reports ([`reports`]), in the order the call reached them, once per destination kind it names.
///
/// The fan-out one send can cause is bounded by the store it reads: a configuration set holds at
/// most `ops::create_configuration_set_event_destination`'s
/// `MAX_EVENT_DESTINATIONS_PER_CONFIGURATION_SET` destinations, and a call produces the
/// [`COMPLETED_CALL_EVENT_TYPES`] events, so no request can make this loop grow without limit.
///
/// Call it with NO state guard held: it awaits every hand-over.
pub async fn publish(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration_set_name: &str,
    destinations: &[EventDestinationRecord],
    events: &[VoiceEvent],
) {
    for destination in destinations {
        let records: Vec<String> = events
            .iter()
            .filter(|event| reports(destination, event.event_type))
            .map(VoiceEvent::record)
            .collect();
        if records.is_empty() {
            continue;
        }
        if let Some(sns) = destination.sns.as_ref() {
            published_to_topic(ctx, region, destination, sns, &records).await;
        }
        if let Some(firehose) = destination.kinesis_firehose.as_ref() {
            published_to_stream(ctx, region, destination, firehose, &records).await;
        }
        if let Some(logs) = destination.cloud_watch_logs.as_ref() {
            published_to_log_group(ctx, region, configuration_set_name, destination, logs, &records)
                .await;
        }
    }
}

/// Publish each record to the Amazon SNS topic `sns` names ([`topic_named`]), one notification
/// per event.
async fn published_to_topic(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &EventDestinationRecord,
    sns: &SnsDest,
    records: &[String],
) {
    let Some(topic_arn) = topic_named(sns) else {
        ::tracing::warn!(
            event_destination = ?destination.name,
            "no member of the Amazon SNS destination of an event destination names a topic"
        );
        return;
    };
    let topic_region = endpoint_region(topic_arn, SNS_VENDOR, region);
    let client = ::service_common::sns_client::sns_client(ctx.callback(), topic_region);
    for record in records {
        if let Err(error) = client
            .publish()
            .topic_arn(topic_arn)
            .message(record)
            .send()
            .await
        {
            ::tracing::warn!(
                event_destination = ?destination.name,
                topic = ?topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the Amazon SNS topic an event destination names did not take a voice event"
            );
        }
    }
}

/// Hand the records to the Amazon Data Firehose delivery stream `firehose` names, one data
/// record each.
///
/// Each record is the document followed by a newline, so what the stream delivers is
/// newline-delimited JSON a consumer reads line by line.
async fn published_to_stream(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &EventDestinationRecord,
    firehose: &KinesisFirehoseDest,
    records: &[String],
) {
    let Some((stream_arn, stream)) = delivery_stream_named(firehose) else {
        ::tracing::warn!(
            event_destination = ?destination.name,
            "no member of the Amazon Data Firehose destination of an event destination names a \
             delivery stream"
        );
        return;
    };
    let batch: Vec<::aws_sdk_firehose::types::Record> = records
        .iter()
        .filter_map(|record| {
            ::aws_sdk_firehose::types::Record::builder()
                .data(::aws_smithy_types::Blob::new(format!("{record}\n")))
                .build()
                .ok()
        })
        .collect();
    if batch.is_empty() {
        return;
    }
    let stream_region = endpoint_region(stream_arn, FIREHOSE_VENDOR, region);
    if let Err(error) = ::service_common::firehose_client::firehose_client(
        ctx.callback(),
        stream_region,
    )
    .put_record_batch()
    .delivery_stream_name(stream)
    .set_records(Some(batch))
    .send()
    .await
    {
        ::tracing::warn!(
            event_destination = ?destination.name,
            delivery_stream = ?stream,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the delivery stream an event destination names did not take the voice events"
        );
    }
}

/// Write the records into the CloudWatch Logs log group `logs` names, one log event each.
///
/// The group is the ACCOUNT's — a `CloudWatchLogsDestination` names a group of the caller's —
/// so the records go into the group CloudWatch Logs already holds and none is created; the
/// STREAM inside it is this publication's own ([`log_stream`]), named for the destination that
/// wrote the records, which is the set and the REGION it belongs to as much as its own name.
async fn published_to_log_group(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration_set_name: &str,
    destination: &EventDestinationRecord,
    logs: &CloudWatchLogsDest,
    records: &[String],
) {
    let Some((log_group_arn, log_group)) = log_group_named(logs) else {
        ::tracing::warn!(
            event_destination = ?destination.name,
            "no member of the CloudWatch Logs destination of an event destination names a log \
             group"
        );
        return;
    };
    let log_region = endpoint_region(log_group_arn, LOGS_VENDOR, region);
    let stream = log_stream(region, configuration_set_name, &destination.name);
    let written = ::service_common::cloudwatch_logs::delivered_into_held_group(
        ctx,
        log_region,
        log_group,
        &stream,
        records,
    )
    .await;
    if !written {
        ::tracing::warn!(
            event_destination = ?destination.name,
            log_group = ?log_group,
            "the log group an event destination names did not take the voice events"
        );
    }
}

/// The value a destination member names, or `None` when it names nothing: every member of the
/// three destination shapes is optional, and a blank value names no resource either.
///
/// WHAT COUNTS AS BLANK is not decided here: a value carries no content when it is empty or
/// whitespace alone, and this crate writes that question down once
/// ([`crate::ops::types::member_form::is_non_empty_string`]), which is what this asks of a
/// STORED value.
///
/// IT IS THE WHOLE DECISION ABOUT THE VALUE'S FORM, not a second reading of one the request
/// already failed. All five
/// ARN-bearing members of the three destination shapes target `String`
/// (`smithy_query(query="shape",shape="SnsDestination,CloudWatchLogsDestination,KinesisFirehoseDestination,String",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`,
/// which reports that shape as a plain `string` carrying no constraint trait),
/// a shape that states no FORM at all, so no blankness, length or pattern predicate is applied
/// to a value bound to one of them on the way in:
/// `CreateConfigurationSetEventDestination` stores the three nested destinations as sent,
/// `UpdateConfigurationSetEventDestination` merges them the same way, and
/// `GetConfigurationSetEventDestinations` reports the value back verbatim — a blank one
/// included. The one value decision those two handlers do make is about WHOSE role a value
/// names rather than what form it takes
/// ([`crate::ops::types::authorization::pass_role_denial`] refuses a definition handing this
/// service a role of another account, whichever of the five members carries it, and stores
/// nothing). So dropping this filter would not be dropping a check the way in already made: it
/// would let a blank member be handed on as the topic, stream or log group a publication writes
/// its records to.
fn named(value: Option<&str>) -> Option<&str> {
    value.filter(|candidate| crate::ops::types::member_form::is_non_empty_string(candidate))
}
