// SPDX-License-Identifier: CC0-1.0

//! The CLOCK that drives this service's jobs, and the DRAIN every job-plane call makes.
//!
//! One pass, in one place: the transitions the clock has already made due are materialised
//! ([`ComAmazonawsBatchAwsbatchv20160810State::materialize_due`]), and what those transitions
//! left for another service — or for a program this service performs itself — is settled with
//! this store's lock released, beside the job state changes they owe EventBridge
//! ([`job_publication`]). A handler reaches that pass through
//! [`publish_job_state_changes`]; the in-process pump ([`drive_job_clock`]) reaches the same
//! one with no request behind it, so a client that watches a job through EventBridge alone
//! still sees every move.

use super::*;

mod job_publication;
pub use job_publication::*;

/// The shortest one wake-up of the clock pump waits.
///
/// A due instant already in the past is materialised on the NEXT wake-up, not on
/// this one's instant, so the pump always hands the runtime back and a wake-up
/// that materialises nothing cannot turn the loop into a spin. It is far below
/// [`JOB_PHASE_MILLIS`], so it never delays a transition noticeably.
const MIN_CLOCK_WAIT_MILLIS: i64 = 5;

/// The longest one wake-up of the clock pump waits before it looks at the store
/// again.
///
/// Every transition this service owes falls due [`JOB_PHASE_MILLIS`] after the one
/// before it, so a wait is never near this value; it is a backstop, so a due
/// instant far in the future cannot park the pump indefinitely.
const MAX_CLOCK_WAIT_MILLIS: i64 = 5_000;

