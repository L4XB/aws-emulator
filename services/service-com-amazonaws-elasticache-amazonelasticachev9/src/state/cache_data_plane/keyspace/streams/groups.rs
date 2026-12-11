// SPDX-License-Identifier: CC0-1.0

//! The CONSUMER GROUPS a stream carries: the cursor each one reads the log by, the consumers
//! it knows, and the PENDING ENTRIES LIST that makes a delivery at-least-once.
//!
//! A consumer group is the engine's own work-queue over a stream: one cursor shared by every
//! consumer of the group, so an entry is delivered to exactly ONE of them, and a per-entry
//! record of that delivery — who holds it, when it was last handed out and how often
//! ([`PendingEntry`]) — kept until a consumer acknowledges it. That record is what makes the
//! two reads a work queue needs answerable: which entries a consumer still owes
//! (`XPENDING`), and which have been idle long enough that another consumer may take them
//! over (`XCLAIM` / `XAUTOCLAIM`).
//!
//! The group state belongs to the stream it is over, so it lives ON the log
//! ([`StreamLog::groups`]) and is copied, snapshotted and restored with it: a cache restored
//! from a snapshot serves the groups the snapshot captured, with their cursors and their
//! pending lists.
//!
//! # Bounds
//!
//! A group, a consumer and a pending entry are all request-created, so each is accounted for
//! in the bytes the stream occupies ([`ConsumerGroup::bytes`]) and held under the same
//! per-value ceiling ([`super::super::MAX_VALUE_BYTES`]) the entries themselves are: a client
//! cannot grow one key past it by adding groups, consumers or undelivered work either. A
//! pending list cannot be longer than the log it is over, a claim reads at most one entry of
//! the log per DISTINCT id it names, and `XAUTOCLAIM` walks at most
//! [`AUTOCLAIM_ATTEMPTS_PER_ENTRY`] pending entries per entry it is asked to claim and stops
//! once what it would answer with reaches what one reply may carry
//! ([`super::super::MAX_REPLY_BYTES`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use super::super::{HashFieldList, Keyspace, Limits, Value, WriteRefusal, MAX_REPLY_BYTES};
use super::{StreamEntry, StreamId, StreamLog};

/// How many pending entries `XAUTOCLAIM` examines per entry its `COUNT` asks for, which is
/// what bounds its walk when most of the list is below the idle threshold.
const AUTOCLAIM_ATTEMPTS_PER_ENTRY: usize = 10;

/// One consumer group over a stream.
#[derive(Debug, Clone, Default)]
pub struct ConsumerGroup {
    /// The group's cursor: the greatest id ever DELIVERED to one of its consumers. A read of
    /// new entries starts past it, which is what makes one entry go to one consumer.
    pub last_delivered: StreamId,
    /// The consumers the group knows, whether or not each still holds a pending entry: a
    /// consumer is known from the first read it makes, and until the group forgets it.
    pub consumers: BTreeSet<String>,
    /// The group's PENDING ENTRIES LIST in id order: one record per entry delivered and not
    /// yet acknowledged.
    pub pending: BTreeMap<StreamId, PendingEntry>,
}

/// One entry of a group's pending entries list: the delivery a consumer still owes an
/// acknowledgement for.
#[derive(Debug, Clone)]
pub struct PendingEntry {
    /// The consumer that currently holds the entry, which a claim transfers.
    pub consumer: String,
    /// When the entry was last delivered, which is what an idle threshold is measured
    /// against.
    pub delivered_at: SystemTime,
    /// How many times the entry has been delivered, counting the claims that handed it on.
    pub delivery_count: u64,
}

impl ConsumerGroup {
    /// The bytes this group occupies, which the stream's own accounting carries: every
    /// consumer name, and every pending record with the id it is held under.
    pub(super) fn bytes(&self) -> usize {
        let consumers = self
            .consumers
            .iter()
            .map(|name| {
                name.len()
                    .saturating_add(super::super::ELEMENT_OVERHEAD_BYTES)
            })
            .fold(0usize, usize::saturating_add);
        self.pending
            .values()
            .map(|entry| {
                entry
                    .consumer
                    .len()
                    .saturating_add(PENDING_RECORD_BYTES)
                    .saturating_add(super::super::ELEMENT_OVERHEAD_BYTES)
            })
            .fold(consumers, usize::saturating_add)
    }

