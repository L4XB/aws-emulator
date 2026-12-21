// SPDX-License-Identifier: CC0-1.0

//! What a client READS of this store includes the delivery another service's clock had already
//! made DUE.
//!
//! THE RULE: a resource of another service that moves on its own hands what that move owes to an
//! object store — Firehose writes the records of a buffer whose delivery window has closed to the
//! Amazon S3 location its destination names. The client that waits for it calls THIS service and
//! nothing else, so every owner the engine holds is asked for what it owes before a read decides
//! what the store holds ([`service_common::due_object_deliveries`]) — otherwise what a client sees
//! would stop wherever the OWNING service's own traffic stopped, and a delivery nobody calls that
//! service about again would never arrive.
//!
//! The rows span what the rule generalises over: WHICH read door is asked — the two listings and
//! the two object reads a consumer of a delivery uses — and whether an owner is recorded at all.
//! The negative row is an engine with no owner recorded, which reads exactly as it did before any
//! register existed.
//!
//! Nothing here plants an object through the register's own hand: the owed object is written by an
//! owner recorded the way a mounted service records its own, and asserted where a client sees it.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use service_common::due_object_deliveries::{DueObjectDeliveries, OwedObjectDeliveries};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router_with_engine, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The owner the hand-over below is recorded under, as a mounted service records its own.
const OWNER: &str = "the owed delivery of this suite";

/// The bucket every row reads, the key the owner delivers into it, and that object's bytes.
const BUCKET: &str = "owed-object-deliveries";
const DELIVERED_KEY: &str = "landed/the-buffer-the-clock-made-due";
const DELIVERED_BODY: &[u8] = b"the records the clock had already made due";

/// An owner that owes ONE object: the first time it is asked it writes that object, and every
/// later ask hands over nothing — which is what an owner driven by its own stored due instants
/// does once the buffer has been written.
struct OwesOneObject {
    /// How many times this owner has been ASKED, which is what tells the suite the reader asked
    /// at all.
    asked: Arc<AtomicUsize>,
    /// The engine whose object store the delivery is written into, held the way an owning
    /// service holds it.
    engine: Arc<engine::InMemoryEngine>,
}

impl OwedObjectDeliveries for OwesOneObject {
    fn hand_over<'a>(
        &'a self,
        _callback: &'a smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            if self.asked.fetch_add(1, Ordering::SeqCst) > 0 {
                return;
            }
            // The same store a delivery writes into: this service's own, reached through the
            // shared engine, with no request of its own.
            let Some(state) =
                service_com_amazonaws_s3_amazons3::state::service_state(&*self.engine)
            else {
                return;
            };
            let mut store = state.lock();
            let object = service_com_amazonaws_s3_amazons3::state::Object::stored(
                DELIVERED_BODY.to_vec(),
                None,
            );
            store.put_object(BUCKET, DELIVERED_KEY, object);
        })
    }
}

/// `GET /<bucket>?list-type=2` — `ListObjectsV2`.
async fn list_objects_v2(router: &MultiServiceRouter) -> Answer {
    send_bytes(router, "GET", &format!("/{BUCKET}?list-type=2"), &[], b"").await
}

/// `GET /<bucket>` — the first `ListObjects`.
async fn list_objects(router: &MultiServiceRouter) -> Answer {
    send_bytes(router, "GET", &format!("/{BUCKET}"), &[], b"").await
}

/// `GET /<bucket>/<key>` — `GetObject` of the object the owner owes.
async fn get_delivered(router: &MultiServiceRouter) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{BUCKET}/{DELIVERED_KEY}"),
        &[],
        b"",
    )
    .await
}

/// `HEAD /<bucket>/<key>` — `HeadObject` of that same object.
async fn head_delivered(router: &MultiServiceRouter) -> Answer {
    send_bytes(
        router,
        "HEAD",
        &format!("/{BUCKET}/{DELIVERED_KEY}"),
        &[],
        b"",
    )
    .await
}

