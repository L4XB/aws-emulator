// SPDX-License-Identifier: CC0-1.0

//! WHAT THE DOCUMENTED WAIT READS: the stage a client that polls a create OUT is told.
//!
//! A directory create answers a `DirectoryId` and no status at all, so the documented way to
//! wait one out is to poll `DescribeDirectories` until the directory's `Stage` leaves the
//! values that say it is still being built, and to act on whatever stage that first look
//! reports.
//!
//! RULE: the stage a create settles on is the one a directory in service carries, and it is
//! the FIRST stage such a poll is told — a directory is reported as still being built
//! (`Requested` while the request is accepted, `Creating` while its servers come up) right up
//! to the instant it is in service, so no other value of the modelled `DirectoryStage` enum
//! rests between the build and service and a client that waits the build out never has to
//! decide what a third value would mean.
//!
//! Why the clock is SUPPLIED rather than waited for: the materialisation seam every reporting
//! operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so a
//! client's cadence is modelled by WHERE its probes land rather than by sleeping between them,
//! and no case depends on how fast the host runs. Everything else is the client's own path:
//! the create and the reads are the modelled operations, over the wire.
//!
//! Neighbours, so no rule is pinned twice: `create_walk_reports_every_modelled_stage` owns the
//! stage each leg of the chain is reported in, `stage_settles_at_a_clients_poll_cadence` owns
//! what ONE late look is told, and `directory_build_stages` owns the refusals the build gates.
//! What is this suite's own is the value the wait ENDS on, at the cadences clients wait at.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_directoryservice_directoryservice_20150416::state;

use crate::directory_lifecycle::{describe_one, string};
use crate::harness::{
    chain_runs_out, clock_reaches, creates, ok, reported_instant, service_with_its_store,
};

/// The stages that say a directory is still being built — the values a client's wait polls
/// THROUGH, and so the ones its predicate excludes.
const STILL_BEING_BUILT: [&str; 2] = [state::STAGE_REQUESTED, state::STAGE_CREATING];

/// The slack every look is taken with: the wire carries an instant truncated to the
/// millisecond, so an offset added to the instant the record reports lands just BEFORE the one
/// it stands for. One millisecond later keeps a look that is meant to land ON a leg's due
/// instant on the due side of it, and is far inside every leg of the chain.
const WIRE_RESOLUTION: Duration = Duration::from_millis(1);

/// How far apart two instants the wire reports in seconds may be and still count as the same
/// instant: the wire carries a timestamp as seconds with a fraction, and the instants this
/// suite computes go through that same `f64`.
const SAME_INSTANT: f64 = 1e-3;

/// How many looks a wait may take before the case gives up: far more than any cadence below
/// needs, so the bound catches a chain that never settles instead of timing one that does.
const MOST_LOOKS: usize = 1_000;

/// The cadences a client's wait is graded at — how long it leaves between looks. They span
/// the sub-second polling a programmatic waiter does, the few seconds a hand-written poll
/// leaves, and the tens of seconds a waiter's published interval leaves; the shortest are
/// finer than every leg the chain publishes and the longest coarser than the whole chain.
const CADENCES: [Duration; 6] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(20),
];

