// SPDX-License-Identifier: CC0-1.0

//! The SORTED SET a key holds, and the reads and writes the `Z*` command family makes over
//! it.
//!
//! A sorted set holds each member once, like a set, and gives each one a SCORE — a floating
//! point number, which may be an infinity. The order a sorted set is read in is the score
//! order, ties broken by the member itself ([`Keyspace::sorted_ranked`]), which is what gives
//! every member a rank and what makes a range over scores or over ranks well defined.
//!
//! Everything a command needs of the type lives here; [`super::Keyspace`] holds the key, its
//! expiry and the accounting, so a sorted-set write goes through the same room-making and the
//! same per-value ceiling every other write does.
//!
//! # Bounds
//!
//! A sorted set is ONE value, so the whole of it is held under the per-value ceiling
//! ([`super::MAX_VALUE_BYTES`]), and a read of the whole of it is bounded by that same
//! ceiling. A sorted set left with no member at all is a key the keyspace no longer holds, as
//! the engine's is.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{Keyspace, Limits, Value, WriteRefusal};

/// The members of one sorted set and the score each carries, in member order — the order the
/// MAP holds them in, which is not the order they are read in ([`Keyspace::sorted_ranked`]).
pub type SortedSetMembers = BTreeMap<Vec<u8>, f64>;

/// The conditions and the mode an `ZADD` carries: which members it may write, whether it
/// answers the members it CHANGED rather than the ones it added, and whether it increments a
/// score rather than setting it.
#[derive(Debug, Clone, Copy, Default)]
pub struct AddOptions {
    /// `NX`: write only members the set does not carry.
    pub only_absent: bool,
    /// `XX`: write only members it already carries.
    pub only_present: bool,
    /// `GT` / `LT`: write a new score only when it is greater / less than the one held.
    pub greater: bool,
    pub less: bool,
    /// `CH`: answer how many members were added OR had their score changed.
    pub changed: bool,
    /// `INCR`: add the score to the one held rather than replacing it, and answer the score
    /// afterwards.
    pub increment: bool,
}

/// What an `ZADD` answers: a count of members, or the score of the one member an `INCR` form
/// wrote — `None` where its own condition kept it from writing at all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortedAdd {
    Counted(usize),
    Incremented(Option<f64>),
}

