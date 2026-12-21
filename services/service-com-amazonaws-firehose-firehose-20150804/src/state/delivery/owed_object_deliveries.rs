// SPDX-License-Identifier: CC0-1.0

//! What a buffer's due flush owes the DESTINATION's object store, as the service that serves a
//! consumer's read of that store reaches it.
//!
//! # The rule this module implements
//!
//! A buffer's flush is owed to the CLOCK, not to a call: the window the destination's
//! `BufferingHints` ask for closes whether or not anybody asks, and the object it owes is owed
//! from that same instant. The producer this service takes records from does not call it
//! again — it puts a record and then reads the destination bucket — so between its calls to
//! Amazon S3 there is nobody else to materialise what this store's clock has already made due.
//! The store's own pump ([`super::drive_delivery_clock`]) is one answer to that, and it cannot
//! be the only one: a pump runs on the runtime the put was served on and performs its work
//! between requests, while a consumer reading the destination has a request of its own in
//! flight that can materialise what is owed.
//!
//! So this store RECORDS how to hand over what its due flushes owe, in the register the service
//! that serves the consumer's read consults
//! ([`::service_common::due_object_deliveries`]): every object the clock had already made due at
//! the instant of that read is in the store the read answers from, whichever service the client
//! last called and whether or not this store's own pump is running.
//!
//! # What a hand-over does, and does not decide
//!
//! Exactly what a put of this service does, and no more: it delivers every buffer the stored
//! due instants have already made due ([`super::deliver_due_for_a_destination_read`]). It
//! decides WHEN nothing: only those due instants do, so a buffer still inside the window its
//! destination asked for is left exactly as it was, a stream whose retry window has not passed
//! is not attempted again, and a hand-over that finds nothing due writes nothing.
//!
//! What it does NOT do is take records from a stream's SOURCE: a retrieval advances that
//! source's own cursor, and the pump already performs it under the one claim that keeps two
//! retrievals from reading the same records twice. A hand-over therefore delivers what has
//! been accepted, and leaves the taking to the one place that is serialised.
//!
//! It is called while a request of the READING service is being served, with no store of that
//! service held, and it takes only this store's own guard — never across the in-process calls it
//! makes, exactly as the pump does. The record keeps a WEAK handle on the shared engine, because
//! the register lives in that same engine: an engine that is gone owes nothing.
//!
//! # What a hand-over cannot do twice
//!
//! A delivery of a destination whose data processing names a function invokes that function, and
//! that function may itself read an object store — which asks the register again, from inside a
//! hand-over. That nesting ENDS rather than recurses: the buffer is taken out of this store in
//! the one critical section that observes it due ([`super::take_due`]) before any call is made,
//! so the hand-over inside finds nothing due and writes nothing, whatever the function does.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::SystemTime;

use super::{deliver_due_for_a_destination_read, DeliveryHop};

/// The owner this service's hand-over is recorded under in the shared register.
///
/// The service principal this service acts as, which is the one name it is known by across a
/// hand-off, so however many calls record it the register holds ONE record for this service.
const OWED_DELIVERIES_OWNER: &str = "firehose.amazonaws.com";

/// This store's hand-over, as the register of owed object deliveries holds it.
pub struct OwedBufferedDeliveries<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register, which is
    /// for ever.
    engine: Weak<Eng>,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is whether the engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedBufferedDeliveries<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedBufferedDeliveries")
            .field("engine", &self.engine.upgrade().is_some())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_object_deliveries::OwedObjectDeliveries
    for OwedBufferedDeliveries<Eng>
{
    /// Materialise what this store's clock has already made due and write what those flushes
    /// owe, with no store guard held across the in-process calls it makes.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            let hop = DeliveryHop::through(callback);
            deliver_due_for_a_destination_read(&*engine, SystemTime::now(), &hop).await;
        })
    }
}

/// Record, in the shared register, how this store hands over what its due flushes owe.
///
/// Called from the one place every door that leaves this store owing a delivery already goes
/// through ([`super::drive_delivery_clock`]), and recorded under the one owner name, so the
/// register holds one record for this service however many calls are served. An engine that
/// vends no register records nothing, which is the position every read was in before the
/// register existed.
pub(super) fn record_owed_deliveries<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    if let Some(register) =
        ::service_common::due_object_deliveries::DueObjectDeliveries::of(&**engine)
    {
        register.owing(
            OWED_DELIVERIES_OWNER,
            Arc::new(OwedBufferedDeliveries {
                engine: Arc::downgrade(engine),
            }),
        );
    }
}
