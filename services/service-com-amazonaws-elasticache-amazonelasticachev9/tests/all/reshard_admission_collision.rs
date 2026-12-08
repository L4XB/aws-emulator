// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH sentence a shard reconfiguration refused with the
//! modelled state fault carries, by the ARRIVAL PATH of the request.
//!
//! The rule under test: ElastiCache admits one shard reconfiguration of a
//! replication group at a time, and taking that admission is work with a
//! duration of its own ([`state::RESHARD_ADMISSION_SPAN`]) which the admitted
//! call spends before it answers. A reshard that reaches the group while an
//! admission is still being taken collided with it — the status that admission
//! left has been handed to no caller — and is refused HTTP 400
//! `InvalidReplicationGroupState` with `Could not reshard replication group.
//! Please try again later.` A reshard that reaches the group after the admitted
//! call has answered meets a status that caller has been handed, and is refused
//! with the same code and this service's one published-status sentence,
//! `Replication group must be in available state to modify.` Both sentences are
//! wholly fixed text, and which one a caller is handed is what tells "retry this
//! same request" apart from "wait for the group to read available".
//!
//! That is what makes the collision answer reachable by a client at all: an
//! admission that began and ended inside one sub-millisecond handler span would
//! be over before a request dispatched beside it could be read off its own
//! socket and validated, so every loser would read the published status.
//!
//! The tables span the FORM of the reshard that arrives — a wider scale-out, a
//! scale-in selecting from either side, and a count the group is already being
//! taken to — against both arrival paths, and the second test releases several
//! of them inside one admission. Nothing here waits a fixed time for a state to
//! come about: the suite looks again until the admission is being taken
//! ([`crate::harness::SETTLE_DEADLINE`] bounds the wait), and the request that
//! must arrive after the answer is sent once the admitted call has answered.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts; the store is read only to see WHEN the admission is open.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    assert_refusal, params, poll_replication_group_available, Emulator, LOOK_AGAIN_AFTER,
    SETTLE_DEADLINE, TEST_NODE_TYPE,
};

/// AWS's sentence for a shard reconfiguration that collided with another one
/// being admitted at the same instant: wholly fixed text, naming neither the
/// group nor the count that was asked for.
const RESHARD_COLLISION_SENTENCE: &str =
    "Could not reshard replication group. Please try again later.";

/// AWS's sentence for a change to a replication group whose PUBLISHED status is
/// not `available`: wholly fixed text too.
const MODIFY_STATE_SENTENCE: &str = "Replication group must be in available state to modify.";

/// The shard count the group every row creates has, and the count the reshard
/// that wins the admission takes it to.
const SHARDS_AT_FIRST: &str = "2";
const SHARDS_THE_WINNER_ASKS_FOR: &str = "3";

/// One row: the case, and the form pairs of the reshard that arrives beside the
/// admission, beside `ReplicationGroupId` and `ApplyImmediately`.
type Arriving = (&'static str, &'static [(&'static str, &'static str)]);

/// The reshards whose refusal this suite is about — every one of them
/// well-formed enough to reach the state gate, and each asking for a different
/// change, so no single form is what makes the rows pass.
const ARRIVING: &[Arriving] = &[
    ("a wider scale-out", &[("NodeGroupCount", "4")]),
    (
        "a scale-in that selects what it keeps",
        &[
            ("NodeGroupCount", "1"),
            ("NodeGroupsToRetain.NodeGroupToRetain.1", "0001"),
        ],
    ),
    (
        "a scale-in that selects what it drops",
        &[
            ("NodeGroupCount", "1"),
            ("NodeGroupsToRemove.NodeGroupToRemove.1", "0002"),
        ],
    ),
    (
        "the very count the admitted reshard is taking the group to",
        &[("NodeGroupCount", SHARDS_THE_WINNER_ASKS_FOR)],
    ),
];

