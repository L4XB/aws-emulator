// SPDX-License-Identifier: CC0-1.0

//! The DELIVERIES one service owes an OBJECT STORE as the CLOCK makes them due, as the service
//! that serves a consumer's read of that store reaches them.
//!
//! A service whose resources move on their own hands what a due move owes to another service:
//! Firehose buffers the records a producer put and writes them to the Amazon S3 location its
//! destination names once the buffering window the configuration asks for has closed. That
//! hand-over is owed to the clock rather than to a call: the window closed whether or not
//! anybody asked, so what it owes exists whether or not anybody asked.
//!
//! But the service that owes the hand-over is not the service the CONSUMER calls. A client that
//! reads delivered data calls Amazon S3 and nothing else — that is the whole point of a
//! destination bucket — so between its calls to the owing service there is nobody to
//! materialise what the clock has made due, and the consumer's read answers from whatever the
//! last call to that OTHER service happened to leave behind.
//!
//! This register closes that gap, exactly as [`super::due_queue_deliveries`] closes it for the
//! deliveries a queue's consumer watches and [`super::due_metric_publishers`] for the datapoints
//! a metric read answers from: the owing service records how to hand over what it owes, and the
//! service that SERVES the consumer's read asks the register for it before it reads what the
//! store holds — so every object the clock had already made due at the instant of the read is in
//! the store that read answers from, whichever service the client last called, and whether or
//! not the owing service's own background clock is running.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share: what
//! one service recorded is what another consults, and two engines in one process share nothing.
//! An engine with nothing recorded hands nothing over, which is the position every read was in
//! before this register existed.
//!
//! WHAT A HAND-OVER MAY DO: materialise its own due transitions and make the in-process calls
//! they owe, through the callback it is handed. It is called while a request of the READING
//! service is being served, so it must not hold that service's store lock — the reading service
//! asks with no lock held — and it must not make a request that re-enters this register, which
//! is why the reading service asks it from the doors that READ what the store holds and not from
//! the ones that write to it.
//!
//! NOTHING IS DUPLICATED: each owner hands over exactly what its own stored due instants had
//! already made due, which is the same hand-over it performs on its own requests, and an owner
//! that takes a buffer out of its own store in one critical section cannot hand the same buffer
//! over twice however many readers ask at once.
//!
//! LOCK ORDER: this register is taken LAST and released before any hand-over is called — the
//! records are copied out of it first — so a hand-over is free to take the stores it writes.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// One service's hand-over of what its clock has already made due to an object store.
///
/// Implemented by the OWING service, which is the side that knows what its transitions owe and
/// how to hand them over. The reading service only asks.
pub trait OwedObjectDeliveries: Send + Sync + 'static {
    /// Materialise everything this owner's clock has already made due and hand over what those
    /// transitions owe, over the in-process callback, so nothing leaves this process.
    ///
    /// Called with no store of the READING service locked ([the module docs](self)). An owner
    /// whose engine is gone hands nothing over.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

/// One engine's recorded hand-overs, keyed by the OWNER each was recorded under.
///
/// Keyed rather than appended so that an owner recording its hand-over on every call — which is
/// how a service keeps the record current — leaves one record and not one per call.
#[derive(Default)]
struct RegisteredHandOvers {
    /// What each owner hands over, by owner name.
    owed: BTreeMap<&'static str, Arc<dyn OwedObjectDeliveries>>,
}

/// Written by hand rather than derived: a record is a live hand-over and carries no `Debug`, and
/// what is diagnosable about the register is which owners have recorded one.
impl std::fmt::Debug for RegisteredHandOvers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegisteredHandOvers")
            .field("owners", &self.owed.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// A handle on one engine's register of owed object deliveries.
///
/// Clone-cheap (an `Arc` inside) and `'static`.
#[derive(Clone)]
pub struct DueObjectDeliveries(::engine::ServiceState<RegisteredHandOvers>);

/// Written by hand rather than derived: the handle on a service's state carries no `Debug`.
impl std::fmt::Debug for DueObjectDeliveries {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DueObjectDeliveries")
            .field("owners", &self.owners())
            .finish()
    }
}

impl DueObjectDeliveries {
    /// The register of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<RegisteredHandOvers>()))
    }

    /// Record that `owner` hands over what `owed` materialises: the service that owes those
    /// deliveries calls this while it has work in flight.
    ///
    /// Recording the same owner again REPLACES what was recorded for it, so an owner that
    /// records on every call leaves one record rather than one per call.
    pub fn owing(&self, owner: &'static str, owed: Arc<dyn OwedObjectDeliveries>) {
        self.0.lock().owed.insert(owner, owed);
    }

    /// The owners that have recorded a hand-over, in name order.
    #[must_use]
    pub fn owners(&self) -> Vec<&'static str> {
        self.0.lock().owed.keys().copied().collect()
    }

    /// Ask every recorded owner to hand over what its clock has already made due.
    ///
    /// The records are copied out of the register first, so its own guard is released before any
    /// of them takes a store of its own ([the module docs](self)). An engine with none recorded
    /// hands nothing over.
    pub async fn hand_over_due(&self, callback: &::smithy_server_runtime::EmbeddedEmulator) {
        let owed: Vec<Arc<dyn OwedObjectDeliveries>> =
            self.0.lock().owed.values().map(Arc::clone).collect();
        for owner in owed {
            owner.hand_over(callback).await;
        }
    }
}

/// Ask every owner this engine's register holds to hand over what the clock has already made
/// due, for a service that reads an object store while serving `callback`'s request.
///
/// The one call a reading door makes: an engine that vends no register hands nothing over, which
/// is the position every read was in before this register existed.
pub async fn hand_over_due_objects<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    if let Some(register) = DueObjectDeliveries::of(engine) {
        register.hand_over_due(callback).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// An owner that counts the hand-overs it was asked for.
    struct Counting(Arc<AtomicUsize>);

    impl OwedObjectDeliveries for Counting {
        fn hand_over<'a>(
            &'a self,
            _callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {})
        }
    }

    /// RULE: a record is kept per OWNER, so an owner that records its hand-over again replaces
    /// its own record and the register holds one entry per owner.
    #[test]
    fn an_owner_that_records_again_replaces_its_own_record() {
        let engine = ::engine::InMemoryEngine::new();
        let register = DueObjectDeliveries::of(&engine).expect("the shared engine vends it");
        assert!(
            register.owners().is_empty(),
            "case \"a fresh engine\": expected no owner, got {:?}",
            register.owners()
        );
        let counted = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            register.owing("one.owner", Arc::new(Counting(Arc::clone(&counted))));
        }
        register.owing("another.owner", Arc::new(Counting(Arc::clone(&counted))));
        assert_eq!(
            register.owners(),
            vec!["another.owner", "one.owner"],
            "case \"one owner recording three times beside another\": expected one record per \
             owner, got {:?}",
            register.owners()
        );
    }

    /// RULE: two engines in one process share nothing, so what one engine's owner recorded is
    /// not what another engine's register holds.
    #[test]
    fn two_engines_share_no_record() {
        let one = ::engine::InMemoryEngine::new();
        let other = ::engine::InMemoryEngine::new();
        let counted = Arc::new(AtomicUsize::new(0));
        DueObjectDeliveries::of(&one)
            .expect("the shared engine vends it")
            .owing("one.owner", Arc::new(Counting(counted)));
        let elsewhere = DueObjectDeliveries::of(&other).expect("the shared engine vends it");
        assert!(
            elsewhere.owners().is_empty(),
            "case \"another engine\": expected no owner, got {:?}",
            elsewhere.owners()
        );
    }
}
