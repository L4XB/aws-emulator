// SPDX-License-Identifier: CC0-1.0

//! The CHANGES one cluster's documents have undergone, which a change stream delivers in the
//! order they were committed.
//!
//! A change stream is a cursor over the changes a cluster's collections are undergoing rather
//! than over the documents they hold: a client opens one by naming `$changeStream` as the first
//! stage of a pipeline, and every later `getMore` on that cursor hands over the changes
//! committed since the one before it. The cursor is never exhausted — a change stream stays
//! open over a collection that is not changing — so it is the client that ends it
//! (`killCursors`) rather than the server running out of documents.
//!
//! On Amazon DocumentDB a change stream is OFF until it is turned on for the namespace it
//! covers, which is what `modifyChangeStreams` does ([`ChangeStreamLog::enable`]) and what
//! `$listChangeStreams` reports back. So a namespace nothing turned one on for publishes no
//! change to any stream, even though the writes themselves are recorded here.
//!
//! What this module owns:
//!
//! * the RECORD of one change ([`RecordedChange`]), written by the volume's own write paths as
//!   each write lands, so the order the log holds is the order the writes were committed in;
//! * which namespaces publish one ([`ChangeStreamLog::enabled_on`]);
//! * the event document a client reads ([`event`]), and the resume token that names a position
//!   in the log ([`resume_token`]);
//! * what one open stream holds ([`StreamCursor`]) and which recorded changes it covers.
//!
//! The same record serves a second purpose: a multi-document transaction writes into a volume
//! of its own and its log is its JOURNAL, replayed onto the cluster's volume when the
//! transaction commits ([`super::transactions`]). That is why a change is recorded whatever the
//! namespace publishes, and why a log in [`Retention::Journal`] never drops one.
//!
//! # Bounds
//!
//! Every bound below is THIS emulator's: a log that grew with every write a cluster ever took
//! would size this process's memory from the client's side. A rolling log drops its oldest
//! records past either bound, and a stream whose position is older than the oldest record it
//! still holds is told so ([`super::fault::change_stream_history_lost`]) rather than handed a
//! gap. A journal drops nothing, because a transaction's writes are replayed from it, so a
//! transaction that reaches the bound is refused while it is still open.

use std::collections::{BTreeSet, VecDeque};

use ::bson::{Bson, Document};

use super::documents::{self, encoded_len};
use super::fault::{self, WireFault};

/// How many changes a cluster's rolling log retains. CHOSEN as a process bound: a client that
/// opens no stream still writes, so the log is bounded by itself rather than by its readers.
pub const MAX_RETAINED_CHANGES: usize = 10_000;

/// How many BYTES of post-images a log retains, which the count above does not reach: one
/// change carries the document it wrote, and a document may be as large as the engine's own
/// ceiling. Sized at that ceiling, so a log holds at most as much as ONE document may.
pub const MAX_RETAINED_CHANGE_BYTES: usize = documents::MAX_BSON_OBJECT_SIZE as usize;

/// How many namespaces one cluster may publish change streams for. CHOSEN as a process bound on
/// a list a client appends to one `modifyChangeStreams` at a time.
pub const MAX_ENABLED_NAMESPACES: usize = 256;

/// The name a stream's scope uses for "every database" and "every collection", which is what
/// `modifyChangeStreams` names with an empty string.
const EVERY: &str = "";

/// How deep into a changed document the fields it changed are named by their own path
/// ([`fields_changed`]), below which the field holding the difference is what is reported.
///
/// The nesting of a document is the CLIENT's, so the walk that describes a change needs a
/// ceiling of its own: without one its recursion depth is whatever a client stored, and a stack
/// this process cannot grow is not an error it can answer. Sized at the nesting this plane
/// walks everywhere else ([`super::query::MAX_NESTING_DEPTH`]), which is also the deepest
/// document a write may store.
const MAX_DESCRIBED_DEPTH: usize = super::query::MAX_NESTING_DEPTH;

/// WHAT one recorded change did to one document.
#[derive(Debug, Clone)]
pub enum Operation {
    /// A document was added, carrying the document as it was stored.
    Insert { document: Document },
    /// A document was changed in place: its key, the document as it is now, and which of its
    /// fields the change set and unset.
    Update {
        key: Document,
        after: Document,
        updated: Document,
        removed: Vec<String>,
    },
    /// A document was removed, leaving its key.
    Delete { key: Document },
    /// A whole collection was dropped.
    Drop,
    /// A whole database was dropped.
    DropDatabase,
}

