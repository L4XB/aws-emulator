// SPDX-License-Identifier: CC0-1.0

//! The STREAM a key holds: its ids, its entries, and the reads and writes the `X*` command
//! family makes over it.
//!
//! A stream is an append-only log of entries, each with an ID the engine hands out and a set
//! of field / value pairs. An id is two numbers — the millisecond it was taken at and a
//! sequence number inside that millisecond ([`StreamId`]) — rendered `<ms>-<seq>`, and ids
//! only ever grow: the log keeps the LAST id it handed out, so an id is never handed out
//! twice even after the entry that carried it was deleted or trimmed away.
//!
//! Everything a command needs of the type lives here; [`super::Keyspace`] holds the key, its
//! expiry and the accounting, so a stream write goes through the same room-making and the
//! same per-value ceiling every other write does.
//!
//! # Bounds
//!
//! A stream is ONE value, so the whole log is held under the per-value ceiling
//! ([`super::MAX_VALUE_BYTES`]): a key cannot be grown past it one `XADD` at a time, and a
//! range read over a whole stream is bounded by that same ceiling.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{HashFieldList, Keyspace, Limits, Value, WriteRefusal};

/// The CONSUMER GROUPS over a stream: the cursor each reads it by, and the pending entries a
/// delivery owes an acknowledgement for.
pub mod groups;

use groups::ConsumerGroup;

/// One entry's ID: the millisecond it was taken at and the sequence number inside that
/// millisecond, which is how the engine orders a stream and how a client names a position in
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct StreamId {
    pub milliseconds: u64,
    pub sequence: u64,
}

impl StreamId {
    /// The id `<ms>-<seq>`, as a client writes one and as every reply renders one.
    pub fn rendered(&self) -> String {
        format!("{}-{}", self.milliseconds, self.sequence)
    }

    /// The id the bytes `written` are, with `sequence` standing in for a sequence number the
    /// client left out (`<ms>` alone) — or `None` for bytes that are not an id at all.
    pub fn parse(written: &[u8], sequence: u64) -> Option<Self> {
        let text = std::str::from_utf8(written).ok()?;
        let (milliseconds, written_sequence) = match text.split_once('-') {
            Some((milliseconds, sequence)) => (milliseconds, Some(sequence)),
            None => (text, None),
        };
        Some(Self {
            milliseconds: milliseconds.parse::<u64>().ok()?,
            sequence: match written_sequence {
                Some(written) => written.parse::<u64>().ok()?,
                None => sequence,
            },
        })
    }

    /// The id one past this one, which is what an EXCLUSIVE range bound starts at.
    pub fn next(&self) -> Self {
        match self.sequence.checked_add(1) {
            Some(sequence) => Self {
                milliseconds: self.milliseconds,
                sequence,
            },
            None => Self {
                milliseconds: self.milliseconds.saturating_add(1),
                sequence: 0,
            },
        }
    }

    /// The id one BEFORE this one, which is what an exclusive upper bound ends at.
    pub fn previous(&self) -> Self {
        match self.sequence.checked_sub(1) {
            Some(sequence) => Self {
                milliseconds: self.milliseconds,
                sequence,
            },
            None => Self {
                milliseconds: self.milliseconds.saturating_sub(1),
                sequence: u64::MAX,
            },
        }
    }
}

/// One entry of a stream: the id it was given and the fields it carries, in the order they
/// were written.
#[derive(Debug, Clone)]
pub struct StreamEntry {
    pub id: StreamId,
    pub fields: HashFieldList,
}

/// One whole stream: its entries in id order, the last id handed out over it, and the
/// consumer groups read over it.
#[derive(Debug, Clone, Default)]
pub struct StreamLog {
    pub entries: Vec<StreamEntry>,
    /// The id of the last entry ever added, kept past that entry's own deletion so no id is
    /// handed out twice.
    pub last_id: StreamId,
    /// The consumer groups over this log, by the name each was created under. They belong to
    /// the stream, so they are copied, snapshotted and restored with it.
    pub groups: BTreeMap<String, ConsumerGroup>,
}

