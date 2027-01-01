// SPDX-License-Identifier: CC0-1.0

//! THE STAGE A CLIENT THAT ONLY POLLS IS TOLD, AT THE CADENCE SUCH A CLIENT POLLS AT.
//!
//! A directory create is answered BEFORE the directory exists, so the only readiness signal
//! a client has is the `Stage` the reporting read projects off the lifecycle record
//! (`CreateMicrosoftAD`/`CreateDirectory` answer a `DirectoryId` and no status at all). The
//! stages after the call are owed to the CLOCK, and this suite grades what the clock owes as
//! a reader is TOLD it:
//!
//! RULE: the stage a read reports is the stage the clock had already made due at the instant
//! of the look, and the instant it reports that stage as reached at is the instant that step
//! fell DUE — never the instant of the look. So a client whose probes are seconds or minutes
//! apart (the cadence a waiter polls a create at, not the milliseconds a test can poll at)
//! reads the SETTLED stage on its first probe after the chain the create owes has run out,
//! however long after the create that probe lands, and reading again moves neither the stage
//! nor that instant.
//!
//! Why the clock is SUPPLIED here rather than waited for: the materialisation seam every
//! reporting operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so
//! each probe cadence below — up to a look taken a whole day after the create — is graded
//! without a test sleeping for one and without any case depending on how fast the host runs.
//! Everything else is the client's own path: the create and the read are the modelled
//! operations, over the wire, and the stage and instant asserted are the ones the
//! `DescribeDirectories` projection reports.
//!
//! Neighbours, so no rule is pinned twice: `directory_build_stages` and `polled_lifecycles`
//! own the WALK a fast poller observes (that every stage of the chain is passed through, in
//! order), and `directory_create_settles_for_a_polling_client` owns the join with the data
//! plane a settled directory fronts. What is this suite's own is the CADENCE: that the
//! settled stage is what a probe taken LATE is told, off the stored record, with the instant
//! the chain really ran out.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_directoryservice_directoryservice_20150416::state;

use crate::directory_lifecycle::{describe_one, string};
use crate::harness::{
    chain_runs_out, clock_reaches, creates, ok, reported_instant, service_with_its_store, AN_HOUR,
    A_DAY, WAITER_INTERVAL,
};

/// How far apart two instants the wire reports in seconds may be and still count as the same
/// instant: the wire carries a timestamp as seconds with a fraction, and the instants this
/// suite computes go through that same `f64`, so the comparison is made to the millisecond
/// rather than bit for bit.
const SAME_INSTANT: f64 = 1e-3;

/// The slack a look computed from a reported instant is taken with: the wire carries an
/// instant truncated to the millisecond, so an offset added to the instant the record reports
/// lands just BEFORE the one it stands for. One millisecond later keeps a look that is meant
/// to land ON a step's due instant on the due side of it, and is far inside every span of the
/// chain, so no row is turned into another row by it.
const WIRE_RESOLUTION: Duration = Duration::from_millis(1);

/// One probe of the table: when a client's poll looks, and what the record has to tell it.
struct Probe {
    case: &'static str,
    /// How long after the create the look is taken.
    at: Duration,
    /// The stage the look has to be told.
    stage: &'static str,
    /// How long after the create that stage was REACHED — the instant
    /// `StageLastUpdatedDateTime` has to report, whatever the instant of the look.
    reached: Duration,
}