    /// How long the entry `id` has been idle at `now` — the time since it was last delivered,
    /// which is what a `min-idle-time` selects on. `None` for an id the group holds no
    /// pending record for.
    fn idle(&self, id: &StreamId, now: SystemTime) -> Option<Duration> {
        let entry = self.pending.get(id)?;
        Some(
            now.duration_since(entry.delivered_at)
                .unwrap_or(Duration::ZERO),
        )
    }
}

/// What one pending record carries beside the consumer's name: the id it is held under, the
/// instant of its last delivery and its delivery count.
const PENDING_RECORD_BYTES: usize =
    2 * std::mem::size_of::<u64>() + std::mem::size_of::<SystemTime>() + std::mem::size_of::<u64>();

/// WHERE a group starts reading from, as `XGROUP CREATE` / `XGROUP SETID` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStart {
    /// `$`: the stream's last id, so the group reads only what arrives after it.
    Last,
    /// An id written in full, `0` for the whole log.
    At(StreamId),
}

impl GroupStart {
    /// The cursor this start is over `log`.
    fn cursor(self, log: &StreamLog) -> StreamId {
        match self {
            Self::Last => log.last_id,
            Self::At(id) => id,
        }
    }
}

/// What a `XGROUP CREATE` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupCreation {
    Created,
    /// A group of that name is already there, which is the engine's own `BUSYGROUP` refusal.
    AlreadyExists,
    /// The key holds no stream and the command did not ask for one to be made.
    NoStream,
}

/// The answer to a command that names a group: the group's own answer, or which of the two
/// things it named is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupOutcome<T> {
    /// The key holds no stream.
    NoStream,
    /// The stream holds no group of that name.
    NoGroup,
    Answered(T),
}

/// WHAT a group read asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFrom {
    /// `>`: the entries never delivered to any consumer of the group.
    New,
    /// An id: this consumer's OWN pending entries past it, which is how a consumer re-reads
    /// the history it has not acknowledged.
    History(StreamId),
}

/// One entry a group read or a claim delivers: its id, and the fields the stream still holds
/// under it — `None` for a pending entry whose stream entry has since been deleted or trimmed
/// away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredEntry {
    pub id: StreamId,
    pub fields: Option<HashFieldList>,
}

/// What `XPENDING` answers in its SUMMARY form: how much the group owes, over which ids, and
/// per consumer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PendingSummary {
    pub count: usize,
    /// The lowest and highest pending id, which are absent for a group that owes nothing.
    pub lowest: Option<StreamId>,
    pub highest: Option<StreamId>,
    /// One pair per consumer that holds at least one pending entry, in consumer order.
    pub per_consumer: Vec<(String, usize)>,
}

/// WHICH pending entries `XPENDING`'s extended form reports.
#[derive(Debug, Clone)]
pub struct PendingFilter {
    /// `IDLE <ms>`: report only the entries idle at least this long.
    pub min_idle: Option<Duration>,
    pub lowest: StreamId,
    pub highest: StreamId,
    pub count: usize,
    /// The consumer the report is narrowed to, if the request named one.
    pub consumer: Option<String>,
}

/// One pending entry as `XPENDING`'s extended form reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDetail {
    pub id: StreamId,
    pub consumer: String,
    /// How long since the entry was last delivered, which is what a redelivery decides on.
    pub idle: Duration,
    pub delivery_count: u64,
}