impl StreamLog {
    /// The bytes this log occupies, which is what the keyspace accounts for: every entry's id,
    /// every field name and field value of it, and what each of those costs to hold
    /// ([`super::ELEMENT_OVERHEAD_BYTES`]) — plus what the consumer groups over it carry, so a
    /// client cannot grow one key past the per-value ceiling by adding groups, consumers or
    /// undelivered work either.
    pub(super) fn bytes(&self) -> usize {
        let groups = self
            .groups
            .iter()
            .map(|(name, group)| {
                name.len()
                    .saturating_add(group.bytes())
                    .saturating_add(super::ELEMENT_OVERHEAD_BYTES)
            })
            .fold(0usize, usize::saturating_add);
        self.entries
            .iter()
            .map(|entry| {
                entry
                    .fields
                    .iter()
                    .map(|(field, value)| {
                        field
                            .len()
                            .saturating_add(value.len())
                            .saturating_add(super::ELEMENT_OVERHEAD_BYTES)
                    })
                    .fold(ID_BYTES, usize::saturating_add)
            })
            .fold(groups, usize::saturating_add)
    }
}

/// What one entry's id occupies: the two 64-bit numbers it is, and what the entry itself costs
/// to hold.
const ID_BYTES: usize = 2 * std::mem::size_of::<u64>() + super::ELEMENT_OVERHEAD_BYTES;

/// The ID an `XADD` asks for: one the engine chooses, one whose millisecond the client fixed,
/// or one the client wrote in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedId {
    /// `*`: the engine takes the id off its clock.
    Generated,
    /// `<ms>-*`: the millisecond is the client's and the sequence number the engine's.
    Sequenced(u64),
    /// `<ms>-<seq>`: the whole id is the client's.
    Written(StreamId),
}

/// What an `XADD` did: the id the entry was given, or the refusal the engine answers for an id
/// a stream cannot take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamAdd {
    Added(StreamId),
    /// The id written is not past the stream's last id, so the log would not grow in order.
    NotGreaterThanLast,
    /// The id written is `0-0`, which no entry may carry.
    MustBeGreaterThanZero,
    /// The key holds no stream and the command said not to make one (`NOMKSTREAM`).
    NoStream,
}

/// One end of a range over a stream: `-` / `+` for the whole of it, or an id, which may be
/// exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    Smallest,
    Largest,
    At(StreamId),
}

impl Bound {
    /// The id this bound stands at: the smallest an entry may carry, the largest one can, or
    /// the one it names.
    ///
    /// Public because a command that takes the SAME bounds over something other than the log
    /// — the pending entries of a consumer group, which carry the ids of entries — reads them
    /// through this one reading of what a written bound means.
    pub fn id(self) -> StreamId {
        match self {
            Self::Smallest => StreamId::default(),
            Self::Largest => StreamId {
                milliseconds: u64::MAX,
                sequence: u64::MAX,
            },
            Self::At(id) => id,
        }
    }
}

/// What a stream is TRIMMED by: a length to keep, or the smallest id to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimBy {
    MaxLength(usize),
    MinimumId(StreamId),
}

/// WHAT one `XADD` writes: the id it asks for, the trim it carries, and whether it may make
/// the stream where the key holds none (`NOMKSTREAM` says it may not).
///
/// One value rather than three arguments, so the write below takes the request as the request
/// is rather than a list of flags whose order a caller has to remember.
#[derive(Debug, Clone, Copy)]
pub struct StreamWrite {
    pub requested: RequestedId,
    pub trim: Option<TrimBy>,
    pub make_stream: bool,
}

