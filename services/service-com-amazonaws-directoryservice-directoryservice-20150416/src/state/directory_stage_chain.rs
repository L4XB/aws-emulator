// SPDX-License-Identifier: CC0-1.0

//! THE STAGE CHAIN A DIRECTORY CREATE OWES, and the clock that walks it.
//!
//! A create ([`CreateDirectory`, `CreateMicrosoftAD`, `ConnectDirectory`, `CreateHybridAD`])
//! is answered while the directory is still being built, so the stage it hands back is a
//! transient value of the modelled `DirectoryStage` enum and the stages after it are owed to
//! the CLOCK rather than to any later call: the request is accepted
//! ([`super::STAGE_REQUESTED`]), the directory's servers then come up
//! ([`super::STAGE_CREATING`]) and only then is it in service ([`super::STAGE_ACTIVE`]), which
//! is the value the chain SETTLES on.
//!
//! The two values before it are the only ones a directory being built is reported in, so the
//! first stage a client that waits a create out — polling until the stage leaves the
//! in-progress values, the documented way to wait — is told is the settled one. No value of
//! the enum rests between the build and service: a directory is being built until it is in
//! service.
//!
//! This module owns that walk, in one function with no state of its own ([`walk`]), so the
//! rule is stated once:
//!
//! * a step falls due at the instant the step before it stored, so every step the clock has
//!   already made due is materialised at once, however long after the create the record is
//!   first looked at;
//! * the instant a stage was REACHED is the instant its step fell DUE — not the instant
//!   somebody read the record — so every reader of a given stage is told the same instant,
//!   and reading again (or reading late) moves neither the stage nor that instant;
//! * only the transient stages of THIS chain are walked, so a record no walk moves on
//!   (a stage this service does not advance a directory out of) is left exactly as it is;
//! * the legs divide the span the CHAIN owes ([`super::DIRECTORY_CREATE_CHAIN_SPAN`]) between
//!   them, so the instant a create settles on `Active` is the chain's
//!   ([`super::directory_active_at`]) and reporting one more stage of the walk does not push
//!   it back.
//!
//! `DirectoryDescription$Stage` ("The current stage of the directory") and
//! `DirectoryDescription$StageLastUpdatedDateTime` ("The date and time when the stage was
//! last updated") are projected straight off what this walk leaves on the record, which is
//! why a read of a directory reports the stage without deciding it.

use super::*;