impl Operation {
    /// The `operationType` a client reads for this change, which is the engine's own name for
    /// it.
    #[must_use]
    pub fn operation_type(&self) -> &'static str {
        match self {
            Self::Insert { .. } => "insert",
            Self::Update { .. } => "update",
            Self::Delete { .. } => "delete",
            Self::Drop => "drop",
            Self::DropDatabase => "dropDatabase",
        }
    }

    /// How many BYTES this record holds, which is what the log's byte bound counts.
    #[must_use]
    fn bytes(&self) -> usize {
        match self {
            Self::Insert { document } => encoded_len(document),
            Self::Update { after, updated, .. } => encoded_len(after) + encoded_len(updated),
            Self::Delete { key } => encoded_len(key),
            Self::Drop | Self::DropDatabase => 0,
        }
    }
}

/// ONE change a cluster's documents underwent, stamped with where it sits in the order they
/// were committed in.
#[derive(Debug, Clone)]
pub struct RecordedChange {
    /// Where this change sits in the cluster's commit order, which is what a resume token
    /// names.
    pub sequence: u64,
    /// The instant it was committed, as the `clusterTime` a client reads.
    pub at: ::bson::Timestamp,
    /// The database it changed.
    pub database: String,
    /// The collection it changed.
    pub collection: String,
    /// What it did.
    pub operation: Operation,
}

/// Whether a log DROPS its oldest records or refuses a new one past its bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    /// A cluster's own log: the oldest records go so the newest are always held.
    Rolling,
    /// A transaction's journal: nothing is dropped, because the transaction's writes are
    /// replayed from it when it commits, so a transaction that reaches the bound is refused
    /// instead.
    Journal,
}

/// The changes one cluster's volume has taken, and which namespaces publish them.
#[derive(Debug)]
pub struct ChangeStreamLog {
    /// `(database, collection)` pairs a change stream may be opened over, where [`EVERY`]
    /// stands for all of them.
    enabled: BTreeSet<(String, String)>,
    /// The changes, oldest first.
    recorded: VecDeque<RecordedChange>,
    /// The bytes those changes hold, kept as they are recorded so the bound costs no walk.
    bytes: usize,
    /// The position the next recorded change takes.
    next_sequence: u64,
    /// Whether this log drops its oldest records or refuses past its bounds.
    retention: Retention,
}

impl Default for ChangeStreamLog {
    fn default() -> Self {
        Self {
            enabled: BTreeSet::new(),
            recorded: VecDeque::new(),
            bytes: 0,
            // Positions start at one, so zero names the position before any change: a stream
            // opened over an empty log asks for everything after it.
            next_sequence: 1,
            retention: Retention::Rolling,
        }
    }
}

impl ChangeStreamLog {
    /// A JOURNAL that publishes what this log publishes: the log a transaction's own volume
    /// records into, which drops nothing.
    #[must_use]
    pub fn journal_like(&self) -> Self {
        Self {
            enabled: self.enabled.clone(),
            retention: Retention::Journal,
            ..Self::default()
        }
    }

    /// Turn change streams on (or off) for a namespace, where an empty database or collection
    /// name stands for every one of them — which is what `modifyChangeStreams` means by it.
    pub fn enable(
        &mut self,
        database: &str,
        collection: &str,
        enable: bool,
    ) -> Result<(), WireFault> {
        let namespace = (database.to_string(), collection.to_string());
        if !enable {
            self.enabled.remove(&namespace);
            return Ok(());
        }
        if !self.enabled.contains(&namespace) && self.enabled.len() >= MAX_ENABLED_NAMESPACES {
            return Err(fault::over_capacity(format!(
                "this emulator publishes change streams for at most {MAX_ENABLED_NAMESPACES} \
                 namespaces per cluster"
            )));
        }
        self.enabled.insert(namespace);
        Ok(())
    }

    /// Whether `database.collection` publishes its changes: itself, its whole database or the
    /// whole cluster having been turned on.
    #[must_use]
    pub fn enabled_on(&self, database: &str, collection: &str) -> bool {
        self.enabled.contains(&(database.to_string(), collection.to_string()))
            || self
                .enabled
                .contains(&(database.to_string(), EVERY.to_string()))
            || self
                .enabled
                .contains(&(EVERY.to_string(), EVERY.to_string()))
    }

    /// The namespaces that publish their changes, which `$listChangeStreams` reports.
    #[must_use]
    pub fn enabled_namespaces(&self) -> Vec<(String, String)> {
        self.enabled.iter().cloned().collect()
    }

