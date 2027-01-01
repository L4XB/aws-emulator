// SPDX-License-Identifier: CC0-1.0

//! The `ManagedNotificationChildEvent`s this store holds, and how one is reported.
//!
//! A managed notification child event is NOT created by a request: AWS User Notifications
//! stores one when a service AWS manages notifications for publishes an event that is
//! aggregated under a `ManagedNotificationEvent` of a published
//! `ManagedNotificationConfiguration`. No operation of this model creates, updates or
//! deletes one — the surface holds only `GetManagedNotificationChildEvent` and
//! `ListManagedNotificationChildEvents`, both reads — so the records here are written
//! through the store's own delivery path
//! ([`ComAmazonawsNotificationsNotificationsState::record_managed_notification_child_event`])
//! the way a delivered `NotificationEvent` is, and the reporting operations read them back.
//!
//! The arn of a child event nests under the arn of the event that aggregates it, which
//! nests under the published configuration's:
//! `managed-notification-configuration/category/<category>/sub-category/<subCategory>`
//! `/event/<id>/child-event/<id>`, each id `[a-z0-9]{27}`
//! (`smithy_query(query="shape",shape="ManagedNotificationChildEventArn,
//! ManagedNotificationEventArn,ManagedNotificationConfigurationOsArn")`). So a delivery
//! names the aggregating event it belongs to, the configuration is read off that arn, and a
//! delivery naming no configuration this store publishes stores nothing: a managed child
//! event exists because a published configuration's event aggregated it.

use std::collections::HashMap;

use super::ComAmazonawsNotificationsNotificationsState;
use crate::ops::types::{
    AggregationDetail, ManagedNotificationChildEvent, MessageComponents, TextPartValue,
};

/// The `/event/` segment a `ManagedNotificationEventArn` carries between its
/// configuration's resource path and the event's own id.
const EVENT_SEGMENT: &str = "/event/";

/// The `/child-event/` segment a `ManagedNotificationChildEventArn` appends to the arn of
/// the event that aggregates it.
const CHILD_EVENT_SEGMENT: &str = "/child-event/";

/// `LOCALIZED_TEXT`, the `TextPartType` of a text part whose text is held per locale in
/// `textByLocale` rather than in one rendering — one of the four values `TextPartType`
/// declares (`crate::ops::types::TEXT_PART_TYPE_VALUES`).
pub const TEXT_PART_TYPE_LOCALIZED_TEXT: &str = "LOCALIZED_TEXT";

/// The locale a retrieved managed notification event is rendered in when the request names
/// none: "The default locale is English en_US"
/// (`smithy_query(query="doc",shape="GetManagedNotificationChildEventRequest",
/// member="locale")`). One of the values `LocaleCode` declares
/// (`crate::ops::types::LOCALE_CODE_VALUES`).
pub const DEFAULT_LOCALE: &str = "en_US";

/// What one delivery states about the managed notification child event it stores.
///
/// The argument of
/// [`ComAmazonawsNotificationsNotificationsState::record_managed_notification_child_event`],
/// so one delivery path states every field of a stored child event in one place — see the
/// module docs for why no request carries this.
#[derive(Debug, Clone)]
pub struct ManagedNotificationChildEventDelivery {
    /// `aggregateManagedNotificationEventArn`, the `ManagedNotificationEvent` this event is
    /// aggregated under. The child's own arn nests under it, and the published
    /// configuration it names must be one this store holds.
    pub aggregate_managed_notification_event_arn: String,
    /// `creationTime`, the instant the child event was delivered.
    pub creation_time: ::aws_smithy_types::DateTime,
    /// `notificationType`, one of `NotificationType`'s values
    /// (`crate::ops::types::NOTIFICATION_TYPE_VALUES`).
    pub notification_type: String,
    /// `eventStatus`, one of `EventStatus`'s values
    /// (`crate::ops::types::EVENT_STATUS_VALUES`); absent for an event that states none.
    pub event_status: Option<String>,
    /// `messageComponents`, whose members REFERENCE text parts by the key they are held
    /// under in [`text_parts`](Self::text_parts) rather than carrying text themselves.
    pub message_components: MessageComponents,
    /// `textParts`, the text of the event keyed by the references its message components
    /// name — the half a locale selects a rendering out of.
    pub text_parts: HashMap<String, TextPartValue>,
    /// `sourceEventDetailUrl`, where the source event is described.
    pub source_event_detail_url: Option<String>,
    /// `sourceEventDetailUrlDisplayText`, the text that url is shown as.
    pub source_event_detail_url_display_text: Option<String>,
    /// `startTime`, when the condition the event is about began.
    pub start_time: Option<::aws_smithy_types::DateTime>,
    /// `endTime`, when it ended.
    pub end_time: Option<::aws_smithy_types::DateTime>,
    /// `organizationalUnitId`, the organizational unit the event belongs to, absent for an
    /// account-level event.
    pub organizational_unit_id: Option<String>,
    /// `aggregationDetail`, the dimensions the aggregating event rolled this one up by.
    pub aggregation_detail: Option<AggregationDetail>,
}

