// SPDX-License-Identifier: CC0-1.0

//! What an update of one of an S3 Metadata configuration's tables must satisfy about that
//! CONFIGURATION and about its JOURNAL table, before anything is written.
//!
//! Two preconditions live here, both of the configuration rather than of one operation. The
//! first is that there IS a configuration: "to use this operation, the bucket must have an
//! existing Amazon S3 Metadata configuration" (each update's own documentation), which is what
//! the RESOURCE such a request addresses resolves to — see [`addressed_configuration`], read
//! by each of the three updates before it judges what its own document ASKS FOR.
//!
//! The second is the journal table's status. The rule is the configuration's rather than one
//! operation's: a metadata configuration is
//! built around its journal table — "`MetadataConfiguration$JournalTableConfiguration`" is
//! required, the inventory table "requires a journal table with an `ACTIVE` status"
//! ([`crate::state::METADATA_JOURNAL_TABLE_UNAVAILABLE_MESSAGE`], the published V2 failure
//! for one that has not got it) and the annotation table is read through the same
//! configuration — so none of its tables can be reconfigured until the journal table is in
//! service. Every operation that updates one of them
//! (`UpdateBucketMetadataJournalTableConfiguration`,
//! `UpdateBucketMetadataInventoryTableConfiguration`,
//! `UpdateBucketMetadataAnnotationTableConfiguration`) is judged by the one function here, so
//! the status, the code and the sentence a caller branches on are the same whichever table the
//! request was about.

use std::time::SystemTime;

use crate::state::{
    BucketMetadataConfiguration, METADATA_TABLE_STATUS_ACTIVE, METADATA_TABLE_STATUS_CREATING,
};

/// Which table of the configuration an update is about — what decides the sentence the
/// refusal carries, since S3 words the journal table's own update and an update of a table
/// that depends on it differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatedTable {
    /// The journal table itself: `UpdateBucketMetadataJournalTableConfiguration`.
    Journal,
    /// A table that DEPENDS on the journal table — the inventory table, whose records are
    /// derived from the journal's, and the annotation table of the same configuration.
    DependingOnTheJournal,
}

/// The sentence S3 answers an update of a journal table that has not got an `ACTIVE` status
/// with: fixed text, naming neither the bucket nor the status the table is in.
pub const JOURNAL_TABLE_NOT_ACTIVE_MESSAGE: &str =
    "You can't perform this operation on a journal table that doesn't have an ACTIVE status. \
     Wait for your journal table status to transition to ACTIVE, and then try again. If \
     creation of the journal table fails, you must re-create the metadata configuration for \
     your general purpose bucket.";

/// The sentence S3 answers an update of a table that depends on the journal table with while
/// that journal table is still being created: fixed text, naming neither the bucket nor the
/// table the request was about.
pub const JOURNAL_TABLE_BEING_CREATED_MESSAGE: &str =
    "You can't perform this operation while the journal table is being created. Wait for your \
     journal table status to transition to ACTIVE, and then try again.";

/// Why an update of `table` of `configuration` cannot be carried out at `now`, or `None` when
/// the update may proceed.
///
/// The journal table reaches `ACTIVE` a span after the call that asked for it
/// ([`crate::state::MetadataTable::status_at`] decides which status it is in at an instant),
/// so this is read at the instant of the call and nothing waits for it. A refusal is a 400
/// [`crate::state::INVALID_REQUEST_CODE`]: the configuration is in a state this update cannot
/// be carried out in, not a payload S3 cannot parse.
///
/// The two tables are judged differently, because what the journal table's status means for
/// them differs:
///
/// * the journal table's OWN settings cannot be changed unless that table has an `ACTIVE`
///   status — the sentence says so, and says what to do when its creation failed, which is to
///   re-create the configuration;
/// * a table DEPENDING on the journal table cannot be reconfigured while the journal table is
///   still being created, because there is not yet a journal table for it to read from. A
///   journal table that FAILED is not that case: the dependent table is then created and
///   reports the failure as its OWN status, which is what the published `ErrorDetails` code
///   for a journal table without an `ACTIVE` status
///   ([`crate::state::METADATA_JOURNAL_TABLE_UNAVAILABLE_CODE`]) exists to say — so the update
///   is carried out and the reader reports it.
pub fn journal_table_refusal(
    configuration: &BucketMetadataConfiguration,
    table: UpdatedTable,
    now: SystemTime,
) -> Option<&'static str> {
    let status = configuration.journal.status_at(now);
    match table {
        UpdatedTable::Journal => (status != METADATA_TABLE_STATUS_ACTIVE)
            .then_some(JOURNAL_TABLE_NOT_ACTIVE_MESSAGE),
        UpdatedTable::DependingOnTheJournal => (status == METADATA_TABLE_STATUS_CREATING)
            .then_some(JOURNAL_TABLE_BEING_CREATED_MESSAGE),
    }
}