/// The probes the rule is graded over: one taken at the create's own instant, one inside each
/// leg of the chain, one exactly as the chain runs out, one at the interval a client's waiter
/// looks again at, and two taken long after everything was due.
fn probes() -> Vec<Probe> {
    vec![
        Probe {
            case: "a look at the create's own instant",
            at: Duration::ZERO,
            stage: state::STAGE_REQUESTED,
            reached: Duration::ZERO,
        },
        Probe {
            case: "a look inside the leg the request is accepted in",
            at: state::DIRECTORY_REQUESTED_SPAN / 2,
            stage: state::STAGE_REQUESTED,
            reached: Duration::ZERO,
        },
        Probe {
            case: "a look the instant the servers start coming up",
            at: state::DIRECTORY_REQUESTED_SPAN,
            stage: state::STAGE_CREATING,
            reached: state::DIRECTORY_REQUESTED_SPAN,
        },
        Probe {
            case: "a look inside the window the servers come up in",
            at: state::DIRECTORY_REQUESTED_SPAN
                .saturating_add(state::DIRECTORY_CREATING_SPAN / 2),
            stage: state::STAGE_CREATING,
            reached: state::DIRECTORY_REQUESTED_SPAN,
        },
        Probe {
            case: "a look a moment before the directory is in service",
            at: chain_runs_out().saturating_sub(Duration::from_millis(2)),
            stage: state::STAGE_CREATING,
            reached: state::DIRECTORY_REQUESTED_SPAN,
        },
        Probe {
            case: "a look the instant the chain runs out",
            at: chain_runs_out(),
            stage: state::STAGE_ACTIVE,
            reached: chain_runs_out(),
        },
        Probe {
            case: "a waiter's next look after the create",
            at: WAITER_INTERVAL,
            stage: state::STAGE_ACTIVE,
            reached: chain_runs_out(),
        },
        Probe {
            case: "a look an hour after the create",
            at: AN_HOUR,
            stage: state::STAGE_ACTIVE,
            reached: chain_runs_out(),
        },
        Probe {
            case: "a look a day after the create",
            at: A_DAY,
            stage: state::STAGE_ACTIVE,
            reached: chain_runs_out(),
        },
    ]
}

/// RULE: a client that only polls is told the stage the CLOCK had already made due at the
/// instant of its look, reported as reached at the instant that step fell due — so its first
/// probe after the chain a create owes has run out reads the settled stage, whatever cadence
/// it polls at, and reading again moves neither the stage nor the instant.
///
/// The rows differ along what the rule generalises over: which create answered the directory
/// early (two directory types), and how far after the create the look is taken — at the
/// create's own instant, inside each leg of the chain, exactly as the chain runs out, at the
/// interval a client's waiter looks again at, and an hour and a day later.
#[tokio::test]
async fn a_poll_is_told_the_stage_the_clock_made_due_however_late_it_looks() {
    for (index, probe) in probes().into_iter().enumerate() {
        for (kind, operation, body) in creates(&format!("poll{index}.sim2real.test")) {
            let case = &format!("{kind}, {}", probe.case);
            let (router, engine) = service_with_its_store();

            let answered = ok(&router, operation, body, case).await;
            let directory_id = string(&answered, "DirectoryId", case);

            // The create's own instant, as the record itself reports it: every probe of this
            // row is computed from it, so the case states an offset from the create rather
            // than a reading of this test's clock.
            let described = describe_one(&router, &directory_id, case).await;
            let launched = reported_instant(&described, "LaunchTime", case);
            let look = SystemTime::UNIX_EPOCH
                + Duration::from_secs_f64(launched)
                + probe.at
                + WIRE_RESOLUTION;

            clock_reaches(&engine, look);
            let described = describe_one(&router, &directory_id, case).await;

            assert_eq!(
                described["Stage"],
                json!(probe.stage),
                "case {case:?}: expected the stage the clock had made due by {:?} after the \
                 create, got {described}",
                probe.at
            );
            let reported = reported_instant(&described, "StageLastUpdatedDateTime", case);
            let expected = launched + probe.reached.as_secs_f64();
            assert!(
                (reported - expected).abs() < SAME_INSTANT,
                "case {case:?}: expected {} to be reported as reached {:?} after the create \
                 ({expected}), got {reported}",
                probe.stage,
                probe.reached
            );

            // Reading again at the same instant changes nothing: the stage a read reports is
            // the one the record carries, not one the read decided.
            let again = describe_one(&router, &directory_id, case).await;
            assert_eq!(
                again["Stage"], described["Stage"],
                "case {case:?}: expected a second read to report the same stage, got {again}"
            );
            assert_eq!(
                again["StageLastUpdatedDateTime"], described["StageLastUpdatedDateTime"],
                "case {case:?}: expected a second read to report the same instant, got {again}"
            );
        }
    }
}