/// One persisted `ManagedNotificationChildEvent`.
///
/// Written by delivery and only ever READ by the managed event reporters:
/// `GetManagedNotificationChildEvent` answers one of these as its
/// `content`/`arn`/`creationTime`/`managedNotificationConfigurationArn`. Nothing in this
/// service's modelled surface creates, mutates or deletes one, so no handler writes it.
#[derive(Debug, Clone)]
pub struct ManagedNotificationChildEventRecord {
    /// The minted arn — the single key for lookup.
    pub arn: String,
    /// `managedNotificationConfigurationArn`, the published configuration the aggregating
    /// event belongs to. Read off that event's arn when the record was stored, so the two
    /// cannot disagree.
    pub managed_notification_configuration_arn: String,
    /// `content.aggregateManagedNotificationEventArn`, the event that aggregates this one.
    pub aggregate_managed_notification_event_arn: String,
    /// `creationTime`, set once when the event was recorded and never rewritten.
    pub creation_time: ::aws_smithy_types::DateTime,
    /// `content.id`, the `child-event/` id segment of [`arn`](Self::arn) — the same 27
    /// characters, since `NotificationEventId` declares the same form the arn's id segment
    /// does.
    pub id: String,
    /// `content.schemaVersion` ([`super::NOTIFICATION_EVENT_SCHEMA_VERSION`]).
    pub schema_version: String,
    /// `content.notificationType`.
    pub notification_type: String,
    /// `content.eventStatus`.
    pub event_status: Option<String>,
    /// `content.messageComponents`.
    pub message_components: MessageComponents,
    /// `content.textParts`, as delivered — every locale the event holds text in.
    pub text_parts: HashMap<String, TextPartValue>,
    /// `content.sourceEventDetailUrl`.
    pub source_event_detail_url: Option<String>,
    /// `content.sourceEventDetailUrlDisplayText`.
    pub source_event_detail_url_display_text: Option<String>,
    /// `content.startTime`.
    pub start_time: Option<::aws_smithy_types::DateTime>,
    /// `content.endTime`.
    pub end_time: Option<::aws_smithy_types::DateTime>,
    /// `content.organizationalUnitId`.
    pub organizational_unit_id: Option<String>,
    /// `content.aggregationDetail`.
    pub aggregation_detail: Option<AggregationDetail>,
    /// Delivery order within this store, counting from 1 — the order
    /// `ListManagedNotificationChildEvents` reverses into "reverse chronological order
    /// (newest first)" and pages through.
    pub sequence: u64,
}

impl ManagedNotificationChildEventRecord {
    /// This record as the `ManagedNotificationChildEvent` a read answers, rendered in
    /// `locale`.
    ///
    /// `locale` is "the locale code of the language used for the retrieved
    /// ManagedNotificationChildEvent", so it selects WHICH rendering of the event's
    /// localized text parts is reported rather than which event is reported: a part held
    /// per locale reports the text of the requested locale in `displayText`, falling back
    /// to the default locale the model documents ([`DEFAULT_LOCALE`]) for a locale that
    /// part holds no text in. A part of any other `TextPartType` carries one rendering, so
    /// it is reported as delivered.
    pub fn content(&self, locale: Option<&str>) -> ManagedNotificationChildEvent {
        let locale = locale.unwrap_or(DEFAULT_LOCALE);
        ManagedNotificationChildEvent {
            schema_version: self.schema_version.clone(),
            id: self.id.clone(),
            message_components: self.message_components.clone(),
            source_event_detail_url: self.source_event_detail_url.clone(),
            source_event_detail_url_display_text: self
                .source_event_detail_url_display_text
                .clone(),
            notification_type: self.notification_type.clone(),
            event_status: self.event_status.clone(),
            aggregate_managed_notification_event_arn: self
                .aggregate_managed_notification_event_arn
                .clone(),
            start_time: self.start_time,
            end_time: self.end_time,
            text_parts: self
                .text_parts
                .iter()
                .map(|(reference, part)| (reference.clone(), rendered_in(part, locale)))
                .collect(),
            organizational_unit_id: self.organizational_unit_id.clone(),
            aggregation_detail: self.aggregation_detail.clone(),
        }
    }
}

