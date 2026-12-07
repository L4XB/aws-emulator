// SPDX-License-Identifier: CC0-1.0

//! The telemetry RECORDS a datastore of this account holds: what one record is, the fields a
//! forwarded log event carries, the bound on how many are kept, and the one path a record is
//! ingested through.
//!
//! `ListTelemetryFields` reports "the telemetry fields available in the specified dataset,
//! granular to telemetry type", and a telemetry query SCANS a datastore between two instants
//! ([`super::telemetry_query`]) — so the account's telemetry is a collection of records held
//! in a named dataset, each carrying the instant it was recorded at and the fields its
//! producer wrote. This module holds them, and the scan a run performs reads them.
//!
//! No operation of THIS API ingests a record: a record arrives from the service that produced
//! the telemetry. The producer this emulator serves is CloudWatch Logs, whose ingested events
//! an ACTIVE dataset integration of the account forwards into the dataset the account's own
//! telemetry is held in ([`super::DEFAULT_DATASTORE`]). Whether a given log group's events are
//! forwarded is decided where the log group lives — by the integration's execution role and
//! what it is granted on that group — so the deciding belongs to CloudWatch Logs, and what
//! arrives here is the event itself, written through [`forward_log_events`]: the one writer of
//! this store.
//!
//! A forwarded event is projected onto the fields a reader of the dataset names it by: the log
//! group it was written to ([`TELEMETRY_LOG_GROUP_FIELD`]), the stream inside that group
//! ([`TELEMETRY_LOG_STREAM_FIELD`]) and the message exactly as it was written
//! ([`TELEMETRY_MESSAGE_FIELD`]), beside the instant the event itself carries, which is the
//! field a scan's window is bound on ([`super::TELEMETRY_INSTANT_FIELD`]). A field is one field
//! however a reading spells it, so each is keyed by its name folded the way the query engine
//! folds an identifier ([`folded_field`]).
//!
//! The store is BOUNDED by [`MAX_DATASTORE_RECORDS`] per datastore, keeping the most recently
//! arrived records: this emulator holds its state in memory and models no retention period for
//! a dataset, so the bound is its OWN rather than a claim about how long the service keeps
//! telemetry — and it is what stops an ingesting account growing the store without end, and
//! with it the per-run work a scan does.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use super::{service_state, ComAmazonawsCloudwatchomniCloudwatchomnifrontendState, DEFAULT_DATASTORE};

/// How many telemetry records ONE datastore holds; see the module docs.
///
/// It bounds [`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::telemetry_records`]
/// and, with it, the records one query's scan reads — which is why it is set to a workload a
/// client can observe rather than to the largest number that would fit.
pub const MAX_DATASTORE_RECORDS: usize = 5_000;

/// The field a forwarded log event carries the name of the log group it was written to in.
pub const TELEMETRY_LOG_GROUP_FIELD: &str = "@logGroupName";

/// The field a forwarded log event carries the name of the log stream it was written to in.
pub const TELEMETRY_LOG_STREAM_FIELD: &str = "@logStream";

/// The field a forwarded log event carries its own message in, byte for byte as written.
pub const TELEMETRY_MESSAGE_FIELD: &str = "@message";

/// How many nanoseconds one millisecond is: a log event states its instant in epoch
/// milliseconds, and a telemetry record holds one in nanoseconds since the epoch — the unit a
/// scan's window is bound in ([`super::time_range_not_bounded_message`]).
const NANOS_PER_MILLI: i64 = 1_000_000;

/// One telemetry record of a datastore.
#[derive(Debug, Clone, Default)]
pub struct TelemetryRecord {
    /// The instant the record was recorded at, in nanoseconds since the epoch, which is what
    /// a scan's window is bound on.
    pub instant_nanos: i64,
    /// Every other field the record carries, keyed by its name folded through
    /// [`folded_field`] and holding the value as the producer wrote it.
    pub fields: BTreeMap<String, String>,
}

impl TelemetryRecord {
    /// The record recorded at `instant_nanos` carrying `fields`.
    #[must_use]
    pub fn new(instant_nanos: i64, fields: &[(&str, &str)]) -> Self {
        Self {
            instant_nanos,
            fields: fields
                .iter()
                .map(|(named, value)| (folded_field(named), (*value).to_string()))
                .collect(),
        }
    }

    /// The value this record carries for the field `named`, however that name is spelled, or
    /// `None` for a field it does not carry.
    #[must_use]
    pub fn field(&self, named: &str) -> Option<&str> {
        self.fields.get(&folded_field(named)).map(String::as_str)
    }

    /// How many bytes of telemetry this record is, which is what a scan that read it reports
    /// having read: the value of every field it carries, plus the instant it is keyed by.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.fields
            .values()
            .fold(::std::mem::size_of::<i64>(), |held, value| {
                held.saturating_add(value.len())
            })
    }
}

/// A field name folded the way the query engine folds an identifier, which is how a record's
/// fields are keyed: a field is ONE field however a reading spells it.
#[must_use]
pub fn folded_field(named: &str) -> String {
    named.to_ascii_lowercase()
}

/// One record as the store holds it and a scan reads it.
///
/// Shared rather than copied: a scan reads the records the datastore held when the query was
/// submitted, so it takes a reference to each of them rather than a copy of the datastore.
pub type HeldRecord = Arc<TelemetryRecord>;

/// The telemetry ONE scan reads: the records each datastore it may read held when the query
/// was submitted, keyed by that datastore's name.
pub type ScannedTelemetry = BTreeMap<String, Vec<HeldRecord>>;