/// RULE: polling a create out — looking again until the directory's stage leaves the values
/// that say it is still being built — reads the stage a directory in service carries, reported
/// as reached at the instant the chain ran out.
///
/// The rows differ along what the rule generalises over: which create answered the directory
/// early (every directory type whose create answers before its servers exist) and how long the
/// waiting client leaves between looks, from a quarter of a second to twenty.
#[tokio::test]
async fn polling_a_create_out_reads_the_stage_a_directory_in_service_carries() {
    for (index, cadence) in CADENCES.into_iter().enumerate() {
        for (kind, operation, body) in creates(&format!("wait{index}.sim2real.test")) {
            let case = &format!("{kind}, a client looking again every {cadence:?}");
            let (router, engine) = service_with_its_store();

            let answered = ok(&router, operation, body, case).await;
            let directory_id = string(&answered, "DirectoryId", case);

            // The create's own instant, as the record itself reports it: every look below is
            // computed from it, so the case states a cadence rather than a reading of this
            // test's clock.
            let described = describe_one(&router, &directory_id, case).await;
            let launched = reported_instant(&described, "LaunchTime", case);
            let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(launched);

            let mut observed: Vec<String> = Vec::new();
            let mut settled = json!({});
            for look in 0..MOST_LOOKS {
                let at = cadence
                    .checked_mul(u32::try_from(look).unwrap_or(u32::MAX))
                    .unwrap_or(cadence);
                clock_reaches(&engine, created_at + at + WIRE_RESOLUTION);
                let described = describe_one(&router, &directory_id, case).await;
                let stage = string(&described, "Stage", case);
                if !STILL_BEING_BUILT.contains(&stage.as_str()) {
                    settled = described;
                    observed.push(stage);
                    break;
                }
                observed.push(stage);
            }

            let reached = observed.last().map(String::as_str).unwrap_or_default();
            assert_eq!(
                reached,
                state::STAGE_ACTIVE,
                "case {case:?}: expected the wait to end on the stage a directory in service \
                 carries, it read {observed:?}"
            );

            // The wait WAITED: a create is answered before the directory exists, so the look
            // that ends it is not the first one.
            assert!(
                observed.len() > 1,
                "case {case:?}: expected the create to be answered while the directory was \
                 still being built, the first look read {observed:?}"
            );
            // And every look before it read one of the values that say so — nothing else rests
            // between the build and service.
            let through: Vec<&str> = observed[..observed.len() - 1]
                .iter()
                .map(String::as_str)
                .collect();
            assert!(
                through
                    .iter()
                    .all(|stage| STILL_BEING_BUILT.contains(stage)),
                "case {case:?}: expected every look before the wait ended to read one of \
                 {STILL_BEING_BUILT:?}, it read {observed:?}"
            );

            // The stage it ends on is reported as reached when the CHAIN ran out, not when the
            // look that found it landed — the cadences differ per row, the instant does not.
            let updated = reported_instant(&settled, "StageLastUpdatedDateTime", case);
            let expected = launched + chain_runs_out().as_secs_f64();
            assert!(
                (updated - expected).abs() < SAME_INSTANT,
                "case {case:?}: expected the settled stage to be reported as reached at the \
                 end of the chain ({expected}), got {updated}"
            );

            // A client looking again more often than the chain's legs are long observes BOTH
            // of the values that say the directory is still being built: the gate each of them
            // keeps shut stays reachable to it.
            let finer_than_every_leg = cadence <= state::DIRECTORY_REQUESTED_SPAN
                && cadence <= state::DIRECTORY_CREATING_SPAN;
            if finer_than_every_leg {
                for stage in STILL_BEING_BUILT {
                    assert!(
                        through.contains(&stage),
                        "case {case:?}: expected a client looking again every {cadence:?} to \
                         observe {stage}, it read {observed:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the stage a create settles on stays put — the chain is walked by the clock alone, so
/// reading a settled directory again, however long after, reports the same stage and the same
/// instant.
///
/// The rows differ along which create answered the directory early and how long after the
/// chain ran out the later looks are taken.
#[tokio::test]
async fn the_settled_stage_stays_put_however_often_and_however_late_it_is_read() {
    // How long after the chain ran out the later looks land: one straight after it, one a
    // minute later, one an hour later and one a day later.
    let later: [Duration; 4] = [
        Duration::ZERO,
        Duration::from_secs(60),
        Duration::from_secs(60 * 60),
        Duration::from_secs(24 * 60 * 60),
    ];

    for (index, (kind, operation, body)) in creates("rest.sim2real.test").into_iter().enumerate() {
        let case = &format!("{kind}, the stage the chain rests on");
        let (router, engine) = service_with_its_store();
        let mut body = body;
        body["Name"] = json!(format!("rest{index}.sim2real.test"));

        let answered = ok(&router, operation, body, case).await;
        let directory_id = string(&answered, "DirectoryId", case);
        let described = describe_one(&router, &directory_id, case).await;
        let launched = reported_instant(&described, "LaunchTime", case);
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(launched);

        clock_reaches(&engine, created_at + chain_runs_out() + WIRE_RESOLUTION);
        let first = describe_one(&router, &directory_id, case).await;
        assert_eq!(
            first["Stage"],
            json!(state::STAGE_ACTIVE),
            "case {case:?}: expected the chain to have settled at its own instant, got {first}"
        );

        for after in later {
            clock_reaches(
                &engine,
                created_at + chain_runs_out() + after + WIRE_RESOLUTION,
            );
            let again = describe_one(&router, &directory_id, case).await;
            assert_eq!(
                again["Stage"], first["Stage"],
                "case {case:?}: expected a look {after:?} after the chain ran out to report the \
                 same stage, got {again}"
            );
            assert_eq!(
                again["StageLastUpdatedDateTime"], first["StageLastUpdatedDateTime"],
                "case {case:?}: expected a look {after:?} after the chain ran out to report the \
                 same instant, got {again}"
            );
        }
    }
}