/// `part` as it is reported for a read made in `locale` — see
/// [`ManagedNotificationChildEventRecord::content`].
fn rendered_in(part: &TextPartValue, locale: &str) -> TextPartValue {
    let mut rendered = part.clone();
    if part.r#type != TEXT_PART_TYPE_LOCALIZED_TEXT {
        return rendered;
    }
    if let Some(by_locale) = &part.text_by_locale {
        if let Some(text) = by_locale
            .get(locale)
            .or_else(|| by_locale.get(DEFAULT_LOCALE))
        {
            rendered.display_text = Some(text.clone());
        }
    }
    rendered
}

/// The `ManagedNotificationConfiguration` arn `event_arn` nests under, or `None` for a
/// value that is no `ManagedNotificationEventArn` path at all.
///
/// The configuration's arn is the event's with its `/event/<id>` segment dropped, which is
/// what the two modelled patterns say: an event arn is the configuration's resource path
/// followed by `/event/[a-z0-9]{27}` (see the module docs).
#[must_use]
pub fn managed_configuration_of_event(event_arn: &str) -> Option<String> {
    let (configuration, id) = event_arn.rsplit_once(EVENT_SEGMENT)?;
    is_arn_id(id).then(|| configuration.to_string())
}

/// Whether `id` is an id segment of one of this service's managed event arns:
/// `[a-z0-9]{27}`, the form both the `/event/` and the `/child-event/` segment declare.
fn is_arn_id(id: &str) -> bool {
    id.len() == super::ARN_ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// How this service states a reference to a managed notification event it holds none of:
/// the `message` of the `ResourceNotFoundException` (HTTP 404) a read of one is refused
/// with.
///
/// The managed event reads do NOT word this the way this service's own resource reads do
/// ([`super::not_found_message`], `<resource> with <identifier> <value> not found`): the
/// recorded refusal of a managed child event read naming an arn the service publishes no
/// event under is `<arn> does not exist` — the arn the request carried and that predicate,
/// with no resource noun and no member name. Spelled once here so every managed event read
/// states it alike.
#[must_use]
pub fn managed_event_not_found_message(arn: &str) -> String {
    format!("{arn} does not exist")
}

impl ComAmazonawsNotificationsNotificationsState {
    /// Record one delivered managed notification child event and return the stored record.
    ///
    /// `None`, storing nothing, when the delivery names no `ManagedNotificationEvent` arn
    /// of a `ManagedNotificationConfiguration` this store publishes: a managed child event
    /// exists because such a configuration's event aggregated it, so there is nothing to
    /// store for a configuration the service publishes none of.
    pub fn record_managed_notification_child_event(
        &mut self,
        delivery: ManagedNotificationChildEventDelivery,
    ) -> Option<&ManagedNotificationChildEventRecord> {
        let configuration_arn =
            managed_configuration_of_event(&delivery.aggregate_managed_notification_event_arn)?;
        if !self.managed_configurations.contains_key(&configuration_arn) {
            return None;
        }
        self.managed_child_events_recorded += 1;
        let sequence = self.managed_child_events_recorded;
        let id = super::mint_arn_id(sequence);
        let arn = format!(
            "{}{CHILD_EVENT_SEGMENT}{id}",
            delivery.aggregate_managed_notification_event_arn
        );
        let record = ManagedNotificationChildEventRecord {
            arn: arn.clone(),
            managed_notification_configuration_arn: configuration_arn,
            aggregate_managed_notification_event_arn: delivery
                .aggregate_managed_notification_event_arn,
            creation_time: delivery.creation_time,
            id,
            schema_version: super::NOTIFICATION_EVENT_SCHEMA_VERSION.to_string(),
            notification_type: delivery.notification_type,
            event_status: delivery.event_status,
            message_components: delivery.message_components,
            text_parts: delivery.text_parts,
            source_event_detail_url: delivery.source_event_detail_url,
            source_event_detail_url_display_text: delivery.source_event_detail_url_display_text,
            start_time: delivery.start_time,
            end_time: delivery.end_time,
            organizational_unit_id: delivery.organizational_unit_id,
            aggregation_detail: delivery.aggregation_detail,
            sequence,
        };
        Some(self.managed_child_events.entry(arn).or_insert(record))
    }

    /// Every stored managed notification child event in delivery order — the order
    /// `ListManagedNotificationChildEvents` reverses into "newest first" and pages through.
    pub fn managed_child_events_in_delivery_order(
        &self,
    ) -> Vec<&ManagedNotificationChildEventRecord> {
        let mut records: Vec<&ManagedNotificationChildEventRecord> =
            self.managed_child_events.values().collect();
        records.sort_by_key(|record| record.sequence);
        records
    }
}