/// What a read door's answer carries about the object the owner owed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reports {
    /// The key, in the listing the read answers with.
    Key,
    /// The object's own bytes.
    Bytes,
    /// Nothing but the 200 itself: `HeadObject` answers an object's metadata in its headers and
    /// carries no body at all, so the answer being a 200 rather than a 404 IS the object.
    StatusAlone,
}

/// RULE: every door a consumer of a delivery reads this store through asks the register first, so
/// what it answers holds the object the clock had already made due — with no call to the service
/// that owed it.
#[tokio::test]
async fn every_read_door_serves_the_object_the_clock_owed() {
    // (case, the read, what its answer carries about the owed object)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        &str,
        fn(
            &MultiServiceRouter,
        ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>>,
        Reports,
    )> = vec![
        (
            "ListObjectsV2",
            |router| Box::pin(list_objects_v2(router)),
            Reports::Key,
        ),
        (
            "ListObjects",
            |router| Box::pin(list_objects(router)),
            Reports::Key,
        ),
        (
            "GetObject",
            |router| Box::pin(get_delivered(router)),
            Reports::Bytes,
        ),
        (
            "HeadObject",
            |router| Box::pin(head_delivered(router)),
            Reports::StatusAlone,
        ),
    ];

    for (case, read, reports) in rows {
        let (router, engine) = router_with_engine();
        bucket(&router, BUCKET).await;
        let asked = Arc::new(AtomicUsize::new(0));
        DueObjectDeliveries::of(&*engine)
            .expect("the shared engine vends the register")
            .owing(
                OWNER,
                Arc::new(OwesOneObject {
                    asked: Arc::clone(&asked),
                    engine: Arc::clone(&engine),
                }),
            );

        let answer = read(&router).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the read must be served, got {} with {:?}",
            answer.status,
            text(&answer)
        );
        assert!(
            asked.load(Ordering::SeqCst) >= 1,
            "case {case:?}: expected the read to ask the register, got {} asks",
            asked.load(Ordering::SeqCst)
        );
        match reports {
            Reports::Bytes => assert_eq!(
                answer.body.as_ref(),
                DELIVERED_BODY,
                "case {case:?}: expected the delivered object's own bytes, got {:?}",
                text(&answer)
            ),
            Reports::Key => assert!(
                text(&answer).contains(DELIVERED_KEY),
                "case {case:?}: expected the answer to report the delivered object, got {:?}",
                text(&answer)
            ),
            // The 200 asserted above is the whole of it: a store the hand-over had not written
            // into answers this read 404.
            Reports::StatusAlone => {}
        }
    }
}

/// RULE: a read of a store NO owner has recorded a hand-over in answers exactly what the store
/// holds — the register adds nothing of its own, so an engine with nothing recorded reads as it
/// did before the register existed.
#[tokio::test]
async fn a_read_with_no_owner_recorded_answers_what_the_store_holds() {
    let case = "an engine with no owner recorded";
    let (router, engine) = router_with_engine();
    bucket(&router, BUCKET).await;
    let stored = put_object(&router, BUCKET, "landed/put-by-the-client", b"the client's own", &[])
        .await;
    assert_eq!(
        stored.status, 200,
        "case {case:?}: the object must be stored first, got {} with {:?}",
        stored.status,
        text(&stored)
    );
    assert!(
        DueObjectDeliveries::of(&*engine)
            .expect("the shared engine vends the register")
            .owners()
            .is_empty(),
        "case {case:?}: no owner may be recorded for this row"
    );

    let listed = list_objects_v2(&router).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the listing must be served, got {} with {:?}",
        listed.status,
        text(&listed)
    );
    assert!(
        text(&listed).contains("landed/put-by-the-client"),
        "case {case:?}: expected the client's own object, got {:?}",
        text(&listed)
    );
    assert!(
        !text(&listed).contains(DELIVERED_KEY),
        "case {case:?}: nothing but what the store holds may be listed, got {:?}",
        text(&listed)
    );
}