impl Keyspace {
    /// The SORTED SET `key` holds, BORROWED, refusing a key that holds another type.
    fn sorted_held(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Option<&SortedSetMembers>, WriteRefusal> {
        match self.read_held(key, now) {
            Some(Value::SortedSet(members)) => Ok(Some(members)),
            Some(_other) => Err(WriteRefusal::WrongType),
            None => Ok(None),
        }
    }

    /// The SORTED SET `key` holds as an owned map, refusing a key that holds another type and
    /// answering an empty one for a key that holds nothing.
    fn sorted_of(&mut self, key: &str, now: SystemTime) -> Result<SortedSetMembers, WriteRefusal> {
        Ok(self.sorted_held(key, now)?.cloned().unwrap_or_default())
    }

    /// Store `members` as the sorted set under `key`, keeping the life the key had — and
    /// taking the key away when the write left no member at all.
    fn store_sorted(
        &mut self,
        key: &str,
        members: SortedSetMembers,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<(), WriteRefusal> {
        if members.is_empty() {
            self.remove(key, now);
            return Ok(());
        }
        self.store(key, Value::SortedSet(members), None, true, limits, now)
    }

    /// Give each of `scored` its score in the sorted set `key`, under `options`, and answer
    /// what the command the options came from answers.
    ///
    /// A score that is not a number at all is refused before this is reached; a sum that is
    /// not a number ([`WriteRefusal::NotFinite`]) is refused here, as the engine refuses an
    /// increment whose result would be a NaN.
    pub fn sorted_add(
        &mut self,
        key: &str,
        scored: &[(f64, Vec<u8>)],
        options: AddOptions,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<SortedAdd, WriteRefusal> {
        let mut held = self.sorted_of(key, now)?;
        let mut added = 0usize;
        let mut changed = 0usize;
        let mut incremented = None;
        for (score, member) in scored {
            let present = held.get(member).copied();
            if options.only_absent && present.is_some()
                || options.only_present && present.is_none()
            {
                continue;
            }
            let written = match (options.increment, present) {
                (true, Some(held_score)) => {
                    let total = held_score + score;
                    if total.is_nan() {
                        return Err(WriteRefusal::NotFinite);
                    }
                    total
                }
                _not_incremented => *score,
            };
            // `GT` and `LT` only ever move a score the way they name, and never block a member
            // the set does not carry yet.
            if let Some(held_score) = present {
                if options.greater && written <= held_score
                    || options.less && written >= held_score
                {
                    // The member keeps the score it had, and an `INCR` form that was kept
                    // from writing answers nothing at all.
                    continue;
                }
            }
            match present {
                None => added = added.saturating_add(1),
                Some(held_score) if held_score != written => changed = changed.saturating_add(1),
                Some(_unchanged) => {}
            }
            held.insert(member.clone(), written);
            incremented = Some(written);
        }
        self.store_sorted(key, held, limits, now)?;
        if options.increment {
            return Ok(SortedAdd::Incremented(incremented));
        }
        Ok(SortedAdd::Counted(match options.changed {
            true => added.saturating_add(changed),
            false => added,
        }))
    }

    /// Add `increment` to the score of `member` in the sorted set `key` and answer the score
    /// afterwards — what `ZINCRBY` answers. A member the set does not carry starts at 0.
    pub fn sorted_increment(
        &mut self,
        key: &str,
        increment: f64,
        member: &[u8],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<f64, WriteRefusal> {
        let mut held = self.sorted_of(key, now)?;
        let total = held.get(member).copied().unwrap_or(0.0) + increment;
        if total.is_nan() {
            return Err(WriteRefusal::NotFinite);
        }
        held.insert(member.to_vec(), total);
        self.store_sorted(key, held, limits, now)?;
        Ok(total)
    }

    /// The score `member` carries in the sorted set `key`, or `None` where the set or the
    /// member is not there — what `ZSCORE` answers.
    pub fn sorted_score(
        &mut self,
        key: &str,
        member: &[u8],
        now: SystemTime,
    ) -> Result<Option<f64>, WriteRefusal> {
        Ok(self
            .sorted_held(key, now)?
            .and_then(|held| held.get(member).copied()))
    }

    /// How many members the sorted set `key` holds — what `ZCARD` answers. Copies nothing.
    pub fn sorted_card(&mut self, key: &str, now: SystemTime) -> Result<usize, WriteRefusal> {
        Ok(self
            .sorted_held(key, now)?
            .map(SortedSetMembers::len)
            .unwrap_or(0))
    }

    /// The members of the sorted set `key` in the order it is READ in: by score, ties broken
    /// by the member itself — which is the order every rank, range and rank-range is over.
    pub fn sorted_ranked(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Vec<(Vec<u8>, f64)>, WriteRefusal> {
        let Some(held) = self.sorted_held(key, now)? else {
            return Ok(Vec::new());
        };
        let mut ranked: Vec<(Vec<u8>, f64)> = held
            .iter()
            .map(|(member, score)| (member.clone(), *score))
            .collect();
        ranked.sort_by(|(left_member, left_score), (right_member, right_score)| {
            left_score
                .total_cmp(right_score)
                .then_with(|| left_member.cmp(right_member))
        });
        Ok(ranked)
    }

    /// Take `members` off the sorted set `key` and answer how many were there to take — what
    /// `ZREM` answers, and what the rank and score range removals go through.
    pub fn sorted_remove(
        &mut self,
        key: &str,
        members: &[Vec<u8>],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut held = match self.sorted_held(key, now)? {
            Some(held) => held.clone(),
            None => return Ok(0),
        };
        let mut removed = 0usize;
        for member in members {
            if held.remove(member).is_some() {
                removed = removed.saturating_add(1);
            }
        }
        if removed > 0 {
            self.store_sorted(key, held, limits, now)?;
        }
        Ok(removed)
    }
}

/// One end of a score range a `*BYSCORE` command takes: the score, and whether the bound
/// itself is in the range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreBound {
    pub score: f64,
    pub inclusive: bool,
}

impl ScoreBound {
    /// Whether `score` is on the admitted side of this bound, as the LOWER end of a range.
    pub fn admits_above(&self, score: f64) -> bool {
        match self.inclusive {
            true => score >= self.score,
            false => score > self.score,
        }
    }

    /// Whether `score` is on the admitted side of this bound, as the UPPER end of a range.
    pub fn admits_below(&self, score: f64) -> bool {
        match self.inclusive {
            true => score <= self.score,
            false => score < self.score,
        }
    }
}

/// The score bound the bytes `written` are: a number, an infinity (`+inf` / `-inf`), either
/// with a leading `(` making the bound exclusive — or `None` for bytes that are no score at
/// all.
pub fn score_bound(written: &[u8]) -> Option<ScoreBound> {
    let (inclusive, written) = match written.split_first() {
        Some((b'(', rest)) => (false, rest),
        _inclusive => (true, written),
    };
    Some(ScoreBound {
        score: score(written)?,
        inclusive,
    })
}

/// The score the bytes `written` are: a finite number or an infinity, as a sorted set's scores
/// are written. Not a NaN, which no score may be.
pub fn score(written: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(written).ok()?.trim();
    let parsed = match text.to_ascii_lowercase().as_str() {
        "inf" | "+inf" | "infinity" | "+infinity" => f64::INFINITY,
        "-inf" | "-infinity" => f64::NEG_INFINITY,
        _number => text.parse::<f64>().ok()?,
    };
    match parsed.is_nan() {
        true => None,
        false => Some(parsed),
    }
}

/// The score `score` as the engine renders one in a reply: its decimal expansion with the
/// trailing zeros taken off, and `inf` / `-inf` for the infinities.
pub fn rendered_score(score: f64) -> String {
    if score.is_infinite() {
        return match score.is_sign_negative() {
            true => "-inf".to_string(),
            false => "inf".to_string(),
        };
    }
    super::rendered_float(score)
}
