// SPDX-License-Identifier: CC0-1.0

//! The admission rule every `clientToken` record store of this service follows:
//! whether one more completed request can be remembered under the token it
//! carried, and the write that remembers it.
//!
//! Each idempotent writer of this service remembers what one completed call did
//! under the `clientToken` that performed it, so that a retry "completes
//! successfully without performing any further actions", and each of those
//! stores needs a ceiling for the reason the ledger has one: nothing a caller
//! sends may grow the process without bound. What follows from those two is ONE
//! rule, so it lives here once — the way the tagging decision lives in
//! [`super::tagging_target`]'s module and the page size in
//! [`super::page_limit`]'s — instead of beside each store, which cannot then
//! drift apart on it: a token the store already remembers takes the slot it is
//! already using, and a request carrying no token is remembered under none, so
//! neither needs room; a token the store does not remember is admitted only
//! below the ceiling.
//!
//! The write is defined in terms of the read-only predicate, so the two cannot
//! disagree: a handler that asked [`has_room_for_a_token_record`] BEFORE it
//! performed a call it could not otherwise answer a retry for is never refused
//! by [`remember_under_token`] afterwards, whichever store it writes.

use std::collections::{BTreeMap, HashMap};

/// A store of what completed calls did, keyed by the `clientToken` that
/// performed them — every such store of this service, behind the three things
/// the rule above asks of one.
pub trait TokenRecords {
    /// What one completed call is remembered as.
    type Record;

    /// Whether a record is already held under `client_token`.
    fn remembers_token(&self, client_token: &str) -> bool;

    /// How many records are held, each under one token.
    fn remembered_count(&self) -> usize;

    /// Keep `record` under `client_token`, replacing a record already held
    /// under that token.
    fn keep_under_token(&mut self, client_token: String, record: Self::Record);
}

impl<R> TokenRecords for BTreeMap<String, R> {
    type Record = R;

    fn remembers_token(&self, client_token: &str) -> bool {
        self.contains_key(client_token)
    }

    fn remembered_count(&self) -> usize {
        self.len()
    }

    fn keep_under_token(&mut self, client_token: String, record: R) {
        self.insert(client_token, record);
    }
}

impl<R> TokenRecords for HashMap<String, R> {
    type Record = R;

    fn remembers_token(&self, client_token: &str) -> bool {
        self.contains_key(client_token)
    }

    fn remembered_count(&self) -> usize {
        self.len()
    }

    fn keep_under_token(&mut self, client_token: String, record: R) {
        self.insert(client_token, record);
    }
}

/// Whether `records` has room to remember what the request carrying
/// `client_token` performs, under a ceiling of `maximum` records.
///
/// Read-only, so a handler can refuse BEFORE it changes anything it could not
/// then answer a retry for. A token `records` already remembers takes the slot
/// it is already using, and a request carrying no token is remembered under
/// none, so neither needs room.
pub fn has_room_for_a_token_record<S: TokenRecords>(
    records: &S,
    client_token: Option<&str>,
    maximum: usize,
) -> bool {
    match client_token {
        Some(token) => records.remembers_token(token) || records.remembered_count() < maximum,
        None => true,
    }
}

/// Remember `record` in `records` as what the request carrying `client_token`
/// performed, replacing a record already held under that token.
///
/// Answers `false` without keeping anything where the store has no room for it
/// — [`has_room_for_a_token_record`] decides, so a caller that asked it first
/// is never refused here.
pub fn remember_under_token<S: TokenRecords>(
    records: &mut S,
    client_token: String,
    record: S::Record,
    maximum: usize,
) -> bool {
    if !has_room_for_a_token_record(records, Some(client_token.as_str()), maximum) {
        return false;
    }
    records.keep_under_token(client_token, record);
    true
}