/// Create one cluster mode enabled replication group of [`SHARDS_AT_FIRST`]
/// shards and let the clock settle it at `available`, which is the status a
/// reshard is admitted on.
async fn settled_group(emulator: &Emulator, case: &str, id: &str) {
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "a group two reshards race for"),
                ("Engine", state::DEFAULT_ENGINE),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("NumNodeGroups", SHARDS_AT_FIRST),
                ("ReplicasPerNodeGroup", "1"),
                ("AutomaticFailoverEnabled", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the group a row needs must be creatable, got {} {}",
        created.status, created.body
    );
    poll_replication_group_available(emulator, case, id).await;
}

/// The form pairs of one `ModifyReplicationGroupShardConfiguration` on `id`.
fn reshard_request(id: &str, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut pairs = params(&[("ReplicationGroupId", id), ("ApplyImmediately", "true")]);
    pairs.extend(params(extra));
    pairs
}

/// Release one reshard that takes the group to [`SHARDS_THE_WINNER_ASKS_FOR`]
/// shards and hand back the task serving it, still in flight: it answers only
/// once the admission it was given has been spent.
fn release_the_admitted_reshard(
    emulator: &Arc<Emulator>,
    id: &str,
) -> ::tokio::task::JoinHandle<crate::harness::Reply> {
    let emulator = Arc::clone(emulator);
    let request = reshard_request(id, &[("NodeGroupCount", SHARDS_THE_WINNER_ASKS_FOR)]);
    ::tokio::spawn(async move {
        emulator
            .call("ModifyReplicationGroupShardConfiguration", &request)
            .await
    })
}

