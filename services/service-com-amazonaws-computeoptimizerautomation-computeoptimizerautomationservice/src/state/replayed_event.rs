// SPDX-License-Identifier: CC0-1.0

//! The automation EVENT a replayed client token acted on: how a replay resolves
//! its subject back to an event of the store.
//!
//! The two operations that mint or move an automation event under a client token
//! — `StartAutomationEvent`, which starts one, and `RollbackAutomationEvent`,
//! which rolls back a completed one — both answer a replayed token by resolving
//! the subject their first call recorded
//! ([`super::TokenSubject::Event`]) back to an event of this store, at the
//! instant the replaying handler reads the store at. So that resolution lives
//! here once, exactly as the selection both event listings report over lives in
//! [`super::EventSelection`] and the revision comparison every rule mutation
//! makes lives in [`super::revision_violation`]: the two cannot drift apart over
//! which event a replayed token names, nor over which replays this service can
//! still serve, and a change to how a replay resolves its subject — another
//! [`super::TokenSubject`] kind, a different lookup, a different answer for a
//! subject the store can no longer reach — is made in ONE place.

use std::time::SystemTime;

use super::{EventStore, IdempotencyRecord, StoredEvent, TokenSubject};

impl EventStore {
    /// The event the replayed ledger `record` acted on, as this store holds it
    /// at `now`, or `None` when the replay has nothing to report.
    ///
    /// A record whose subject names no event of this store — it names a rule
    /// instead, or it names none at all — resolves to nothing, as does an event
    /// that is out of every query's reach at `now`, whether this store no longer
    /// holds the id or the event was created before the retrieval window: the
    /// lookup is the retrievable one every `eventId`-scoped reader of this store
    /// goes through ([`EventStore::retrievable_mut`]), so a replay reports an
    /// event exactly while a reader of this service can reach it, and reports it
    /// with the status the clock has already made due rather than the one it had
    /// when the token was recorded ([`StoredEvent::settle`]).
    ///
    /// The caller decides what `None` means for its own operation, because the
    /// refusal belongs to the operation's own error channel.
    pub fn replayed_event(
        &mut self,
        record: &IdempotencyRecord,
        now: SystemTime,
    ) -> Option<&mut StoredEvent> {
        let event_id = record.subject.as_ref().and_then(TokenSubject::event_id)?;
        self.retrievable_mut(event_id, now)
    }
}