/// WHAT an `XCLAIM` asks for: which entries, how idle they must be, and what the claim leaves
/// on each record it transfers.
#[derive(Debug, Clone)]
pub struct ClaimRequest<'a> {
    pub consumer: &'a str,
    pub min_idle: Duration,
    pub ids: &'a [StreamId],
    /// The instant the claimed entry counts as last delivered at — what `IDLE` and `TIME`
    /// name; `None` leaves it at the moment of the claim.
    pub delivered_at: Option<SystemTime>,
    /// `RETRYCOUNT n`: the delivery count the claim leaves, rather than one more than the
    /// record carried.
    pub retry_count: Option<u64>,
    /// `FORCE`: claim an id the group holds no pending record for, as long as the stream
    /// still holds the entry.
    pub force: bool,
    /// `JUSTID`: answer the ids alone, and leave the delivery count where it was.
    pub just_id: bool,
}

/// WHAT one group read asks for: which group and consumer is reading, what it wants, how much
/// of it, and whether the delivery is recorded as pending at all.
///
/// One value rather than five arguments, so a caller states the read as the request states it
/// rather than as a list of flags whose order it has to remember.
#[derive(Debug, Clone, Copy)]
pub struct GroupRead<'a> {
    pub group: &'a str,
    pub consumer: &'a str,
    pub from: ReadFrom,
    pub count: Option<usize>,
    /// `NOACK`: deliver without recording anything to acknowledge.
    pub no_ack: bool,
}

/// WHAT one `XAUTOCLAIM` asks for: which group's pending list to walk, from where, how idle a
/// record must be to be taken over, and who takes it.
#[derive(Debug, Clone, Copy)]
pub struct AutoClaimRequest<'a> {
    pub group: &'a str,
    pub consumer: &'a str,
    pub min_idle: Duration,
    /// Where the walk over the pending list starts, which is the cursor a previous call
    /// answered.
    pub start: StreamId,
    pub count: usize,
    /// `JUSTID`: answer the ids alone, and leave each delivery count where it was.
    pub just_id: bool,
}

/// What one `XAUTOCLAIM` did: where a further call resumes, what it claimed, and the pending
/// ids it dropped because the stream no longer holds their entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoClaim {
    /// The id a further call resumes the scan at — `0-0` once the whole pending list has been
    /// walked.
    pub cursor: StreamId,
    pub claimed: Vec<DeliveredEntry>,
    pub deleted: Vec<StreamId>,
}

