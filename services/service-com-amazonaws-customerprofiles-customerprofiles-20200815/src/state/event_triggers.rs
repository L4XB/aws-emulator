// SPDX-License-Identifier: CC0-1.0

//! The event triggers a domain holds: the rules `CreateEventTrigger` persisted, the
//! instants it stamped them with, and the sentences every operation addressing one words
//! its refusals with.
//!
//! An event trigger is a resource OF its domain, identified by the
//! (`DomainName`, `EventTriggerName`) pair — the name is the `@httpLabel` of every
//! event-trigger operation — so the records live on [`super::Domain`] and are dropped with
//! it.
//!
//! A trigger watches ONE of the domain's profile object types: `ObjectTypeName` is "The
//! unique name of the object type"
//! (`smithy_query(query="doc", shape="CreateEventTriggerRequest", member="ObjectTypeName")`),
//! and the conditions a trigger carries read that type's fields, so a write naming an object
//! type the domain has not defined names no fields to read and is refused
//! ([`event_trigger_object_type_not_found`]).

use std::collections::HashMap;
use std::time::SystemTime;

use crate::ops::types::{
    EventTriggerCondition, EventTriggerLimits, EventTriggerSummaryItem, IntentFilterDefinition,
};

/// Emulator resource guard, NOT an AWS quota: the most event triggers this emulator stores
/// for one domain. Set well above any realistic emulator workload, and checked before the
/// insert so repeated `CreateEventTrigger` calls cannot grow the store without bound.
pub const MAX_EVENT_TRIGGERS_PER_DOMAIN: usize = 1_000;

/// One stored event trigger: the object type it watches, the conditions and limits that
/// decide when it fires, the filters narrowing which profiles it fires for, the tags its
/// create carried, and the instants it was created and last edited at.
#[derive(Debug, Clone)]
pub struct StoredEventTrigger {
    /// `EventTriggerName`, as stored (also this record's key in
    /// [`super::Domain::event_triggers`]).
    pub name: String,
    /// `ObjectTypeName`, as stored: the domain's profile object type whose ingested
    /// objects this trigger watches. The member is required of a create, so every stored
    /// trigger names one.
    pub object_type_name: String,
    /// `Description`, as stored.
    pub description: Option<String>,
    /// `EventTriggerConditions`, as stored: "A list of conditions that determine when an
    /// event should trigger the destination". Required of a create, so every stored trigger
    /// carries at least one.
    pub event_trigger_conditions: Vec<EventTriggerCondition>,
    /// `SegmentFilter`, as stored.
    pub segment_filter: Option<String>,
    /// `IntentFilterDefinition`, as stored.
    pub intent_filter_definition: Option<IntentFilterDefinition>,
    /// `EventTriggerLimits`, as stored.
    pub event_trigger_limits: Option<EventTriggerLimits>,
    /// `Tags`, as stored. Only a create carries them: no event-trigger operation of this
    /// surface takes a tag map for an existing trigger.
    pub tags: Option<HashMap<String, String>>,
    /// `CreatedAt`: generated once, when the trigger was created, and never recomputed.
    pub created_at: SystemTime,
    /// `LastUpdatedAt`: the instant the trigger was most recently edited, which is the
    /// instant it was created until an edit lands ([`super::edited_at`]).
    pub last_updated_at: SystemTime,
}

/// One event trigger as the wire reports it: every member the create, the read and the edit
/// of a trigger each answer with, so the three cannot disagree about one stored trigger.
#[derive(Debug, Clone)]
pub struct ReportedEventTrigger {
    /// `EventTriggerName`.
    pub event_trigger_name: Option<String>,
    /// `ObjectTypeName`.
    pub object_type_name: Option<String>,
    /// `Description`: absent for a trigger stored without one.
    pub description: Option<String>,
    /// `EventTriggerConditions`.
    pub event_trigger_conditions: Option<Vec<EventTriggerCondition>>,
    /// `SegmentFilter`: absent for a trigger stored without one.
    pub segment_filter: Option<String>,
    /// `IntentFilterDefinition`: absent for a trigger stored without one.
    pub intent_filter_definition: Option<IntentFilterDefinition>,
    /// `EventTriggerLimits`: absent for a trigger stored without one.
    pub event_trigger_limits: Option<EventTriggerLimits>,
    /// `CreatedAt`.
    pub created_at: Option<::aws_smithy_types::DateTime>,
    /// `LastUpdatedAt`.
    pub last_updated_at: Option<::aws_smithy_types::DateTime>,
    /// `Tags`: present either way, empty for a trigger that carries none.
    pub tags: Option<HashMap<String, String>>,
}

