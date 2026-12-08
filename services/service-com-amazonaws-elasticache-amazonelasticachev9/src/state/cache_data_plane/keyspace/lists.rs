// SPDX-License-Identifier: CC0-1.0

//! The LIST a key holds, and the reads and writes the `L*` / `R*` command family makes over
//! it.
//!
//! A list is an ordered sequence of string elements with two ends: the HEAD the `L*` commands
//! work on and the TAIL the `R*` ones do. The order is the one the pushes put the elements in
//! — nothing here sorts a list — so what a range read answers is the order a client wrote,
//! which is what makes a list a queue.
//!
//! Everything a command needs of the type lives here; [`super::Keyspace`] holds the key, its
//! expiry and the accounting, so a list write goes through the same room-making and the same
//! per-value ceiling every other write does.
//!
//! # Bounds
//!
//! A list is ONE value, so the whole of it is held under the per-value ceiling
//! ([`super::MAX_VALUE_BYTES`]): a key cannot be grown past it one push at a time, and a read
//! of a whole list is bounded by the same ceiling. A list left with no element at all is a key
//! the keyspace no longer holds, as the engine's is.

use std::collections::VecDeque;
use std::time::SystemTime;

use super::{Keyspace, Limits, Value, WriteRefusal};

/// The elements of one list, from its head to its tail.
pub type ListElements = VecDeque<Vec<u8>>;

/// Which END of a list a command works on: the head the `L*` commands take and the tail the
/// `R*` ones do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Head,
    Tail,
}

/// What a write that addresses ONE index of a list did — `LSET`, whose two refusals are the
/// engine's own: a key that holds no list at all, and an index outside the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListSet {
    Done,
    NoSuchKey,
    IndexOutOfRange,
}

/// What an insertion next to a PIVOT element did — `LINSERT`, which answers the length
/// afterwards, that the pivot was not there, or that the key holds no list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListInsert {
    Length(usize),
    NoSuchPivot,
    NoSuchKey,
}

