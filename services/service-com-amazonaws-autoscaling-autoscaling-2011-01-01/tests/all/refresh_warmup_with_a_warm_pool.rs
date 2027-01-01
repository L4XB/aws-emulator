// SPDX-License-Identifier: CC0-1.0

//! The ROLLBACK of an instance refresh of a group that has a WARM POOL: what it moves on to.
//!
//! RULE: the warmup a refresh runs under is the wait "before moving on to replacing the next
//! instance after a new instance enters the `InService` state"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="InstanceWarmup")`), so it is
//! owed only where there is an instance to move on to. A ROLLBACK moves on to no instance of the
//! warm pool, whatever that pool still holds pending: "cancels an instance refresh that is in
//! progress and rolls back any changes that it made"
//! (`smithy_query(query="operation",operation="RollbackInstanceRefresh")`) — the changes it made
//! are the instances it added to the GROUP, and the pool prepares its own. So a rollback that has
//! put every one of them back has nothing left to move on to and comes to rest, rather than
//! waiting out a warmup it owes nobody.
//!
//! Why a client cares: every waiter on a deployment settles only once the refresh — or the
//! rollback that undoes it — reaches a terminal status. A rollback held for the whole warmup
//! after it had already put the group back is a deployment that reports neither success nor
//! failure for that period.
//!
//! The fixture — the group, its pool, the refresh under a warmup longer than any deadline here —
//! is the sibling suite's ([`crate::instance_refresh_warmup_paces_the_next_instance`]), which
//! drives the other side of the same rule: the refresh itself DOES hold for that warmup before
//! the pool it moves on to. Nothing here sleeps for a span or asserts on the wall clock.

use crate::instance_refresh_warmup_paces_the_next_instance::{
    every_member_replaced, group_with_a_warm_pool, reported_refresh, serving, serving_members_of,
    start_refresh, LOOK_AGAIN, POLL_DEADLINE,
};
use crate::support::{emulator, query, seed_subnets};

/// RULE: a rollback replaces back what the refresh added to the group and takes no step for the
/// warm pool, so once the group's own members are back it has nothing to move on to and
/// completes — whatever warmup the refresh ran under, and whatever the pool still holds pending.
#[tokio::test]
async fn a_rollback_of_a_group_with_a_warm_pool_does_not_wait_the_warmup() {
    let case = "a rollback of a refresh of a group that has a warm pool";
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let group = "asg-refresh-warmup-rollback-pool";
    let originals = group_with_a_warm_pool(&router, case, group, &subnet).await;

    start_refresh(&router, case, group).await;
    // Rolled back from exactly the point the sibling suite asserts the hold at: the member is
    // replaced, so the rollback has that replacement to put back and the pool is all the refresh
    // had left.
    every_member_replaced(&router, case, group, &originals).await;
    // What the refresh had put in the group's place, which is what the rollback has to take back
    // out: read off the group rather than named here.
    let replacements = serving(&router, case, group).await;

    let (status, body) = query(
        &router,
        "RollbackInstanceRefresh",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RollbackInstanceRefresh expected 200, got {status}: {body}"
    );

    // The CONDITION the rollback is waited on: it comes to rest, which a rollback holding for a
    // warmup of the fixture's length could not do inside this deadline.
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    let settled = loop {
        let reported = reported_refresh(&router, case, group).await;
        if reported.0 != "RollbackInProgress" {
            break reported;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the rollback never came to rest, it reports {:?}: {}",
            reported.0,
            reported.1
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        settled.0, "RollbackSuccessful",
        "case {case:?}: expected the rollback to have put the group back, got {:?}: {}",
        settled.0, settled.1
    );

    // ...and it really put it back: the group serves its capacity again, from neither the
    // instance the refresh replaced nor the replacement it had launched.
    let restored = serving_members_of(&router, case, group).await;
    for member in &restored {
        assert!(
            !originals.contains(member) && !replacements.contains(member),
            "case {case:?}: the rollback launches the group's capacity afresh, so {member:?} is \
             neither one of the {originals:?} the refresh replaced nor one of the \
             {replacements:?} it had launched"
        );
    }
}