/// One log event forwarded into the dataset: the instant it states and the message it carries.
#[derive(Debug, Clone, Copy)]
pub struct ForwardedLogEvent<'a> {
    /// The event's own instant, in epoch milliseconds — the unit a log event states one in.
    pub timestamp_ms: i64,
    /// The event's message, forwarded exactly as it was written.
    pub message: &'a str,
}

impl ComAmazonawsCloudwatchomniCloudwatchomnifrontendState {
    /// Hold `records` in the datastore `datastore`, keeping the store's bound: the oldest
    /// records are dropped once the datastore is already holding [`MAX_DATASTORE_RECORDS`], so
    /// what it keeps is the telemetry that arrived most recently.
    pub fn ingest_telemetry_records(
        &mut self,
        datastore: &str,
        records: impl IntoIterator<Item = TelemetryRecord>,
    ) {
        let held = self
            .telemetry_records
            .entry(datastore.to_string())
            .or_default();
        for record in records {
            held.push_back(Arc::new(record));
            while held.len() > MAX_DATASTORE_RECORDS {
                held.pop_front();
            }
        }
    }

    /// The telemetry the datastores `datastores` name hold right now, as one scan reads it.
    #[must_use]
    pub fn scanned_telemetry(&self, datastores: &[&str]) -> ScannedTelemetry {
        datastores
            .iter()
            .map(|named| {
                let held = self
                    .telemetry_records
                    .get(*named)
                    .map(|records| records.iter().map(Arc::clone).collect())
                    .unwrap_or_default();
                ((*named).to_string(), held)
            })
            .collect()
    }

    /// How many records the datastore `datastore` holds.
    #[must_use]
    pub fn datastore_record_count(&self, datastore: &str) -> usize {
        self.telemetry_records
            .get(datastore)
            .map_or(0, VecDeque::len)
    }
}

/// Forward `events`, ingested into the log stream `log_stream` of the log group `log_group`,
/// into the dataset the account's telemetry is held in, and answer how many records that wrote.
///
/// The one writer of this store (see the module docs): it is called by the service that holds
/// the log group, once that service has decided that the account's dataset integration forwards
/// that group's events. Nothing is decided here — a caller that reaches this has already
/// established the grant — and nothing is written for an engine carrying no store of this
/// service, which holds no dataset for the records to arrive in.
///
/// Each event becomes one record: the instant the event states, and the group, the stream and
/// the message as the fields a reader of the dataset names them by.
pub fn forward_log_events<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    log_group: &str,
    log_stream: &str,
    events: &[ForwardedLogEvent<'_>],
) -> usize {
    if events.is_empty() {
        return 0;
    }
    let Some(state) = service_state(engine) else {
        return 0;
    };
    let records: Vec<TelemetryRecord> = events
        .iter()
        .map(|event| {
            TelemetryRecord::new(
                event.timestamp_ms.saturating_mul(NANOS_PER_MILLI),
                &[
                    (TELEMETRY_LOG_GROUP_FIELD, log_group),
                    (TELEMETRY_LOG_STREAM_FIELD, log_stream),
                    (TELEMETRY_MESSAGE_FIELD, event.message),
                ],
            )
        })
        .collect();
    let written = records.len();
    state
        .lock()
        .ingest_telemetry_records(DEFAULT_DATASTORE, records);
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_records_field_answers_however_the_reading_spells_it() {
        let record = TelemetryRecord::new(
            1_700_000_000_000_000_000,
            &[(TELEMETRY_MESSAGE_FIELD, "order=1")],
        );
        // Rows differ along the SPELLING a reading uses for one field name.
        for spelling in ["@message", "@MESSAGE", "@Message"] {
            let held = record.field(spelling);
            assert_eq!(
                held,
                Some("order=1"),
                "case {spelling:?}: expected the stored value, got {held:?}"
            );
        }
        let absent = record.field("@logStream");
        assert_eq!(
            absent, None,
            "case \"a field the record does not carry\": expected none, got {absent:?}"
        );
    }

    #[test]
    fn a_datastore_keeps_the_records_that_arrived_most_recently() {
        // Rows differ along how many records arrived relative to the store's bound: under it,
        // exactly it, and past it.
        for (case, arrived, expected_held, expected_oldest) in [
            ("under the bound", 3_usize, 3_usize, 0_usize),
            ("at the bound", MAX_DATASTORE_RECORDS, MAX_DATASTORE_RECORDS, 0),
            (
                "past the bound",
                MAX_DATASTORE_RECORDS + 7,
                MAX_DATASTORE_RECORDS,
                7,
            ),
        ] {
            let mut store =
                ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::default();
            store.ingest_telemetry_records(
                DEFAULT_DATASTORE,
                (0..arrived).map(|index| {
                    TelemetryRecord::new(
                        i64::try_from(index).unwrap_or(i64::MAX),
                        &[(TELEMETRY_MESSAGE_FIELD, "forwarded")],
                    )
                }),
            );
            let held = store.datastore_record_count(DEFAULT_DATASTORE);
            assert_eq!(
                held, expected_held,
                "case {case:?}: expected {expected_held} records held, got {held}"
            );
            let scanned = store.scanned_telemetry(&[DEFAULT_DATASTORE]);
            let oldest = scanned
                .get(DEFAULT_DATASTORE)
                .and_then(|records| records.first())
                .map(|record| record.instant_nanos);
            assert_eq!(
                oldest,
                Some(i64::try_from(expected_oldest).unwrap_or(i64::MAX)),
                "case {case:?}: expected the oldest kept record to be {expected_oldest}, got \
                 {oldest:?}"
            );
        }
    }
}
