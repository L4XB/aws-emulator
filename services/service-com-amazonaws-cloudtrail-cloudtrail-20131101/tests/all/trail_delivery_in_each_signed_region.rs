// SPDX-License-Identifier: CC0-1.0

//! The delivery of the management calls an account serves AT ONCE, in each Region they are
//! signed for.
//!
//! RULE: a logging trail's delivery is a property of SERVING a call, not of the order calls
//! arrive in, so every management call the account serves is delivered into the bucket of each
//! trail whose selectors in force admit it — including calls served at the same time as others,
//! and whichever worker thread resumes the task serving each of them.
//!
//! WHAT THIS ADDS to [`crate::trail_delivery_for_calls_of_every_region`], whose harness it
//! drives, and to `trail_delivery_in_the_region_a_trail_is_homed_in`, whose own concurrency suite
//! serves many calls at once in ONE Region: here the concurrent calls are served in EACH of the
//! three Regions, against a trail delivering at the bucket's ROOT under the narrow destination
//! grant, so the two things that are decided per call — which Region's area its file lands in and
//! that its file lands at all — are asserted together while sixteen calls are in flight. A
//! delivery that travelled with the thread that began a request rather than with the request
//! would lose the records of the calls whose task was resumed elsewhere, and a reader of the
//! trail would find some of its calls missing with nothing anywhere saying so.
//!
//! The rows span the Region the calls are signed for, as the sibling suite's do: the partition's
//! leader Region and two Regions that are not it, because which trail delivers a call is decided
//! per Region and the concurrency must not change that.

use std::sync::Arc;

use crate::trail_delivery_for_calls_of_every_region::{
    account, delivery_prefix, text, Emulator, COGNITO_EVENT_SOURCE, LEADER_REGION,
};

/// How many calls each row serves at once. Far above the number of worker threads the test
/// runtime has, so tasks are queued and resumed rather than each one running to completion on
/// the thread that began it.
const CONCURRENT_CALLS: usize = 16;

/// RULE: every management call served at once is delivered, in whichever Region they are served.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_management_call_served_at_once_is_delivered() {
    for (index, region) in [LEADER_REGION, "us-west-2", "eu-central-1"]
        .into_iter()
        .enumerate()
    {
        let case = region;
        let emulator = Arc::new(Emulator::new(region));
        let bucket = format!("concurrent-trail-logs-{index}");
        let trail = format!("concurrent-trail-{index}");
        emulator.log_bucket(case, &bucket).await;
        emulator.logging_trail(case, &trail, &bucket).await;
        let mut pools = Vec::new();
        for pool in 0..CONCURRENT_CALLS {
            pools.push(
                emulator
                    .identity_pool(case, &format!("concurrent-pool-{index}-{pool}"))
                    .await,
            );
        }

        // Every tagging is handed to the runtime before any of them is waited for, so the
        // sixteen calls are in flight together.
        let mut tagging = Vec::new();
        for pool_id in pools {
            let emulator = Arc::clone(&emulator);
            tagging.push(tokio::spawn(async move {
                emulator.tag_pool(case, &pool_id, "management-marker").await;
            }));
        }
        for task in tagging {
            task.await.expect("each tagging call is served");
        }

        let (_, records) = emulator.delivered(&bucket, &delivery_prefix(region)).await;
        let delivered = records
            .iter()
            .filter(|record| {
                text(record, "eventName") == "TagResource"
                    && text(record, "eventSource") == COGNITO_EVENT_SOURCE
                    && text(record, "awsRegion") == region
                    && text(record, "recipientAccountId") == account()
            })
            .count();
        assert_eq!(
            delivered, CONCURRENT_CALLS,
            "case {case:?}: expected every tagging delivered, got {delivered} of \
             {CONCURRENT_CALLS} among {} delivered records",
            records.len()
        );
    }
}