impl StoredEventTrigger {
    /// Stamp this trigger as a landed edit leaves it: the instant the edit is reported to
    /// have happened at ([`super::edited_at`], so two edits inside one reported second still
    /// read in order). `CreatedAt` is not touched — it is the instant the create generated.
    pub fn edited(&mut self, now: SystemTime) {
        self.last_updated_at = super::edited_at(self.last_updated_at, now);
    }

    /// `Tags` as an event-trigger projection reports it: the tag map this trigger carries,
    /// PRESENT and empty for a trigger that carries none, exactly as
    /// [`super::Domain::reported_tags`] reports a domain's.
    pub fn reported_tags(&self) -> Option<HashMap<String, String>> {
        Some(self.tags.clone().unwrap_or_default())
    }

    /// This trigger as the wire reports it: the stored record, with its instants in the one
    /// form every `timestamp` of this service is carried as ([`super::to_date_time`]). One
    /// projection for the create, the read and the edit, so a trigger reads back exactly as
    /// the write that stored it answered.
    pub fn reported(&self) -> ReportedEventTrigger {
        ReportedEventTrigger {
            event_trigger_name: Some(self.name.clone()),
            object_type_name: Some(self.object_type_name.clone()),
            description: self.description.clone(),
            event_trigger_conditions: Some(self.event_trigger_conditions.clone()),
            segment_filter: self.segment_filter.clone(),
            intent_filter_definition: self.intent_filter_definition.clone(),
            event_trigger_limits: self.event_trigger_limits.clone(),
            created_at: Some(super::to_date_time(self.created_at)),
            last_updated_at: Some(super::to_date_time(self.last_updated_at)),
            tags: self.reported_tags(),
        }
    }

    /// This trigger as ONE item of a listing: every member `EventTriggerSummaryItem`
    /// declares, each taken from the one projection [`Self::reported`] serves the create,
    /// the read and the edit through, so a listing and a read cannot disagree about one
    /// trigger. The summary carries no conditions, filters or limits because the model
    /// binds none to it.
    pub fn summary(&self) -> EventTriggerSummaryItem {
        let reported = self.reported();
        EventTriggerSummaryItem {
            object_type_name: reported.object_type_name,
            event_trigger_name: reported.event_trigger_name,
            description: reported.description,
            created_at: reported.created_at,
            last_updated_at: reported.last_updated_at,
            tags: reported.tags,
        }
    }
}

/// The `ResourceNotFoundException` message for an event trigger a domain does not hold, as
/// this surface words that refusal: the resource kind as the API spells it, the name the
/// request's `{EventTriggerName}` label carried, and "not found". The domain is the one the
/// request addressed, so it is not restated. Shared by every operation addressing one
/// trigger, so the same absent name reads the same whichever of them was called.
pub fn event_trigger_not_found(event_trigger_name: &str) -> String {
    format!("Event trigger with name {event_trigger_name} not found")
}

/// The `BadRequestException` message for an event trigger name the domain already holds:
/// the create addresses the trigger by name, so a name already taken names an existing
/// trigger and is never overwritten — the sentence this service words an already-existing
/// resource with ([`super::event_stream_exists`]), with the name the request's
/// `{EventTriggerName}` label carried as its only variable part.
pub fn event_trigger_exists(event_trigger_name: &str) -> String {
    format!("Event trigger with name {event_trigger_name} already exists")
}

/// The `ResourceNotFoundException` message the EVENT-TRIGGER operations word an absent
/// domain with: the operations bound under `/domains/{DomainName}/event-triggers` report
/// that absence in the sentence that names the domain "with name" and ends plainly "not
/// found" ([`super::domain_with_name_not_found`]), whose only variable part is the
/// `DomainName` the request's URI label carried. Shared by every operation of this surface,
/// so the same absent name reads the same whichever of them was called.
pub fn event_trigger_domain_not_found(domain_name: &str) -> String {
    super::domain_with_name_not_found(domain_name)
}

/// The `ResourceNotFoundException` message an event-trigger WRITE words an object type the
/// domain has not defined with: the resource kind as this surface spells it, the
/// `ObjectTypeName` the request body carried, and "not found". Each surface words that
/// absence the way its own API does — the object-type surface with
/// [`super::object_type_not_found`] and the ingest operations with
/// [`super::ingested_object_type_not_found`] — and this is the sentence the writes that bind
/// a trigger to an object type share, so the same undefined name reads the same whether the
/// trigger was created or edited.
pub fn event_trigger_object_type_not_found(object_type_name: &str) -> String {
    format!("Object type with name {object_type_name} not found")
}