impl Keyspace {
    /// Make the consumer group `group` over the stream `key`, reading from `from`.
    ///
    /// `make_stream` is `MKSTREAM`: it makes the empty stream a group can be created over
    /// where the key holds none.
    pub fn stream_group_create(
        &mut self,
        key: &str,
        group: &str,
        from: GroupStart,
        make_stream: bool,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupCreation, WriteRefusal> {
        let held = self.stream_held(key, now)?.cloned();
        let mut log = match held {
            Some(log) => log,
            None if make_stream => StreamLog::default(),
            None => return Ok(GroupCreation::NoStream),
        };
        if log.groups.contains_key(group) {
            return Ok(GroupCreation::AlreadyExists);
        }
        let last_delivered = from.cursor(&log);
        log.groups.insert(
            group.to_string(),
            ConsumerGroup {
                last_delivered,
                ..ConsumerGroup::default()
            },
        );
        self.store(key, Value::Stream(log), None, true, limits, now)?;
        Ok(GroupCreation::Created)
    }

    /// The stream `key` holds, handed to `change` to read and change, and stored back when
    /// `change` reports it changed something. `None` for a key that holds no stream.
    ///
    /// The one write path of every command below, so a group change goes through the same
    /// room-making and the same per-value ceiling an `XADD` does.
    fn change_stream<T>(
        &mut self,
        key: &str,
        limits: &Limits,
        now: SystemTime,
        change: impl FnOnce(&mut StreamLog) -> (T, bool),
    ) -> Result<Option<T>, WriteRefusal> {
        let Some(mut log) = self.stream_held(key, now)?.cloned() else {
            return Ok(None);
        };
        let (answered, changed) = change(&mut log);
        if changed {
            self.store(key, Value::Stream(log), None, true, limits, now)?;
        }
        Ok(Some(answered))
    }

    /// Take the group `group` off the stream `key`, answering whether it was there to take —
    /// `None` for a key that holds no stream.
    pub fn stream_group_destroy(
        &mut self,
        key: &str,
        group: &str,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<Option<bool>, WriteRefusal> {
        self.change_stream(key, limits, now, |log| {
            let removed = log.groups.remove(group).is_some();
            (removed, removed)
        })
    }

    /// Move the group's cursor to `from`, so its next read of new entries starts there.
    pub fn stream_group_set_id(
        &mut self,
        key: &str,
        group: &str,
        from: GroupStart,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<()>, WriteRefusal> {
        self.in_group(key, group, limits, now, |log, group| {
            let cursor = from.cursor(log);
            let Some(held) = log.groups.get_mut(group) else {
                return ((), false);
            };
            held.last_delivered = cursor;
            ((), true)
        })
    }

    /// The group `group` of the stream `key`, handed to `change`, with the two absences a
    /// command that names a group has to answer for reported rather than guessed at.
    fn in_group<T>(
        &mut self,
        key: &str,
        group: &str,
        limits: &Limits,
        now: SystemTime,
        change: impl FnOnce(&mut StreamLog, &str) -> (T, bool),
    ) -> Result<GroupOutcome<T>, WriteRefusal> {
        let answered = self.change_stream(key, limits, now, |log| {
            if !log.groups.contains_key(group) {
                return (None, false);
            }
            let (answered, changed) = change(log, group);
            (Some(answered), changed)
        })?;
        Ok(match answered {
            None => GroupOutcome::NoStream,
            Some(None) => GroupOutcome::NoGroup,
            Some(Some(answered)) => GroupOutcome::Answered(answered),
        })
    }

    /// Make the consumer `consumer` known to the group, answering whether it was new.
    pub fn stream_group_consumer_create(
        &mut self,
        key: &str,
        group: &str,
        consumer: &str,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<bool>, WriteRefusal> {
        self.in_group(key, group, limits, now, |log, group| {
            let Some(held) = log.groups.get_mut(group) else {
                return (false, false);
            };
            let created = held.consumers.insert(consumer.to_string());
            (created, created)
        })
    }

    /// Forget the consumer `consumer`, answering how many pending entries it still held —
    /// which the group forgets with it, so nobody owes them.
    pub fn stream_group_consumer_delete(
        &mut self,
        key: &str,
        group: &str,
        consumer: &str,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<usize>, WriteRefusal> {
        self.in_group(key, group, limits, now, |log, group| {
            let Some(held) = log.groups.get_mut(group) else {
                return (0, false);
            };
            let known = held.consumers.remove(consumer);
            let owed: Vec<StreamId> = held
                .pending
                .iter()
                .filter(|(_, entry)| entry.consumer == consumer)
                .map(|(id, _)| *id)
                .collect();
            for id in &owed {
                held.pending.remove(id);
            }
            (owed.len(), known || !owed.is_empty())
        })
    }

    /// Deliver entries of the stream `key` as `read` asks for.
    ///
    /// A delivery of NEW entries moves the group's cursor past them and records each in the
    /// pending list, so the next read of the group — by this consumer or another — starts
    /// after them: that is what makes one entry go to exactly one consumer.
    pub fn stream_group_read(
        &mut self,
        key: &str,
        read: &GroupRead<'_>,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<Vec<DeliveredEntry>>, WriteRefusal> {
        let consumer = read.consumer;
        self.in_group(key, read.group, limits, now, |log, group| {
            // The entries and the groups are two fields of one log, so the delivery reads the
            // one while it changes the other without copying either.
            let entries = &log.entries;
            let Some(held) = log.groups.get_mut(group) else {
                return (Vec::new(), false);
            };
            // A consumer is known from the first read it makes, which is what lets a group
            // report the consumers that have ever read it.
            let mut changed = held.consumers.insert(consumer.to_string());
            let delivered = match read.from {
                ReadFrom::New => {
                    let selected: Vec<&StreamEntry> = entries
                        .iter()
                        .filter(|entry| entry.id > held.last_delivered)
                        .take(read.count.unwrap_or(usize::MAX))
                        .collect();
                    for entry in &selected {
                        held.last_delivered = entry.id;
                        if !read.no_ack {
                            // A delivery of an id the group is ALREADY owed for — which a
                            // cursor moved back by `XGROUP SETID` can produce — is one more
                            // delivery of that entry, not its first: the record is handed to
                            // this consumer and its count grows, rather than starting over.
                            match held.pending.get_mut(&entry.id) {
                                Some(owed) => {
                                    owed.consumer = consumer.to_string();
                                    owed.delivered_at = now;
                                    owed.delivery_count = owed.delivery_count.saturating_add(1);
                                }
                                None => {
                                    held.pending.insert(
                                        entry.id,
                                        PendingEntry {
                                            consumer: consumer.to_string(),
                                            delivered_at: now,
                                            delivery_count: 1,
                                        },
                                    );
                                }
                            }
                        }
                        changed = true;
                    }
                    selected
                        .into_iter()
                        .map(|entry| DeliveredEntry {
                            id: entry.id,
                            fields: Some(entry.fields.clone()),
                        })
                        .collect()
                }
                // The consumer's own history: the pending entries it still owes past the id
                // the read named, each answered with what the stream still holds for it.
                ReadFrom::History(after) => held
                    .pending
                    .iter()
                    .filter(|(id, entry)| **id > after && entry.consumer == consumer)
                    .take(read.count.unwrap_or(usize::MAX))
                    .map(|(id, _)| DeliveredEntry {
                        id: *id,
                        fields: fields_of(entries, id),
                    })
                    .collect(),
            };
            (delivered, changed)
        })
    }

    /// Acknowledge `ids` for the group, answering how many of them it really held pending.
    ///
    /// A key or a group that is not there owes nothing, so this answers zero for one rather
    /// than refusing: that is the engine's own answer for an acknowledgement of work no group
    /// is tracking.
    pub fn stream_group_ack(
        &mut self,
        key: &str,
        group: &str,
        ids: &[StreamId],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let outcome = self.in_group(key, group, limits, now, |log, group| {
            let Some(held) = log.groups.get_mut(group) else {
                return (0usize, false);
            };
            let acknowledged = ids
                .iter()
                .filter(|id| held.pending.remove(id).is_some())
                .count();
            (acknowledged, acknowledged > 0)
        })?;
        Ok(match outcome {
            GroupOutcome::Answered(acknowledged) => acknowledged,
            GroupOutcome::NoStream | GroupOutcome::NoGroup => 0,
        })
    }

    /// What the group owes, summarised: how many entries, over which ids, and per consumer.
    pub fn stream_group_pending(
        &mut self,
        key: &str,
        group: &str,
        now: SystemTime,
    ) -> Result<GroupOutcome<PendingSummary>, WriteRefusal> {
        self.read_group(key, group, now, |held| {
            let mut per_consumer: BTreeMap<String, usize> = BTreeMap::new();
            for entry in held.pending.values() {
                *per_consumer.entry(entry.consumer.clone()).or_default() += 1;
            }
            PendingSummary {
                count: held.pending.len(),
                lowest: held.pending.keys().next().copied(),
                highest: held.pending.keys().next_back().copied(),
                per_consumer: per_consumer.into_iter().collect(),
            }
        })
    }

    /// The pending entries `filter` selects, each with the idle time and delivery count its
    /// record carries.
    pub fn stream_group_pending_entries(
        &mut self,
        key: &str,
        group: &str,
        filter: &PendingFilter,
        now: SystemTime,
    ) -> Result<GroupOutcome<Vec<PendingDetail>>, WriteRefusal> {
        self.read_group(key, group, now, |held| {
            held.pending
                .iter()
                .filter(|(id, entry)| {
                    **id >= filter.lowest
                        && **id <= filter.highest
                        && filter
                            .consumer
                            .as_ref()
                            .is_none_or(|named| *named == entry.consumer)
                })
                .filter(|(id, _)| {
                    filter.min_idle.is_none_or(|least| {
                        held.idle(id, now).unwrap_or(Duration::ZERO) >= least
                    })
                })
                .take(filter.count)
                .map(|(id, entry)| PendingDetail {
                    id: *id,
                    consumer: entry.consumer.clone(),
                    idle: held.idle(id, now).unwrap_or(Duration::ZERO),
                    delivery_count: entry.delivery_count,
                })
                .collect()
        })
    }

    /// The group `group` of the stream `key`, READ by `report` — the reporting half of
    /// [`Keyspace::in_group`], which writes nothing.
    fn read_group<T>(
        &mut self,
        key: &str,
        group: &str,
        now: SystemTime,
        report: impl FnOnce(&ConsumerGroup) -> T,
    ) -> Result<GroupOutcome<T>, WriteRefusal> {
        let Some(log) = self.stream_held(key, now)? else {
            return Ok(GroupOutcome::NoStream);
        };
        let Some(held) = log.groups.get(group) else {
            return Ok(GroupOutcome::NoGroup);
        };
        Ok(GroupOutcome::Answered(report(held)))
    }

    /// Transfer the pending entries `request` names to its consumer, as far as each is idle
    /// enough — what `XCLAIM` does.
    ///
    /// An id the stream no longer holds an entry for is dropped from the pending list rather
    /// than transferred: nobody can act on an entry that is gone, so no consumer is left
    /// owing it.
    pub fn stream_group_claim(
        &mut self,
        key: &str,
        group: &str,
        request: &ClaimRequest<'_>,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<Vec<DeliveredEntry>>, WriteRefusal> {
        self.in_group(key, group, limits, now, |log, group| {
            let entries = &log.entries;
            let Some(held) = log.groups.get_mut(group) else {
                return (Vec::new(), false);
            };
            let mut changed = held.consumers.insert(request.consumer.to_string());
            // A command may name the same id more than once, and a claim of one id is the
            // same work however often it is named, so the ids are reduced to the DISTINCT
            // ones before anything is read or copied for them — which is what bounds this
            // command: at most one entry of the log is copied per distinct id, so the answer
            // is bounded by the log itself, and the log is held under the per-value ceiling
            // ([`super::super::MAX_VALUE_BYTES`]) rather than by what the request wrote.
            let mut asked = BTreeSet::new();
            let distinct: Vec<StreamId> = request
                .ids
                .iter()
                .copied()
                .filter(|id| asked.insert(*id))
                .collect();
            let mut claimed = Vec::new();
            for id in &distinct {
                // Looked up ONCE per id, because the lookup below bisects the log and the
                // two questions asked of it — whether the stream still holds the entry, and
                // what it holds — are one reading of it.
                let fields = fields_of(entries, id);
                // `FORCE` claims an id the group is not tracking, as long as the stream
                // really holds the entry: that is how a client takes over work the group
                // lost the record of.
                if !held.pending.contains_key(id) {
                    if !request.force || fields.is_none() {
                        continue;
                    }
                    held.pending.insert(
                        *id,
                        PendingEntry {
                            consumer: request.consumer.to_string(),
                            delivered_at: now,
                            delivery_count: 0,
                        },
                    );
                    changed = true;
                }
                if held.idle(id, now).unwrap_or(Duration::ZERO) < request.min_idle {
                    continue;
                }
                let Some(fields) = fields else {
                    held.pending.remove(id);
                    changed = true;
                    continue;
                };
                let Some(entry) = held.pending.get_mut(id) else {
                    continue;
                };
                entry.consumer = request.consumer.to_string();
                entry.delivered_at = request.delivered_at.unwrap_or(now);
                entry.delivery_count = claimed_delivery_count(entry.delivery_count, request);
                changed = true;
                claimed.push(DeliveredEntry {
                    id: *id,
                    fields: Some(fields),
                });
            }
            (claimed, changed)
        })
    }

    /// Transfer the pending entries `request` selects — those idle at least its `min_idle`,
    /// from its `start` onwards and at most its `count` of them — to its consumer, which is
    /// what `XAUTOCLAIM` does.
    ///
    /// Answers where a further call resumes (`0-0` once the whole list has been walked), what
    /// it claimed, and the pending ids it dropped because the stream no longer holds their
    /// entries.
    pub fn stream_group_autoclaim(
        &mut self,
        key: &str,
        request: &AutoClaimRequest<'_>,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<GroupOutcome<AutoClaim>, WriteRefusal> {
        let consumer = request.consumer;
        let count = request.count;
        self.in_group(key, request.group, limits, now, |log, group| {
            let entries = &log.entries;
            let Some(held) = log.groups.get_mut(group) else {
                return (
                    AutoClaim {
                        cursor: StreamId::default(),
                        claimed: Vec::new(),
                        deleted: Vec::new(),
                    },
                    false,
                );
            };
            let mut changed = held.consumers.insert(consumer.to_string());
            let candidates: Vec<StreamId> = held
                .pending
                .keys()
                .filter(|id| **id >= request.start)
                .copied()
                .collect();
            let attempts = count.saturating_mul(AUTOCLAIM_ATTEMPTS_PER_ENTRY);
            let mut claimed = Vec::new();
            let mut deleted = Vec::new();
            let mut carried = 0usize;
            let mut cursor = StreamId::default();
            for (walked, id) in candidates.into_iter().enumerate() {
                // What the answer carries, accumulated as the walk goes: a claim that would
                // answer with more than one reply may hold stops at the entry it reached and
                // hands the client the cursor to resume at, rather than building an answer
                // this process would have to hold whole.
                if claimed.len() >= count || walked >= attempts || carried > MAX_REPLY_BYTES {
                    // Where a further call picks the scan up: the entry this one stopped at.
                    cursor = id;
                    break;
                }
                if held.idle(&id, now).unwrap_or(Duration::ZERO) < request.min_idle {
                    continue;
                }
                let Some(fields) = fields_of(entries, &id) else {
                    held.pending.remove(&id);
                    deleted.push(id);
                    changed = true;
                    continue;
                };
                let Some(entry) = held.pending.get_mut(&id) else {
                    continue;
                };
                entry.consumer = consumer.to_string();
                entry.delivered_at = now;
                entry.delivery_count = match request.just_id {
                    true => entry.delivery_count,
                    false => entry.delivery_count.saturating_add(1),
                };
                changed = true;
                carried = carried.saturating_add(
                    fields
                        .iter()
                        .map(|(field, value)| field.len().saturating_add(value.len()))
                        .fold(0usize, usize::saturating_add),
                );
                claimed.push(DeliveredEntry {
                    id,
                    fields: Some(fields),
                });
            }
            (
                AutoClaim {
                    cursor,
                    claimed,
                    deleted,
                },
                changed,
            )
        })
    }
}

/// The delivery count a claim leaves on a record that carried `held`: the count the request
/// names, the count as it stands where the request asks for the ids ALONE, and otherwise one
/// more — because a claim is a delivery.
fn claimed_delivery_count(held: u64, request: &ClaimRequest<'_>) -> u64 {
    match (request.retry_count, request.just_id) {
        (Some(asked), _) => asked,
        (None, true) => held,
        (None, false) => held.saturating_add(1),
    }
}

/// The fields `entries` still holds under `id`, or `None` for an entry that has been deleted
/// or trimmed away since it was delivered.
///
/// The log is BISECTED rather than walked: its entries are in id order, so a lookup costs the
/// logarithm of its length and a command naming many ids cannot multiply into a walk of the
/// whole log per id.
fn fields_of(entries: &[StreamEntry], id: &StreamId) -> Option<HashFieldList> {
    let found = entries.binary_search_by(|entry| entry.id.cmp(id)).ok()?;
    entries.get(found).map(|entry| entry.fields.clone())
}