    /// Record one change, at the position after the one before it.
    ///
    /// Recorded whatever the namespace publishes, because this log is also a transaction's
    /// journal: what a stream delivers is decided when it READS ([`StreamCursor::delivers`]).
    pub fn record(
        &mut self,
        database: &str,
        collection: &str,
        operation: Operation,
    ) -> Result<(), WireFault> {
        let bytes = operation.bytes();
        self.admits(bytes)?;
        let change = RecordedChange {
            sequence: self.next_sequence,
            at: stamp(self.next_sequence),
            database: database.to_string(),
            collection: collection.to_string(),
            operation,
        };
        self.next_sequence += 1;
        self.bytes += bytes;
        self.recorded.push_back(change);
        self.evict();
        Ok(())
    }

    /// Whether this log has room for one more record of `bytes` bytes.
    pub fn admits(&self, bytes: usize) -> Result<(), WireFault> {
        self.admits_many(1, bytes)
    }

    /// Whether this log has room for `records` more records holding `bytes` bytes between them.
    ///
    /// Always, for a ROLLING log, which makes room by dropping its oldest records. A JOURNAL
    /// drops none, because the transaction it belongs to is replayed from it, so the question is
    /// asked BEFORE the write a record belongs to and a transaction that has reached the bound
    /// is refused while every write it did take is still replayable.
    pub fn admits_many(&self, records: usize, bytes: usize) -> Result<(), WireFault> {
        if self.retention == Retention::Rolling {
            return Ok(());
        }
        if self.recorded.len().saturating_add(records) > MAX_RETAINED_CHANGES {
            return Err(fault::over_capacity(format!(
                "this emulator holds at most {MAX_RETAINED_CHANGES} writes in one transaction"
            )));
        }
        if self.bytes.saturating_add(bytes) > MAX_RETAINED_CHANGE_BYTES {
            return Err(fault::over_capacity(format!(
                "this emulator holds at most {MAX_RETAINED_CHANGE_BYTES} bytes of writes in one \
                 transaction"
            )));
        }
        Ok(())
    }

    /// Append changes another log recorded — a transaction's journal, as it commits — at the
    /// positions AFTER everything this log holds, so the order a stream delivers them in is
    /// the order they were committed in.
    pub fn append_committed(&mut self, changes: Vec<RecordedChange>) {
        for change in changes {
            let bytes = change.operation.bytes();
            self.recorded.push_back(RecordedChange {
                sequence: self.next_sequence,
                at: stamp(self.next_sequence),
                ..change
            });
            self.next_sequence += 1;
            self.bytes += bytes;
            self.evict();
        }
    }

    /// The changes it holds, oldest first.
    #[must_use]
    pub fn recorded(&self) -> &VecDeque<RecordedChange> {
        &self.recorded
    }

    /// The position a stream opened NOW starts after: everything already recorded is in the
    /// past of a stream that was not open for it.
    #[must_use]
    pub fn newest_sequence(&self) -> u64 {
        self.next_sequence.saturating_sub(1)
    }

    /// The oldest position this log can still answer from. A stream positioned before it has
    /// lost history the log has dropped.
    #[must_use]
    pub fn oldest_sequence(&self) -> u64 {
        self.recorded
            .front()
            .map_or_else(|| self.newest_sequence(), |change| change.sequence)
    }

    /// Drop the oldest records of a rolling log while it is past either of its bounds, always
    /// keeping the newest one: a log holds the most recent change whatever its size.
    fn evict(&mut self) {
        if self.retention == Retention::Journal {
            return;
        }
        while self.recorded.len() > 1
            && (self.recorded.len() > MAX_RETAINED_CHANGES || self.bytes > MAX_RETAINED_CHANGE_BYTES)
        {
            if let Some(dropped) = self.recorded.pop_front() {
                self.bytes = self.bytes.saturating_sub(dropped.operation.bytes());
            }
        }
    }
}

/// The `clusterTime` of the change at `sequence`: the instant it was recorded, with its
/// position as the increment inside that second, which is what orders two changes of one
/// second.
fn stamp(sequence: u64) -> ::bson::Timestamp {
    let seconds = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    ::bson::Timestamp {
        time: u32::try_from(seconds).unwrap_or(u32::MAX),
        increment: u32::try_from(sequence).unwrap_or(u32::MAX),
    }
}

/// WHAT a change stream covers: one collection, every collection of one database, or every
/// database of the cluster — the three scopes a `$changeStream` pipeline may be opened over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Collection { database: String, collection: String },
    Database { database: String },
    Cluster,
}

