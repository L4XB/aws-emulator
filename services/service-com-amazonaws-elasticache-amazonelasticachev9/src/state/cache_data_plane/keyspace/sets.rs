// SPDX-License-Identifier: CC0-1.0

//! The SET a key holds, and the reads and writes the `S*` command family makes over it.
//!
//! A set holds each of its members ONCE however often it is added, which is what makes
//! `SADD` answer how many members were new and `SCARD` the count of distinct members. The
//! members are held in member order, so a walk over one set is deterministic and the set
//! algebra over several of them is too — the engine promises no order here, and a
//! deterministic one is what keeps a test over this emulator from being flaky.
//!
//! Everything a command needs of the type lives here; [`super::Keyspace`] holds the key, its
//! expiry and the accounting, so a set write goes through the same room-making and the same
//! per-value ceiling every other write does.
//!
//! # Bounds
//!
//! A set is ONE value, so the whole of it is held under the per-value ceiling
//! ([`super::MAX_VALUE_BYTES`]), and the answer to a command that reads a whole set is
//! bounded by that same ceiling. A set left with no member at all is a key the keyspace no
//! longer holds, as the engine's is.

use std::collections::BTreeSet;
use std::time::SystemTime;

use super::{Keyspace, Limits, Value, WriteRefusal};

/// The members of one set, in member order.
pub type SetMembers = BTreeSet<Vec<u8>>;