/// What the RESOURCE an update of one of a metadata configuration's tables addresses turns out
/// to be: the bucket it names, and the configuration that bucket carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressedConfiguration {
    /// The bucket is held and carries a metadata configuration, so the update has a table of
    /// one to be about.
    Present,
    /// This emulator holds no general purpose bucket under the name the request addressed.
    NoSuchBucket,
    /// The bucket is held and carries NO metadata configuration, so there is no table of one
    /// to enable, disable or re-point: the condition this family names for itself
    /// ([`crate::state::METADATA_CONFIGURATION_NOT_FOUND_CODE`]).
    NoConfiguration,
}

/// What the store in `engine` holds for the resource `bucket` addresses, read WITHOUT a guard
/// held when it answers.
///
/// Every update of a table of a metadata configuration asks this before it judges what its own
/// document asks for, because that is the order S3 answers them in: the configuration is the
/// resource such a call acts on — "to use this operation, the bucket must have an existing
/// Amazon S3 Metadata configuration" (each update's own documentation) — so a bucket that
/// carries none is answered about the configuration that is not there, not about a state the
/// payload asks for a configuration there is none of to be put in. What a document ASKS FOR is
/// then judged for the bucket that does have one.
///
/// Not the whole of a request's ordering: a value outside a set the PUBLISHED SCHEMA confines
/// it to is refused by the request boundary before any handler runs
/// (`crate::service::published_refusal` words it), which is ahead of this and of everything a
/// handler judges — recorded behaviour, and what `tests/all/metadata_configuration_precondition.rs`
/// pins beside this ordering.
///
/// One reader for the three updates, so the status, the code and the sentence a caller branches
/// on cannot differ by which table the request was about.
pub fn addressed_configuration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bucket: &str,
) -> AddressedConfiguration {
    let Some(state) = crate::state::service_state(engine) else {
        // The store is unreachable only when this service is mounted on an engine that is not
        // the shared one; nothing is then held about any bucket, which is what the caller
        // answers for a bucket that is not there.
        return AddressedConfiguration::NoSuchBucket;
    };
    let store = state.lock();
    match store.bucket(bucket) {
        None => AddressedConfiguration::NoSuchBucket,
        Some(held) if held.metadata_configuration().is_none() => {
            AddressedConfiguration::NoConfiguration
        }
        Some(_) => AddressedConfiguration::Present,
    }
}

/// The refusal a call addressing the metadata configuration of a bucket that carries none
/// earns: the fixed code and sentence of that condition, naming the bucket it is about.
///
/// The code and the message are fixed text for this condition; the bucket whose configuration
/// is not there is the variable part of the envelope, carried in the member S3's error document
/// names a bucket in ([`crate::scaffolded::Scaffolded::naming_bucket`]). One constructor for
/// every call that answers it, so the three updates and the two calls on the configuration
/// itself cannot word one condition differently.
pub fn configuration_not_found<E>(bucket: &str) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        crate::state::METADATA_CONFIGURATION_NOT_FOUND_CODE,
        crate::state::METADATA_CONFIGURATION_NOT_FOUND_STATUS,
        crate::state::METADATA_CONFIGURATION_NOT_FOUND_MESSAGE,
    )
    .naming_bucket(bucket)
}