impl Scope {
    /// Whether a change in `database.collection` is inside this scope.
    #[must_use]
    pub fn covers(&self, database: &str, collection: &str) -> bool {
        match self {
            Self::Collection {
                database: db,
                collection: coll,
            } => db == database && coll == collection,
            Self::Database { database: db } => db == database,
            Self::Cluster => true,
        }
    }

    /// The `ns` the cursor of a stream over this scope reports, which is the namespace the
    /// client named.
    #[must_use]
    pub fn namespace(&self) -> String {
        match self {
            Self::Collection {
                database,
                collection,
            } => format!("{database}.{collection}"),
            Self::Database { database } => format!("{database}.$cmd.aggregate"),
            Self::Cluster => format!("{}.$cmd.aggregate", super::commands::ADMIN_DATABASE),
        }
    }
}

/// Which document a change stream delivers BESIDE the change itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullDocument {
    /// Only what the change carries: the document an insert added, and nothing for an update.
    AsChanged,
    /// The document as it is NOW, looked up when the change is delivered — which is what
    /// `fullDocument: "updateLookup"` asks for.
    UpdateLookup,
}

impl FullDocument {
    /// What a `$changeStream` stage's `fullDocument` asks for, refusing a value the stage does
    /// not take.
    pub fn of(value: Option<&Bson>) -> Result<Self, WireFault> {
        match value {
            None | Some(Bson::Null) => Ok(Self::AsChanged),
            Some(Bson::String(named)) => match named.as_str() {
                "default" => Ok(Self::AsChanged),
                "updateLookup" => Ok(Self::UpdateLookup),
                other => Err(fault::bad_value(format!(
                    "unknown value for fullDocument: {other}"
                ))),
            },
            Some(_) => Err(fault::bad_value("fullDocument must be a string")),
        }
    }
}

/// ONE open change stream: what it covers, where it has got to, and what it delivers.
#[derive(Debug, Clone)]
pub struct StreamCursor {
    /// The namespaces whose changes it delivers.
    pub scope: Scope,
    /// The position of the last change it delivered; the next `getMore` carries on after it.
    pub position: u64,
    /// What it delivers beside each change.
    pub full_document: FullDocument,
    /// The pipeline stages AFTER `$changeStream`, which every batch of events is run through —
    /// a `$match` on the operation type, a `$project` of the fields a client wants.
    pub stages: Vec<Bson>,
}

impl StreamCursor {
    /// Whether this stream delivers `change`: one inside its scope whose namespace publishes
    /// its changes. WHERE the stream has got to is the reader's ([`next_events`]).
    #[must_use]
    pub fn delivers(&self, change: &RecordedChange, log: &ChangeStreamLog) -> bool {
        self.scope.covers(&change.database, &change.collection)
            && log.enabled_on(&change.database, &change.collection)
    }
}

/// The resume token that names the position `sequence`: the opaque `_data` string a client
/// carries back in `resumeAfter`.
#[must_use]
pub fn resume_token(sequence: u64) -> Document {
    ::bson::doc! { "_data": format!("{sequence:016x}") }
}

/// The position a resume token names, or `None` for a token this endpoint did not mint.
#[must_use]
pub fn token_position(token: &Document) -> Option<u64> {
    u64::from_str_radix(token.get_str("_data").ok()?, 16).ok()
}

/// The event document a client reads for one change.
///
/// `looked_up` is the document as it is NOW, for a stream that asked for it; the change's own
/// post-image is what an insert carries.
#[must_use]
pub fn event(change: &RecordedChange, looked_up: Option<Document>) -> Document {
    let mut event = ::bson::doc! {
        "_id": resume_token(change.sequence),
        "operationType": change.operation.operation_type(),
        "clusterTime": Bson::Timestamp(change.at),
    };
    let namespace = match change.operation {
        Operation::DropDatabase => ::bson::doc! { "db": change.database.clone() },
        _ => ::bson::doc! {
            "db": change.database.clone(),
            "coll": change.collection.clone(),
        },
    };
    event.insert("ns".to_string(), namespace);
    match &change.operation {
        Operation::Insert { document } => {
            event.insert("documentKey".to_string(), document_key(document));
            event.insert("fullDocument".to_string(), document.clone());
        }
        Operation::Update {
            key,
            updated,
            removed,
            ..
        } => {
            event.insert("documentKey".to_string(), key.clone());
            event.insert(
                "updateDescription".to_string(),
                ::bson::doc! {
                    "updatedFields": updated.clone(),
                    "removedFields": removed
                        .iter()
                        .map(|field| Bson::String(field.clone()))
                        .collect::<Vec<Bson>>(),
                },
            );
            // Only for a stream that asked for the document as it is now: an update carries
            // what it changed, and the engine looks the rest up only when told to.
            if let Some(found) = looked_up {
                event.insert("fullDocument".to_string(), found);
            }
        }
        Operation::Delete { key } => {
            event.insert("documentKey".to_string(), key.clone());
        }
        Operation::Drop | Operation::DropDatabase => {}
    }
    event
}