impl Keyspace {
    /// The LIST `key` holds, BORROWED, refusing a key that holds another type: the read a
    /// command that looks at one element takes, so it copies that element alone rather than
    /// the whole list.
    fn list_held(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Result<Option<&ListElements>, WriteRefusal> {
        match self.read_held(key, now) {
            Some(Value::List(elements)) => Ok(Some(elements)),
            Some(_other) => Err(WriteRefusal::WrongType),
            None => Ok(None),
        }
    }

    /// The LIST `key` holds as an owned sequence, refusing a key that holds another type and
    /// answering an empty list for a key that holds nothing: the read a command that REWRITES
    /// the list takes, since what it stores is the sequence it changed.
    fn list_of(&mut self, key: &str, now: SystemTime) -> Result<ListElements, WriteRefusal> {
        Ok(self.list_held(key, now)?.cloned().unwrap_or_default())
    }

    /// Store `elements` as the list under `key`, keeping the life the key had — and taking the
    /// key away when the write left no element at all, which is what the engine does ("when
    /// the last element is removed the key is deleted").
    fn store_list(
        &mut self,
        key: &str,
        elements: ListElements,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<(), WriteRefusal> {
        if elements.is_empty() {
            self.remove(key, now);
            return Ok(());
        }
        self.store(key, Value::List(elements), None, true, limits, now)
    }

    /// Push `elements` onto `end` of the list `key` and hand back its length afterwards —
    /// `LPUSH` / `RPUSH`, and with `only_existing` the `…X` forms that write only where the
    /// key already holds a list.
    ///
    /// Each element is pushed in turn, so a head push ends with the LAST element given at the
    /// head, as the engine documents ("elements are inserted one after the other to the head").
    pub fn list_push(
        &mut self,
        key: &str,
        elements: &[Vec<u8>],
        end: End,
        only_existing: bool,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let held = self.list_held(key, now)?.is_some();
        if only_existing && !held {
            return Ok(0);
        }
        let mut list = self.list_of(key, now)?;
        for element in elements {
            match end {
                End::Head => list.push_front(element.clone()),
                End::Tail => list.push_back(element.clone()),
            }
        }
        let length = list.len();
        self.store_list(key, list, limits, now)?;
        Ok(length)
    }

    /// Take up to `count` elements off `end` of the list `key` — `LPOP` / `RPOP` — in the order
    /// they come off that end.
    pub fn list_pop(
        &mut self,
        key: &str,
        end: End,
        count: usize,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<Vec<Vec<u8>>, WriteRefusal> {
        let mut list = self.list_of(key, now)?;
        let mut taken = Vec::new();
        for _ in 0..count.min(list.len()) {
            let element = match end {
                End::Head => list.pop_front(),
                End::Tail => list.pop_back(),
            };
            match element {
                Some(element) => taken.push(element),
                None => break,
            }
        }
        if !taken.is_empty() {
            self.store_list(key, list, limits, now)?;
        }
        Ok(taken)
    }

    /// How many elements the list `key` holds — what `LLEN` answers. Copies nothing.
    pub fn list_len(&mut self, key: &str, now: SystemTime) -> Result<usize, WriteRefusal> {
        Ok(self.list_held(key, now)?.map(ListElements::len).unwrap_or(0))
    }

    /// The elements of the list `key` between the offsets `start` and `stop`, both inclusive
    /// and either of them counting from the end when negative — what `LRANGE` answers.
    pub fn list_range(
        &mut self,
        key: &str,
        start: i64,
        stop: i64,
        now: SystemTime,
    ) -> Result<Vec<Vec<u8>>, WriteRefusal> {
        let Some(list) = self.list_held(key, now)? else {
            return Ok(Vec::new());
        };
        let Some((from, to)) = resolved_span(list.len(), start, stop) else {
            return Ok(Vec::new());
        };
        Ok(list.iter().skip(from).take(to - from + 1).cloned().collect())
    }

    /// The element of the list `key` at the offset `index`, counting from the end when
    /// negative — what `LINDEX` answers, copying that element alone.
    pub fn list_element(
        &mut self,
        key: &str,
        index: i64,
        now: SystemTime,
    ) -> Result<Option<Vec<u8>>, WriteRefusal> {
        let Some(list) = self.list_held(key, now)? else {
            return Ok(None);
        };
        let Some(at) = resolved_index(list.len(), index) else {
            return Ok(None);
        };
        Ok(list.get(at).cloned())
    }

    /// Write `value` at the offset `index` of the list `key` — `LSET` — answering which of the
    /// engine's two refusals applies when it cannot.
    pub fn list_set(
        &mut self,
        key: &str,
        index: i64,
        value: &[u8],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<ListSet, WriteRefusal> {
        let mut list = match self.list_held(key, now)? {
            Some(list) => list.clone(),
            None => return Ok(ListSet::NoSuchKey),
        };
        let Some(at) = resolved_index(list.len(), index) else {
            return Ok(ListSet::IndexOutOfRange);
        };
        match list.get_mut(at) {
            Some(element) => *element = value.to_vec(),
            None => return Ok(ListSet::IndexOutOfRange),
        }
        self.store_list(key, list, limits, now)?;
        Ok(ListSet::Done)
    }

    /// Keep only the elements of the list `key` between `start` and `stop`, both inclusive —
    /// `LTRIM`, which answers nothing but leaves no key at all when it trimmed everything.
    pub fn list_trim(
        &mut self,
        key: &str,
        start: i64,
        stop: i64,
        limits: &Limits,
        now: SystemTime,
    ) -> Result<(), WriteRefusal> {
        let list = match self.list_held(key, now)? {
            Some(list) => list.clone(),
            None => return Ok(()),
        };
        let kept: ListElements = match resolved_span(list.len(), start, stop) {
            Some((from, to)) => list.iter().skip(from).take(to - from + 1).cloned().collect(),
            None => ListElements::new(),
        };
        self.store_list(key, kept, limits, now)
    }

    /// Take elements equal to `value` off the list `key` and answer how many were taken —
    /// `LREM`, whose `count` says how many to take and from which end: a positive count from
    /// the head, a negative one from the tail, and `0` every one of them.
    pub fn list_remove(
        &mut self,
        key: &str,
        count: i64,
        value: &[u8],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<usize, WriteRefusal> {
        let mut list = match self.list_held(key, now)? {
            Some(list) => list.clone(),
            None => return Ok(0),
        };
        let wanted = match count {
            0 => usize::MAX,
            other => usize::try_from(other.unsigned_abs()).unwrap_or(usize::MAX),
        };
        let mut positions: Vec<usize> = list
            .iter()
            .enumerate()
            .filter(|(_, element)| element.as_slice() == value)
            .map(|(at, _)| at)
            .collect();
        if count < 0 {
            positions.reverse();
        }
        positions.truncate(wanted);
        // Highest offset first, so taking one element does not move the next one.
        positions.sort_unstable_by(|left, right| right.cmp(left));
        let removed = positions.len();
        for at in positions {
            let _taken = list.remove(at);
        }
        if removed > 0 {
            self.store_list(key, list, limits, now)?;
        }
        Ok(removed)
    }

    /// Insert `value` next to the first element equal to `pivot` in the list `key` —
    /// `LINSERT`, `before` choosing which side of the pivot it goes.
    pub fn list_insert(
        &mut self,
        key: &str,
        before: bool,
        pivot: &[u8],
        value: &[u8],
        limits: &Limits,
        now: SystemTime,
    ) -> Result<ListInsert, WriteRefusal> {
        let mut list = match self.list_held(key, now)? {
            Some(list) => list.clone(),
            None => return Ok(ListInsert::NoSuchKey),
        };
        let Some(at) = list.iter().position(|element| element.as_slice() == pivot) else {
            return Ok(ListInsert::NoSuchPivot);
        };
        let at = if before { at } else { at.saturating_add(1) };
        list.insert(at, value.to_vec());
        let length = list.len();
        self.store_list(key, list, limits, now)?;
        Ok(ListInsert::Length(length))
    }
}

/// The offset `index` names in a sequence of `length` elements, or `None` for one outside it.
///
/// A negative offset counts from the end, `-1` being the last element, which is how every
/// index a list command takes is read.
pub fn resolved_index(length: usize, index: i64) -> Option<usize> {
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let at = if index < 0 {
        length.checked_add(index)?
    } else {
        index
    };
    if at < 0 || at >= length {
        return None;
    }
    usize::try_from(at).ok()
}

/// The inclusive span `start..=stop` names in a sequence of `length` elements, or `None` for a
/// span that holds none of it.
///
/// Either offset may count from the end, and both are limited to the sequence itself — "out of
/// range indexes will not produce an error", so a span that starts before the sequence starts
/// at its first element and one that ends past it ends at its last.
pub fn resolved_span(length: usize, start: i64, stop: i64) -> Option<(usize, usize)> {
    if length == 0 {
        return None;
    }
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let from_end = |offset: i64| {
        if offset < 0 {
            length.saturating_add(offset).max(0)
        } else {
            offset
        }
    };
    let from = from_end(start);
    let to = from_end(stop).min(length.saturating_sub(1));
    if from > to {
        return None;
    }
    Some((usize::try_from(from).ok()?, usize::try_from(to).ok()?))
}
