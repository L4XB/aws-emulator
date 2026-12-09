// SPDX-License-Identifier: CC0-1.0

//! This service's own trail registry, handed to the services whose calls a trail logs.
//!
//! The selectors that decide whether a call is logged are the ones the trail carries WHEN
//! THAT CALL IS SERVED: "when an event occurs in your account, CloudTrail evaluates the event
//! selectors or advanced event selectors in all trails. For each trail, if the event matches
//! any event selector, the trail processes and logs the event" (`PutEventSelectors`), and that
//! operation REPLACES the set wholesale ("if you apply AdvancedEventSelectors to a trail, any
//! existing EventSelectors are overwritten"). So a trail reconfigured a moment ago decides the
//! next call by its new set, and a resource the new set names is logged from that moment on.
//!
//! The service that SERVES such a call cannot read this crate's store, so what travels is a
//! READER of it ([`service_common::delivering_trails::DeliveringTrails`]), registered in the
//! shared engine when this service is constructed and asked for the trails that are logging
//! right now every time a record is delivered. It is not a copy: nothing is projected ahead of
//! time, so nothing can be older than the call it decides.
//!
//! The projection this crate also publishes ([`super::publish_logging_trails`]) stays as it
//! is: the management-event fan-out is decided on the recording path, where this store's lock
//! cannot be taken, and a reader holding only the shared log still has an answer.

use std::sync::Arc;

use ::service_common::delivering_trails::DeliveringTrails;
use ::service_common::management_events::DeliveringTrail;

/// The reader of this account's trail registry a serving service is handed.
///
/// Holds the shared engine — the registry lives in it — so it is generic over the engine type
/// exactly as the service is.
pub struct TrailRegistry<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> TrailRegistry<Eng> {
    /// Build the reader from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

// Written by hand rather than derived: the reader is printable whatever the engine type is,
// and it carries nothing of its own to print.
impl<Eng> std::fmt::Debug for TrailRegistry<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrailRegistry").finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> DeliveringTrails for TrailRegistry<Eng> {
    fn delivering_trails(&self) -> Vec<DeliveringTrail> {
        let Some(state) = super::service_state(&*self.engine) else {
            return Vec::new();
        };
        // One reading of this store, under its own guard and with no other lock held: the
        // delivery that asked is made outside every lock.
        let store = state.lock();
        super::logging_trails(&store)
    }
}

/// Register this account's trail registry as the live source every data-event delivery reads.
///
/// Called when the service is CONSTRUCTED, so the registry answers from the first call
/// served — nothing has to have configured a trail first.
pub fn register<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    ::service_common::delivering_trails::registered(
        &**engine,
        Arc::new(TrailRegistry::new(Arc::clone(engine))),
    );
}