impl Keyspace {
    /// The STREAM `key` holds, BORROWED, refusing a key that holds another type.
    ///
    /// Visible to the whole stream type, groups included: a command of the consumer-group
    /// family reaches the log it is over through this one reader, so there is one reading of
    /// "this key holds a stream" rather than a copy per family.
    fn stream_held(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Option<&StreamLog>, WriteRefusal> {
        match self.read_held(key, now) {
            Some(Value::Stream(log)) => Ok(Some(log)),
            Some(_other) => Err(WriteRefusal::WrongType),
            None => Ok(None),
        }
    }

    /// Append an entry carrying `fields` to the stream `key`, as `write` asks for, and hand
    /// back the id it was given.
    ///
    /// `write`'s trim (the `MAXLEN` / `MINID` an `XADD` may carry) is applied after the entry
    /// is appended, exactly as the engine applies it.
    pub fn stream_add(
        &mut self,
        key: &str,
        write: StreamWrite,
        fields: &HashFieldList,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<StreamAdd, WriteRefusal> {
        let held = self.stream_held(key, now)?.cloned();
        let mut log = match held {
            Some(log) => log,
            None if write.make_stream => StreamLog::default(),
            None => return Ok(StreamAdd::NoStream),
        };
        let id = match write.requested {
            RequestedId::Generated => generated_id(log.last_id, now),
            RequestedId::Sequenced(milliseconds) => match milliseconds
                .cmp(&log.last_id.milliseconds)
            {
                std::cmp::Ordering::Equal => log.last_id.next(),
                std::cmp::Ordering::Greater => StreamId {
                    milliseconds,
                    sequence: 0,
                },
                // A millisecond already behind the log's own cannot be sequenced into it.
                std::cmp::Ordering::Less => return Ok(StreamAdd::NotGreaterThanLast),
            },
            RequestedId::Written(id) => id,
        };
        if id == StreamId::default() {
            return Ok(StreamAdd::MustBeGreaterThanZero);
        }
        // Ids only ever grow, and the comparison is against the LAST id handed out rather
        // than the last entry still held, so an id is never handed out twice. A stream that
        // has taken no entry yet carries `0-0` as that id, which every admissible id is past.
        if id <= log.last_id {
            return Ok(StreamAdd::NotGreaterThanLast);
        }
        log.entries.push(StreamEntry {
            id,
            fields: fields.clone(),
        });
        log.last_id = id;
        if let Some(trim) = write.trim {
            trim_log(&mut log, trim);
        }
        self.store(key, Value::Stream(log), None, true, limits, now)?;
        Ok(StreamAdd::Added(id))
    }

    /// How many entries the stream `key` holds — what `XLEN` answers. Copies nothing.
    pub fn stream_len(&mut self, key: &str, now: SystemTime) -> Result<usize, WriteRefusal> {
        Ok(self
            .stream_held(key, now)?
            .map(|log| log.entries.len())
            .unwrap_or(0))
    }

    /// The entries of the stream `key` between `from` and `to`, both inclusive of the ids they
    /// name, at most `count` of them and in reverse id order when `reverse` — what `XRANGE`
    /// and `XREVRANGE` answer.
    pub fn stream_range(
        &mut self,
        key: &str,
        from: Bound,
        to: Bound,
        count: Option<usize>,
        reverse: bool,
        now: SystemTime,
    ) -> Result<Vec<StreamEntry>, WriteRefusal> {
        let Some(log) = self.stream_held(key, now)? else {
            return Ok(Vec::new());
        };
        let (lowest, highest) = (from.id(), to.id());
        let mut selected: Vec<StreamEntry> = log
            .entries
            .iter()
            .filter(|entry| entry.id >= lowest && entry.id <= highest)
            .cloned()
            .collect();
        if reverse {
            selected.reverse();
        }
        if let Some(count) = count {
            selected.truncate(count);
        }
        Ok(selected)
    }

    /// Take the entries `ids` off the stream `key` and answer how many were there to take —
    /// what `XDEL` answers. The stream keeps the last id it handed out, so the next `XADD`
    /// still gets a greater one.
    pub fn stream_remove(
        &mut self,
        key: &str,
        ids: &[StreamId],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut log = match self.stream_held(key, now)? {
            Some(log) => log.clone(),
            None => return Ok(0),
        };
        let before = log.entries.len();
        log.entries.retain(|entry| !ids.contains(&entry.id));
        let removed = before.saturating_sub(log.entries.len());
        if removed > 0 {
            self.store(key, Value::Stream(log), None, true, limits, now)?;
        }
        Ok(removed)
    }

    /// Trim the stream `key` by `trim` and answer how many entries that took off — what
    /// `XTRIM` answers.
    pub fn stream_trim(
        &mut self,
        key: &str,
        trim: TrimBy,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut log = match self.stream_held(key, now)? {
            Some(log) => log.clone(),
            None => return Ok(0),
        };
        let removed = trim_log(&mut log, trim);
        if removed > 0 {
            self.store(key, Value::Stream(log), None, true, limits, now)?;
        }
        Ok(removed)
    }
}

/// Trim `log` by `trim`, answering how many entries came off.
///
/// An entry is taken off the OLD end, because a stream is trimmed by dropping its oldest
/// entries: `MAXLEN` keeps the newest entries, and `MINID` drops every entry below the id it
/// names.
fn trim_log(log: &mut StreamLog, trim: TrimBy) -> usize {
    let before = log.entries.len();
    match trim {
        TrimBy::MaxLength(kept) => {
            let over = before.saturating_sub(kept);
            let newest = log.entries.split_off(over);
            log.entries = newest;
        }
        TrimBy::MinimumId(lowest) => log.entries.retain(|entry| entry.id >= lowest),
    }
    before.saturating_sub(log.entries.len())
}

/// The id the engine itself takes for a new entry: the current millisecond and sequence `0`,
/// or the last id's own millisecond with the next sequence number where the clock has not
/// moved past it.
fn generated_id(last: StreamId, now: SystemTime) -> StreamId {
    let milliseconds = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default();
    if milliseconds > last.milliseconds {
        StreamId {
            milliseconds,
            sequence: 0,
        }
    } else {
        last.next()
    }
}