/// The `documentKey` of a document: its `_id`, which is the key every collection's own index is
/// over.
#[must_use]
pub fn document_key(document: &Document) -> Document {
    let mut key = Document::new();
    key.insert(
        "_id".to_string(),
        document.get("_id").cloned().unwrap_or(Bson::Null),
    );
    key
}

/// WHICH fields one change set and which it unset, read off the document as it was and as it is
/// now: the `updateDescription` a change stream reports of an update.
///
/// A field inside a nested document is named by its PATH, as the engine names it, so a client
/// reads which field changed rather than which top-level document the change was inside. The
/// walk stops descending at [`MAX_DESCRIBED_DEPTH`] and reports whatever is below as the one
/// field holding it: the nesting is the client's, so what bounds this recursion is that ceiling
/// rather than this process's stack.
#[must_use]
pub fn fields_changed(before: &Document, after: &Document) -> (Document, Vec<String>) {
    let mut updated = Document::new();
    let mut removed: Vec<String> = Vec::new();
    changed_into("", before, after, 0, &mut updated, &mut removed);
    (updated, removed)
}

fn changed_into(
    prefix: &str,
    before: &Document,
    after: &Document,
    depth: usize,
    updated: &mut Document,
    removed: &mut Vec<String>,
) {
    for (field, value) in after {
        let path = match prefix.is_empty() {
            true => field.clone(),
            false => format!("{prefix}.{field}"),
        };
        match (before.get(field), value) {
            // Unchanged, so neither set nor unset.
            (Some(held), value) if held == value => {}
            // Two documents in the same place: what changed is INSIDE them, which is the field
            // a client is told about rather than the document holding it — until the walk
            // reaches its ceiling, where the field holding the difference is what is reported.
            (Some(Bson::Document(held)), Bson::Document(now))
                if depth < MAX_DESCRIBED_DEPTH =>
            {
                changed_into(&path, held, now, depth + 1, updated, removed);
            }
            _ => {
                updated.insert(path, value.clone());
            }
        }
    }
    for (field, _) in before {
        if !after.contains_key(field) {
            match prefix.is_empty() {
                true => removed.push(field.clone()),
                false => removed.push(format!("{prefix}.{field}")),
            }
        }
    }
}

/// The document a stream that asked for `fullDocument: "updateLookup"` is handed for an
/// update: the document as the collection holds it NOW, or nothing where it is no longer there.
#[must_use]
pub fn looked_up(
    volume: &documents::Volume,
    change: &RecordedChange,
    full_document: FullDocument,
) -> Option<Document> {
    if full_document != FullDocument::UpdateLookup {
        return None;
    }
    let key = match &change.operation {
        Operation::Update { key, .. } => key.get("_id").cloned().unwrap_or(Bson::Null),
        _ => return None,
    };
    volume
        .collection(&change.database, &change.collection)?
        .documents()
        .iter()
        .find(|held| held.get("_id") == Some(&key))
        .cloned()
}

/// The changes a stream delivers next, and the position it has got to — at most `batch_size` of
/// them.
///
/// A stream positioned before the oldest change the log still holds is REFUSED rather than
/// handed the changes that are left: the ones between are gone, and a client that was told
/// otherwise would read a gap as nothing having happened.
pub fn next_events(
    volume: &documents::Volume,
    cursor: &StreamCursor,
    batch_size: usize,
) -> Result<(Vec<Document>, u64), WireFault> {
    let log = volume.changes();
    if cursor.position != 0 && cursor.position < log.oldest_sequence().saturating_sub(1) {
        return Err(fault::change_stream_history_lost(cursor.position));
    }
    let mut events: Vec<Document> = Vec::new();
    let mut position = cursor.position;
    for change in log.recorded() {
        if change.sequence <= position {
            continue;
        }
        if events.len() >= batch_size {
            break;
        }
        position = change.sequence;
        if !cursor.delivers(change, log) {
            continue;
        }
        events.push(event(change, looked_up(volume, change, cursor.full_document)));
    }
    Ok((events, position))
}