impl Keyspace {
    /// The SET `key` holds, BORROWED, refusing a key that holds another type: the read a
    /// command that asks about one member takes, so it copies nothing of the set.
    fn set_held(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Option<&SetMembers>, WriteRefusal> {
        match self.read_held(key, now) {
            Some(Value::Set(members)) => Ok(Some(members)),
            Some(_other) => Err(WriteRefusal::WrongType),
            None => Ok(None),
        }
    }

    /// The SET `key` holds as an owned set, refusing a key that holds another type and
    /// answering an empty set for a key that holds nothing: the read a command that REWRITES
    /// the set takes.
    fn set_of(&mut self, key: &str, now: SystemTime) -> Result<SetMembers, WriteRefusal> {
        Ok(self.set_held(key, now)?.cloned().unwrap_or_default())
    }

    /// Store `members` as the set under `key`, keeping the life the key had — and taking the
    /// key away when the write left no member at all, as the engine does.
    fn store_set(
        &mut self,
        key: &str,
        members: SetMembers,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<(), WriteRefusal> {
        if members.is_empty() {
            self.remove(key, now);
            return Ok(());
        }
        self.store(key, Value::Set(members), None, true, limits, now)
    }

    /// Add `members` to the set `key`, creating the set where the key holds nothing, and hand
    /// back how many of them were NOT already there — what `SADD` answers, which is why a
    /// member named twice in one command counts once.
    pub fn set_add(
        &mut self,
        key: &str,
        members: &[Vec<u8>],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut held = self.set_of(key, now)?;
        let mut added = 0usize;
        for member in members {
            if held.insert(member.clone()) {
                added = added.saturating_add(1);
            }
        }
        self.store_set(key, held, limits, now)?;
        Ok(added)
    }

    /// Take `members` off the set `key` and hand back how many were there to take — what
    /// `SREM` answers.
    pub fn set_remove(
        &mut self,
        key: &str,
        members: &[Vec<u8>],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut held = match self.set_held(key, now)? {
            Some(held) => held.clone(),
            None => return Ok(0),
        };
        let mut removed = 0usize;
        for member in members {
            if held.remove(member) {
                removed = removed.saturating_add(1);
            }
        }
        if removed > 0 {
            self.store_set(key, held, limits, now)?;
        }
        Ok(removed)
    }

    /// How many members the set `key` holds — what `SCARD` answers. Copies nothing.
    pub fn set_card(&mut self, key: &str, now: SystemTime) -> Result<usize, WriteRefusal> {
        Ok(self.set_held(key, now)?.map(SetMembers::len).unwrap_or(0))
    }

    /// Whether `member` is in the set `key` — what `SISMEMBER` answers. Copies nothing.
    pub fn set_contains(
        &mut self,
        key: &str,
        member: &[u8],
        now: SystemTime,
    ) -> Result<bool, WriteRefusal> {
        Ok(self
            .set_held(key, now)?
            .is_some_and(|held| held.contains(member)))
    }

    /// The members the set `key` holds, in member order — what `SMEMBERS` answers and what the
    /// set algebra reads each of its operands as.
    pub fn set_members(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Vec<Vec<u8>>, WriteRefusal> {
        Ok(self
            .set_held(key, now)?
            .map(|held| held.iter().cloned().collect())
            .unwrap_or_default())
    }

    /// Take up to `count` members off the set `key` — `SPOP` — and hand back the ones taken.
    ///
    /// The engine takes members a caller cannot predict; which ones this emulator takes is its
    /// own order's first, deterministic for the same reason the eviction candidates are.
    pub fn set_pop(
        &mut self,
        key: &str,
        count: usize,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<Vec<Vec<u8>>, WriteRefusal> {
        let mut held = match self.set_held(key, now)? {
            Some(held) => held.clone(),
            None => return Ok(Vec::new()),
        };
        let taken: Vec<Vec<u8>> = held.iter().take(count).cloned().collect();
        for member in &taken {
            held.remove(member);
        }
        if !taken.is_empty() {
            self.store_set(key, held, limits, now)?;
        }
        Ok(taken)
    }
}

/// The members `SRANDMEMBER` answers of the set `members` for the count `count` as a client
/// wrote it.
///
/// The members `SRANDMEMBER` answers of the set `members` for the count `count` as a client
/// wrote it, or the refusal when the count asks for more than one reply may carry.
///
/// A positive count answers DISTINCT members, at most as many as the set holds; a negative one
/// answers that many members and may repeat one, which is the engine's own reading of the
/// sign. Which members those are is this emulator's own order, as [`Keyspace::set_pop`]'s are.
///
/// A count that repeats members is not bounded by the set, so it is bounded HERE, before
/// anything is allocated: a count past [`MAX_RANDOM_MEMBERS`], and one whose answer would
/// carry more than [`super::MAX_REPLY_BYTES`], are refused
/// ([`WriteRefusal::ReplyTooLarge`]) rather than served — so one short request cannot ask this
/// process to hold an answer of a size the request itself chose.
pub fn random_members(members: &[Vec<u8>], count: i64) -> Result<Vec<Vec<u8>>, WriteRefusal> {
    if members.is_empty() {
        return Ok(Vec::new());
    }
    if count >= 0 {
        // Distinct members: the set's own length bounds the answer whatever the count is.
        let wanted = usize::try_from(count).unwrap_or(usize::MAX);
        return Ok(members.iter().take(wanted).cloned().collect());
    }
    let wanted = usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX);
    if wanted > MAX_RANDOM_MEMBERS {
        return Err(WriteRefusal::ReplyTooLarge);
    }
    let mut carried = 0usize;
    for position in 0..wanted {
        carried = carried.saturating_add(members[position % members.len()].len());
        if carried > super::MAX_REPLY_BYTES {
            return Err(WriteRefusal::ReplyTooLarge);
        }
    }
    Ok((0..wanted)
        .map(|position| members[position % members.len()].clone())
        .collect())
}

/// How many members one `SRANDMEMBER` may answer, bounding the COUNT of its reply as
/// [`super::MAX_REPLY_BYTES`] bounds the size: a count may repeat a member, and a member that
/// carries no bytes at all would otherwise leave the size ceiling alone however many copies
/// were asked for. It is the keyspace's own key ceiling ([`super::MAX_KEYS`]), which is the
/// most elements anything else here answers.
pub const MAX_RANDOM_MEMBERS: usize = super::MAX_KEYS;
