// SPDX-License-Identifier: CC0-1.0

//! What a CHAIN of containers run one after another costs a client that is waiting for the last
//! of their verdicts, when each of their programs NAMES a wait of its own.
//!
//! RULE under test: **the wall clock this emulator spends on one wait a container's program names
//! is its own bounded reading of those seconds and never the seconds themselves — past the window
//! a client WATCHING what the container holds samples that hold over, the reading is strictly
//! SHORTER than the wait named, while never falling inside that window — so a client whose own
//! work is SERIALISED behind a chain of such containers (one per index of an array ordered by a
//! dependency, one per turn of a queue that admits one at a time, one per unit of a scarce
//! resource) reaches the LAST of their verdicts inside one budget of its own, and not only the
//! first.**
//!
//! Both halves of that reading are the same function, `state::wait_ceiling`: `sleep` is specified
//! to "suspend execution for at least the integral number of seconds specified by the `time`
//! operand" (POSIX), so the seconds a program names are work it declares and the container has
//! not ended while one of its waits is outstanding — but the seconds are the REQUEST's own words,
//! so what they cost of this emulator's wall clock is a reading of them and not the number
//! itself. A reading that answered the named seconds in full handed the request the wall clock of
//! every client behind that container: a chain of a handful of links spent the best part of a
//! minute before the first one of them was even over.
//!
//! What this suite adds over [`crate::container_wait_ceiling`], which pins the reading of ONE
//! wait row by row, is the consequence for the CHAIN — the shape every serialising client of this
//! emulator has, and the one the reading is sized against. The end-to-end faces of it are pinned
//! where the chains are really run: `service-com-amazonaws-batch-awsbatchv20160810`'s
//! `sequential_array_children_run_in_index_order.rs` (the children of one array, ordered by a
//! `SEQUENTIAL` dependency onto capacity that would have held them all at once) and
//! `core/router/tests/all/batch_held_unit_outlasts_a_clients_reads.rs` (two claimants of a single
//! consumable unit, read while one of them holds it).
//!
//! Nothing here asserts on elapsed time and nothing sleeps: the rule is a pure function of the
//! seconds a wait names, so the rows state chains of it and the invariants are swept across the
//! whole range rather than sampled at random.

use std::time::Duration;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    wait_ceiling, CONTAINER_WORK_SPAN,
};

/// One budget a client holds itself to for the whole chain it is waiting behind.
///
/// A minute, which is the order of a client's own patience for a workload it submitted and then
/// polls — and the whole point of the reading under test: the chain's verdicts have to arrive
/// inside a budget of the CLIENT's rather than inside one the request's own seconds decide.
const CLIENT_BUDGET: Duration = Duration::from_secs(60);

/// The window a client WATCHING one container's hold samples it over: half a dozen reads, about a
/// second apart, which is the cadence such a client is driven at (the suites that read a held
/// consumable unit sample it exactly so). The reading may never answer less than this for a wait
/// that names at least this much, because a hold that ran out inside the window would read as
/// released while the client was still watching it held.
const WATCHING_WINDOW: Duration = Duration::from_secs(6);

/// What ONE link of a chain costs beside the wait its program names: the spans its own control
/// plane takes to place it, to start the task its container runs as and to report the verdict the
/// next link waits for.
///
/// Two of this emulator's work spans, which is the order those transitions take; it is in the
/// budget arithmetic below so that what is asserted is the client's whole wait and not the waits
/// alone.
const LINK_CONTROL_PLANE: Duration = Duration::from_secs(CONTAINER_WORK_SPAN.as_secs() * 2);

/// One row: a chain of containers run one after another, and the seconds each one's program names.
struct Chain {
    case: &'static str,
    /// How many containers the client's work is serialised behind.
    links: u32,
    /// The seconds the wait in each link's program names.
    names_seconds: u64,
}

/// The rows differ along what the rule generalises over: HOW MANY links the chain has and HOW
/// MANY seconds each link names — including a link that names exactly the watching window, where
/// the floor under the reading decides, and one that names half a minute, where a third of the
/// seconds named decides instead.
const CHAINS: &[Chain] = &[
    Chain {
        // The shape of an array whose children are ordered one at a time by a dependency.
        case: "three links each naming fifteen seconds",
        links: 3,
        names_seconds: 15,
    },
    Chain {
        case: "four links each naming ten seconds",
        links: 4,
        names_seconds: 10,
    },
    Chain {
        // Past three times the window, so the ordered reading rather than the floor decides.
        case: "two links each naming half a minute",
        links: 2,
        names_seconds: 30,
    },
    Chain {
        // Exactly at the window, which is the shortest wait the reading never shortens.
        case: "four links each naming the watching window",
        links: 4,
        names_seconds: 6,
    },
];

/// RULE: the last verdict of a chain of containers whose programs each name a wait arrives inside
/// one budget of the client's — the chain pays this emulator's reading of those seconds per link,
/// never the seconds themselves.
#[test]
fn a_chain_of_named_waits_reaches_its_last_verdict_inside_one_client_budget() {
    for chain in CHAINS {
        let case = chain.case;
        let named = Duration::from_secs(chain.names_seconds);
        let spends = wait_ceiling(named);
        let per_link = spends.saturating_add(LINK_CONTROL_PLANE);
        let whole = per_link.saturating_mul(chain.links);
        assert!(
            whole <= CLIENT_BUDGET,
            "case {case:?}: a client serialised behind {} container(s) each naming {named:?} must \
             reach the last verdict inside {CLIENT_BUDGET:?}, got {whole:?} ({spends:?} of wait \
             plus {LINK_CONTROL_PLANE:?} of control plane per link)",
            chain.links
        );
        assert!(
            spends >= named.min(WATCHING_WINDOW),
            "case {case:?}: one link's hold must outlast the {WATCHING_WINDOW:?} a watching \
             client samples it over, got {spends:?} for {named:?}"
        );
        assert!(
            spends <= named,
            "case {case:?}: a wait may never spend more than it named, got {spends:?} for \
             {named:?}"
        );
    }
}

/// RULE, as the invariant the chains above follow from, swept across the whole range in steps far
/// finer than the work span rather than sampled: a wait NAMING more than the window a watching
/// client samples a hold over is never spent in full — that is what bounds the chain by this
/// emulator's spans instead of by the request's seconds — while no wait is ever shortened into
/// that window, and a longer wait never spends less.
#[test]
fn every_wait_past_the_watching_window_is_spent_short_of_the_seconds_it_named() {
    let mut previous = Duration::ZERO;
    for step in 0..=600_u64 {
        let named = Duration::from_millis(step * 200);
        let spends = wait_ceiling(named);
        assert!(
            spends <= named,
            "case a wait of {named:?}: may never spend more than it named, got {spends:?}"
        );
        assert!(
            spends >= named.min(WATCHING_WINDOW),
            "case a wait of {named:?}: a hold must outlast the {WATCHING_WINDOW:?} a watching \
             client samples it over, got {spends:?}"
        );
        if named > WATCHING_WINDOW {
            assert!(
                spends < named,
                "case a wait of {named:?}: the seconds a request named are never spent in full \
                 past {WATCHING_WINDOW:?}, got {spends:?}"
            );
        }
        assert!(
            spends >= previous,
            "case a wait of {named:?}: a longer wait may never spend less, got {spends:?} after \
             {previous:?}"
        );
        previous = spends;
    }
}