/// Look again until the stored group reports an admission being taken on it, so
/// what a row sends next is sent INSIDE that admission rather than after a wait
/// of some fixed length. Bounded by [`SETTLE_DEADLINE`].
async fn wait_for_the_admission(emulator: &Emulator, case: &str, id: &str) {
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let admitting = emulator.with_state(|store| {
            store
                .replication_groups
                .get(id)
                .is_some_and(|group| group.reshard_admission_in_flight())
        });
        if admitting {
            return;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the reshard released on {id} never had an admission taken for it"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// How long a REPUBLISHED `modifying` status stands before the clock owes the
/// group `available` again ([`republish_modifying`]).
///
/// Long enough that the one call a row sends next reads the status it is about,
/// and far inside the deadline the row's settle poll is bounded by
/// ([`SETTLE_DEADLINE`]), so a row that had to republish still reaches
/// `available` by looking again rather than being pinned out of reach.
const REPUBLISHED_WORK: Duration = Duration::from_secs(5);

/// Put the group back in the status the admitted call published, if the clock
/// has already settled it.
///
/// The work a reshard starts out-lasts the call that asked for it
/// ([`state::RESHARD_WORK`]), so a reshard sent straight after that answer finds
/// the published `modifying` status; a host loaded enough to settle the group
/// first would otherwise have the row assert about the span instead of the GATE
/// it is about. What is written is exactly what the reshard left — the status,
/// and the clock owing `available` ([`REPUBLISHED_WORK`]) — so the row's own
/// settle poll afterwards still reaches `available` on its own.
fn republish_modifying(emulator: &Emulator, id: &str) {
    emulator.with_state(|store| {
        let Some(group) = store.replication_groups.get_mut(id) else {
            return;
        };
        if group.status == state::STATUS_MODIFYING {
            return;
        }
        group.status = state::STATUS_MODIFYING.to_string();
        group.pending_status = Some(state::PendingTransition {
            due: ::std::time::SystemTime::now() + REPUBLISHED_WORK,
            status: state::STATUS_AVAILABLE.to_string(),
        });
    });
}

#[::tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reshard_inside_an_admission_collides_and_one_after_the_answer_is_refused_on_the_status() {
    for (index, (case, extra)) in ARRIVING.iter().enumerate() {
        let emulator = Arc::new(Emulator::new());
        let id = format!("admission-collision-{index}");
        settled_group(&emulator, case, &id).await;

        // The reshard that is admitted. It answers only once its admission has
        // been spent, so everything below is sent while it is still in flight.
        let admitted = release_the_admitted_reshard(&emulator, &id);
        wait_for_the_admission(&emulator, case, &id).await;

        let collided = emulator
            .call(
                "ModifyReplicationGroupShardConfiguration",
                &reshard_request(&id, extra),
            )
            .await;
        assert_refusal(
            &format!("{case} inside the admission"),
            &collided,
            400,
            "InvalidReplicationGroupState",
            RESHARD_COLLISION_SENTENCE,
        );
        // The sentence tells the caller to retry and nothing of this run: a
        // client matching it byte for byte is handed neither the group it named
        // nor any count.
        let message = collided.error_message().to_string();
        assert!(
            !message.contains(&id) && !message.contains(SHARDS_THE_WINNER_ASKS_FOR),
            "case {case:?}: the collision sentence names neither the group nor a count, got \
             {message:?}"
        );

        let winner = admitted
            .await
            .expect("the admitted reshard must answer its caller");
        assert_eq!(
            winner.status, 200,
            "case {case:?}: the reshard that was admitted must be accepted, got {} {}",
            winner.status, winner.body
        );
        assert_eq!(
            winner.text("Status"),
            Some(state::STATUS_MODIFYING),
            "case {case:?}: the admitted reshard answers with the status it left the group in, \
             got {:?}",
            winner.text("Status")
        );

        // The same request, on the same group, now that the admitted call has
        // answered: the status it left is published, so the refusal states the
        // state a modification requires instead of the collision.
        republish_modifying(&emulator, &id);
        let published = emulator
            .call(
                "ModifyReplicationGroupShardConfiguration",
                &reshard_request(&id, extra),
            )
            .await;
        assert_refusal(
            &format!("{case} after the admitted call answered"),
            &published,
            400,
            "InvalidReplicationGroupState",
            MODIFY_STATE_SENTENCE,
        );

        // Only the admitted reshard's change is in the store, and the group
        // settles out of `modifying` on its own.
        let described = poll_replication_group_available(&emulator, case, &id).await;
        assert_eq!(
            described.all("NodeGroups/NodeGroup/NodeGroupId").len(),
            3,
            "case {case:?}: expected the admitted reshard's three shards, got {}",
            described.body
        );
    }
}

#[::tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_reshard_arriving_inside_one_admission_states_the_collision_sentence() {
    // One admission, several reshards arriving inside it: the collision is a
    // property of the admission being open, not of being the first to find it
    // open, so every one of them is told to try again.
    let emulator = Arc::new(Emulator::new());
    settled_group(&emulator, "several arrivals", "admission-burst").await;

    let admitted = release_the_admitted_reshard(&emulator, "admission-burst");
    wait_for_the_admission(&emulator, "several arrivals", "admission-burst").await;

    for (case, extra) in ARRIVING.iter() {
        let collided = emulator
            .call(
                "ModifyReplicationGroupShardConfiguration",
                &reshard_request("admission-burst", extra),
            )
            .await;
        assert_refusal(
            &format!("{case} among several inside one admission"),
            &collided,
            400,
            "InvalidReplicationGroupState",
            RESHARD_COLLISION_SENTENCE,
        );
    }

    let winner = admitted
        .await
        .expect("the admitted reshard must answer its caller");
    assert_eq!(
        winner.status, 200,
        "the reshard that was admitted must be accepted, got {} {}",
        winner.status, winner.body
    );

    // Not one of the refused reshards changed the group: it settles with the
    // shards the admitted one asked for.
    let described =
        poll_replication_group_available(&emulator, "several arrivals", "admission-burst").await;
    assert_eq!(
        described.all("NodeGroups/NodeGroup/NodeGroupId").len(),
        3,
        "expected the admitted reshard's three shards, got {}",
        described.body
    );
}
