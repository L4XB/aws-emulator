// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this service's model go onto the JSON wire as the
//! `date-time` STRING the model declares, and why the list lives here.
//!
//! # The rule
//!
//! A timestamp member whose model declares `@timestampFormat("date-time")` is read from,
//! and written to, the wire as an RFC 3339 date-time string; a timestamp member that
//! declares no format keeps the protocol's own form, which for `awsJson1_0` is the
//! epoch-seconds NUMBER. This model declares BOTH: the provenance block every memory and
//! event-chunk projection carries (`SystemMetadata`) and every instant of the event plane
//! carry the `date-time` trait, while a space's own `createdAt` carries no format at all.
//!
//! # Why the service has to supply it
//!
//! The JSON codec resolves a timestamp's wire form from the MEMBER schema alone, and the
//! schemas built from a model carry no member-level format, so a declared `date-time`
//! member went onto the wire as a number and a date-time string sent for one failed an
//! integer parse on the way in. The correction is the workspace's one reading of that rule,
//! [`service_common::date_time_json`], taken at the protocol seam `service.rs` owns —
//! rather than in the generated type modules, which a model refresh rewrites.
//!
//! # The list
//!
//! [`DATE_TIME_MEMBERS`] is a transcription of the model: every member of it is one the
//! model marks `date-time`, named by the absolute member id its generated member schema
//! carries (`"namespace#Shape$member"`). `tests/all/update_memory.rs` re-derives the set
//! from the model file and fails if this list and the model ever disagree, so a refreshed
//! model that adds, drops or reformats a timestamp member is caught there rather than on a
//! client.

/// Every timestamp member this model declares `@timestampFormat("date-time")` on, by
/// absolute member id.
///
/// Source: the model file in `smithy-model/`, where each of these members carries
/// `smithy.api#timestampFormat: "date-time"`; `tests/all/update_memory.rs` re-derives the
/// set and compares it with this list.
pub const DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.opensearchmemory#CreateEventInput$eventTimestamp",
    "com.amazonaws.opensearchmemory#EventDetail$eventTimestamp",
    "com.amazonaws.opensearchmemory#EventSummary$eventTimestamp",
    "com.amazonaws.opensearchmemory#Event$eventTimestamp",
    "com.amazonaws.opensearchmemory#ListEventsInput$eventTimestampAfter",
    "com.amazonaws.opensearchmemory#ListEventsInput$eventTimestampBefore",
    "com.amazonaws.opensearchmemory#SystemMetadata$createdAt",
    "com.amazonaws.opensearchmemory#SystemMetadata$updatedAt",
];