/// How many wake-ups one pump makes before it stands down.
///
/// A backstop, not a budget: the transitions the store owes are already finite
/// (each job makes at most a handful, and the store is capped by
/// [`limits::MAX_JOBS`]), and every wake-up either materialises a transition or
/// clears the due instant that woke it. The cap guarantees termination even if a
/// later change left a due instant that materialising does not clear, and the next
/// submit starts a fresh pump.
const MAX_CLOCK_WAKE_UPS: usize = 10_000;

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The earliest instant at which this store owes ANY transition
    /// ([`Self::materialize_due`]), or `None` when it owes none.
    ///
    /// Not only a job's. What the clock owes this service is every transient status it
    /// stored: a compute environment or a job queue leaving `CREATING`/`UPDATING` for
    /// `VALID` or stopping existing, a quota share or a service environment doing the
    /// same, the next move of a container job (held in the due index, so that one costs a
    /// lookup) and the next move of a service job. Each of them is materialised by
    /// [`Self::materialize_due`] and by nothing else, so each of them is an instant the
    /// clock pump ([`drive_job_clock`]) has to wait for — a compute environment whose
    /// settling is owed RELEASES the jobs resting on its queues
    /// ([`ComAmazonawsBatchAwsbatchv20160810State::rearm_resting_jobs`]), which is a move
    /// no job's own due instant records yet.
    ///
    /// Costs one lookup of the due index plus one walk of each of the stores
    /// `materialize_due` itself walks, which [`limits::MAX_COMPUTE_ENVIRONMENTS`],
    /// [`limits::MAX_JOB_QUEUES`], [`limits::MAX_SERVICE_ENVIRONMENTS`],
    /// [`limits::MAX_QUOTA_SHARES`] and [`limits::MAX_JOBS`] bound.
    pub fn next_owed_due_at(&self) -> Option<i64> {
        [
            self.next_job_due_at(),
            self.compute_environments
                .values()
                .filter_map(|environment| environment.status_due_at)
                .min(),
            self.job_queues
                .values()
                .filter_map(|queue| queue.status_due_at)
                .min(),
            self.service_environments
                .values()
                .filter_map(|environment| environment.status_due_at)
                .min(),
            self.quota_shares
                .values()
                .filter_map(|share| share.status_due_at)
                .min(),
            self.service_jobs
                .values()
                .filter_map(|job| job.next_phase_due_at)
                .min(),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

/// Publish the job state changes the CLOCK owes, as they fall due, with no further
/// call from anybody.
///
/// AWS Batch notifies EventBridge as a job moves, which is the whole point of the
/// event path: a client that reacts to job completion through EventBridge makes no
/// further Batch call, so a transition published only by the next reader would
/// never be published at all. This starts ONE in-process task that waits for the
/// earliest due instant the store holds, materialises what is then due
/// ([`ComAmazonawsBatchAwsbatchv20160810State::materialize_due`], the same call
/// every operation makes) and publishes what that produced, until nothing is owed.
///
/// It does not change WHEN a transition happens: `materialize_due` applies only
/// what the stored due instant has already made due, so a caller reading before
/// that instant still sees the transient status, and two reads at the same instant
/// still answer identically. The task waits for the clock so that no request ever
/// has to.
///
/// At most one pump runs per store (the store carries the flag), it is bounded by
/// [`MAX_CLOCK_WAKE_UPS`] wake-ups, and it exits as soon as the store owes nothing.
/// With no async runtime to spawn onto there is no pump, and the transitions are
/// materialised and published by the next operation instead.
pub fn drive_job_clock<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &::std::sync::Arc<Eng>,
    region: &str,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(generation) = state.lock().start_clock_pump() else {
        return;
    };
    let callback = ctx.callback().clone();
    let engine = ::std::sync::Arc::clone(engine);
    let region = region.to_string();
    let pumped = ::engine::ServiceState::clone(&state);
    let handle = runtime.spawn(async move {
        // `true` only if the wake-up cap below is what ended the loop; a pump that
        // ran out of work has already released its claim inside the one critical
        // section that observed it (`next_job_due_or_release_pump`).
        let mut capped = true;
        for _ in 0..MAX_CLOCK_WAKE_UPS {
            let Some(due) = state
                .lock()
                .next_job_due_or_release_pump(now_millis(), generation)
            else {
                capped = false;
                break;
            };
            // Every wake-up waits, even for an instant already past: that is what
            // keeps the backstop above from ever costing a CPU-bound spin, and it
            // hands the runtime back between wake-ups.
            let wait = (due - now_millis()).clamp(MIN_CLOCK_WAIT_MILLIS, MAX_CLOCK_WAIT_MILLIS);
            ::tokio::time::sleep(::std::time::Duration::from_millis(
                u64::try_from(wait).unwrap_or(1),
            ))
            .await;
            state.lock().materialize_due(now_millis());
            publish_pending(&callback, &*engine, &region).await;
        }
        if capped {
            // Only THIS pump's claim, so a pump started since is left holding its own.
            state.lock().release_clock_pump(generation);
        }
    });
    // The handle is kept for the claim it belongs to, so the pump it replaces is aborted
    // rather than merely forgotten. The claim is what decides: this pump may already have
    // stood down and a later one may be driving the store by now, and aborting THAT one
    // would hold its claim forever, leaving every transition the clock owes to whoever
    // calls next (`state::set_clock_pump`).
    pumped.lock().set_clock_pump(generation, handle);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wait until `store`'s pump handle reports that its task has ended, handing the runtime
    /// back between looks rather than sleeping for a span: the task below finishes at once, so
    /// this is the CONDITION and never a wall-clock wait.
    async fn until_the_pump_task_ended(
        store: &::std::sync::Mutex<ComAmazonawsBatchAwsbatchv20160810State>,
    ) {
        loop {
            if store
                .lock()
                .expect("the test store's lock is not poisoned")
                .clock_pump_task_ended()
            {
                return;
            }
            ::tokio::task::yield_now().await;
        }
    }

    /// RULE: the single clock pump's claim belongs to the task HOLDING it and is never a lease
    /// on the store — a claim whose task has ended is taken over by the next caller, so every
    /// transition the clock owes keeps being materialised without any client calling again.
    #[tokio::test]
    async fn a_claim_whose_pump_has_ended_is_taken_over_by_the_next_caller() {
        let store = ::std::sync::Mutex::new(ComAmazonawsBatchAwsbatchv20160810State::default());

        // Nothing has ever pumped this store, so the first caller takes the claim.
        let first = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            first.is_some(),
            "case a store nothing has pumped: the first caller must take the claim, got {first:?}"
        );
        let first = first.unwrap_or_default();

        // A pump that has taken the claim but not stored its handle yet is one that has only
        // just been spawned, so the claim is not free.
        let while_spawning = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            while_spawning.is_none(),
            "case a pump that has not stored its handle yet: the claim is held, got \
             {while_spawning:?}"
        );

        // The same once it HAS stored a handle whose task is still running.
        let running = ::tokio::spawn(async {
            ::std::future::pending::<()>().await;
        });
        store
            .lock()
            .expect("the test store's lock is not poisoned")
            .set_clock_pump(first, running);
        let while_running = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            while_running.is_none(),
            "case a pump whose task is still running: the claim is held, got {while_running:?}"
        );

        // A task that ENDED without releasing the claim — one aborted, or one whose work
        // panicked — leaves no pump driving the store, so the next caller takes the claim over
        // under a generation of its own.
        let ended = ::tokio::spawn(async {});
        store
            .lock()
            .expect("the test store's lock is not poisoned")
            .set_clock_pump(first, ended);
        until_the_pump_task_ended(&store).await;
        let after_the_end = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            after_the_end.is_some(),
            "case a pump whose task ended without releasing: the next caller must take the \
             claim over, got {after_the_end:?}"
        );
        let second = after_the_end.unwrap_or_default();
        assert_ne!(
            second, first,
            "case a claim taken over: the new pump holds a generation of its own, got {second} \
             for the claim {first} it replaced"
        );

        // A handle the EARLIER claim left behind says nothing about the pump now driving the
        // store, so the claim taken over above is still held.
        let while_held = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            while_held.is_none(),
            "case a claim taken over whose pump has not stored its handle: the claim is held, \
             got {while_held:?}"
        );

        // And a pump that released its own claim leaves it free, as it always did.
        store
            .lock()
            .expect("the test store's lock is not poisoned")
            .release_clock_pump(second);
        let after_release = store
            .lock()
            .expect("the test store's lock is not poisoned")
            .start_clock_pump();
        assert!(
            after_release.is_some(),
            "case a pump that released its claim: the claim is free, got {after_release:?}"
        );
    }
}