/// Where the chain a create owes has got to at `now`.
///
/// `stage` is the stage the record reports and `due_at` the instant its next step falls due
/// ([`Directory::stage_due_at`], `None` once the chain has run out). The answer is `None`
/// when there is nothing to materialise — no step is due, or the record's stage is not one
/// this chain walks — and otherwise the stage to report, the instant that stage was reached,
/// and the instant the step after it falls due.
///
/// It decides nothing from the current time beyond WHICH steps are already due: the instants
/// it reports are the ones the create stored, so a caller that materialises the chain an hour
/// late reports exactly what a caller that materialised it on time reported.
pub(crate) fn walk(
    stage: &str,
    due_at: Option<SystemTime>,
    now: SystemTime,
) -> Option<(&'static str, SystemTime, Option<SystemTime>)> {
    let mut stage = stage;
    let mut due = due_at?;
    let mut walked = None;
    loop {
        if now < due {
            return walked;
        }
        // The step each transient stage of the chain owes, and when the one after it falls
        // due: the build window opens when the request is accepted, and the chain has run out
        // when that window closes and the directory is in service.
        let (reached, next_due) = match stage {
            STAGE_REQUESTED => (STAGE_CREATING, Some(due + DIRECTORY_CREATING_SPAN)),
            STAGE_CREATING => (STAGE_ACTIVE, None),
            _ => return walked,
        };
        walked = Some((reached, due, next_due));
        stage = reached;
        match next_due {
            Some(after) => due = after,
            None => return walked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant a create ran, which every row below stores its steps' due instants off.
    /// An arbitrary fixed point, so no case depends on when the test runs.
    const CREATED_AT: SystemTime = SystemTime::UNIX_EPOCH;

    /// The legs of the chain, as offsets from [`CREATED_AT`]: the request being accepted,
    /// then the window the servers come up in and the directory is brought into service.
    fn requested_until() -> Duration {
        DIRECTORY_REQUESTED_SPAN
    }

    /// The offset from [`CREATED_AT`] at which the whole chain has run out and the directory
    /// is in service.
    fn chain_until() -> Duration {
        requested_until().saturating_add(DIRECTORY_CREATING_SPAN)
    }

    /// A value of the modelled `DirectoryStage` enum that this chain does not walk — the one
    /// between a finished build and service, which no create of this service rests on: a
    /// directory being built is reported as being built until it is in service. A record
    /// carrying it is therefore left exactly as it is.
    const STAGE_NOT_OF_THIS_CHAIN: &str = "Created";

    /// What a walk materialises, with its instants as offsets from the create: the stage
    /// reached, when it was reached, and when the step after it falls due.
    type Materialised = (&'static str, Duration, Option<Duration>);

    /// One row of the table below: the record a walk is asked about, the look it is asked
    /// at, and what it has to materialise. Every instant is an offset from the create, so a
    /// row states the rule and not a clock reading.
    struct Row {
        case: &'static str,
        /// The stage the record reports when the walk is asked.
        stage: &'static str,
        /// When the record's next step falls due; `None` for a record with none left.
        due_at: Option<Duration>,
        /// When the record is looked at.
        looked_at: Duration,
        /// What the walk materialises, or `None` when there is nothing to materialise.
        materialises: Option<Materialised>,
    }

    /// An hour, and a day: two looks taken far later than any span the chain publishes, so a
    /// stage reported as reached when the LOOK happened cannot pass for one reported as
    /// reached when its step fell due.
    const AN_HOUR: Duration = Duration::from_secs(60 * 60);
    const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

    /// RULE: every step of the chain the clock has already made due is materialised, each
    /// stage is reported as reached at the instant its step fell DUE rather than at the
    /// instant of the look, and a stage outside this chain is left alone.
    #[test]
    fn a_step_is_reached_at_the_instant_it_fell_due_however_late_it_is_looked_at() {
        // The rows differ along the stage the record reports, whether its next step is due
        // yet, and how far past due the look is taken — including one taken before the first
        // step, looks taken exactly ON each step's due instant, and two taken long after the
        // whole chain had run out.
        let rows: [Row; 14] = [
            Row {
                case: "the create's own instant",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: Duration::ZERO,
                materialises: None,
            },
            Row {
                case: "a moment before the first step falls due",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: requested_until().saturating_sub(Duration::from_millis(1)),
                materialises: None,
            },
            Row {
                case: "the instant the first step falls due",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: requested_until(),
                materialises: Some((STAGE_CREATING, requested_until(), Some(chain_until()))),
            },
            Row {
                case: "inside the window the servers come up in",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: requested_until().saturating_add(DIRECTORY_CREATING_SPAN / 2),
                materialises: Some((STAGE_CREATING, requested_until(), Some(chain_until()))),
            },
            Row {
                case: "a moment before the directory is in service",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: chain_until().saturating_sub(Duration::from_millis(1)),
                materialises: Some((STAGE_CREATING, requested_until(), Some(chain_until()))),
            },
            Row {
                case: "a first look taken after the whole chain had run out",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: chain_until(),
                materialises: Some((STAGE_ACTIVE, chain_until(), None)),
            },
            Row {
                case: "a look an hour after the chain ran out",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: chain_until().saturating_add(AN_HOUR),
                materialises: Some((STAGE_ACTIVE, chain_until(), None)),
            },
            Row {
                case: "a look a day after the chain ran out",
                stage: STAGE_REQUESTED,
                due_at: Some(requested_until()),
                looked_at: chain_until().saturating_add(A_DAY),
                materialises: Some((STAGE_ACTIVE, chain_until(), None)),
            },
            Row {
                case: "a record already in the build, still building",
                stage: STAGE_CREATING,
                due_at: Some(chain_until()),
                looked_at: chain_until().saturating_sub(Duration::from_millis(1)),
                materialises: None,
            },
            Row {
                case: "a record already in the build, at its own due instant",
                stage: STAGE_CREATING,
                due_at: Some(chain_until()),
                looked_at: chain_until(),
                materialises: Some((STAGE_ACTIVE, chain_until(), None)),
            },
            Row {
                case: "a record already in the build, looked at a day late",
                stage: STAGE_CREATING,
                due_at: Some(chain_until()),
                looked_at: chain_until().saturating_add(A_DAY),
                materialises: Some((STAGE_ACTIVE, chain_until(), None)),
            },
            Row {
                case: "a directory in service, with no step left",
                stage: STAGE_ACTIVE,
                due_at: None,
                looked_at: chain_until().saturating_add(AN_HOUR),
                materialises: None,
            },
            Row {
                case: "a stage no walk moves on",
                stage: STAGE_IMPAIRED,
                due_at: Some(requested_until()),
                looked_at: chain_until().saturating_add(AN_HOUR),
                materialises: None,
            },
            Row {
                case: "a modelled stage this chain does not walk",
                stage: STAGE_NOT_OF_THIS_CHAIN,
                due_at: Some(requested_until()),
                looked_at: chain_until().saturating_add(AN_HOUR),
                materialises: None,
            },
        ];

        for row in rows {
            let case = row.case;
            let actual = walk(
                row.stage,
                row.due_at.map(|at| CREATED_AT + at),
                CREATED_AT + row.looked_at,
            );
            let expected = row.materialises.map(|(reached, at, next)| {
                (reached, CREATED_AT + at, next.map(|at| CREATED_AT + at))
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the walk to materialise {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: materialising the chain is idempotent at a given instant — the stage a walk
    /// just reported is a stage the next walk at the same instant finds nothing to do for —
    /// so a record that is read twice reports the same stage and the same instant twice.
    #[test]
    fn walking_the_chain_again_at_the_same_instant_changes_nothing() {
        // (case, when the record is looked at) — one look inside each leg's aftermath and one
        // long past the end of the chain.
        for (case, looked_at) in [
            ("the first step", requested_until()),
            (
                "the build",
                requested_until().saturating_add(DIRECTORY_CREATING_SPAN / 2),
            ),
            ("the end of the chain", chain_until()),
            (
                "long past the end of the chain",
                chain_until().saturating_add(AN_HOUR),
            ),
        ] {
            let now = CREATED_AT + looked_at;
            let first = walk(STAGE_REQUESTED, Some(CREATED_AT + requested_until()), now);
            let (reached, at, next_due) = first.unwrap_or_else(|| {
                panic!("case {case:?}: expected the walk to materialise a step by {looked_at:?}")
            });
            let again = walk(reached, next_due, now);
            assert!(
                again.is_none(),
                "case {case:?}: expected a second walk at the same instant to find nothing \
                 due, got {again:?} after {reached} at {at:?}"
            );
        }
    }
}
