// SPDX-License-Identifier: CC0-1.0

//! The work this service carries out BEHIND a request, and what bounds it.
//!
//! Two paths of this service do work that is no part of what a caller is told: the actions the
//! account's receipt rules take on a message it has just RECEIVED ([`super::inbound_delivery`]),
//! and the publication of the events a message it has just ACCEPTED produces
//! ([`super::sending_events`]). Both happen after the answer the request earned, both reach other
//! services over the emulator's own in-process callback, and nothing a caller is told depends on
//! either — so both run on a task of their own, and both are bounded the same way, here, rather
//! than each keeping its own copy of the bound.
//!
//! What bounds one kind of work: at most as many of its tasks run at once as that kind states
//! ([`Tasks::new`]), and each task is abandoned after the deadline its caller states. Work that
//! finds every permit taken is not carried out at all and says so in the log, which is the same
//! outcome as a destination that cannot be reached — the work is best effort either way.
//!
//! An EMULATOR bound, not an AWS quota: a caller looping on requests must not be able to start
//! tasks without end, and nothing here sleeps or retries.

/// One KIND of work this service carries out behind a request, with the ceiling on how many of
/// its tasks run at once.
///
/// Declared as a `static` by the module that owns the work, because the count is the process's:
/// [`spawn`] claims a permit of it for each task and the task releases it however it ends.
#[derive(Debug)]
pub struct Tasks {
    /// What this work is called in a log line about it.
    named: &'static str,
    /// How many of its tasks may be in flight at once.
    ceiling: usize,
    /// How many are in flight right now.
    in_flight: ::std::sync::atomic::AtomicUsize,
}

impl Tasks {
    /// The work `named`, with at most `ceiling` of its tasks in flight at once.
    #[must_use]
    pub const fn new(named: &'static str, ceiling: usize) -> Self {
        Self {
            named,
            ceiling,
            in_flight: ::std::sync::atomic::AtomicUsize::new(0),
        }
    }
}

/// Carry out `work` behind the request, on the runtime's own time, and say whether it was started.
///
/// `about` names the subject of the work — the message it is being done for — which is what a log
/// line about work that could not be done reports; it is rendered through its `Debug`, so a value
/// carrying a newline cannot forge a log line. `deadline` is how long the whole of one task may
/// take before it is abandoned.
///
/// `false` when there is nothing to run the work on at all: no async runtime, or every permit of
/// this kind of work already taken. Nothing a caller is told depends on the work, so that is a
/// line for an operator rather than a failure of the request.
pub fn spawn<Work>(
    tasks: &'static Tasks,
    deadline: ::std::time::Duration,
    about: &str,
    work: Work,
) -> bool
where
    Work: ::std::future::Future<Output = ()> + ::std::marker::Send + 'static,
{
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        ::tracing::warn!(
            work = tasks.named,
            about = ?about,
            "no async runtime is available to carry out this work of the emulator on"
        );
        return false;
    };
    let Some(permit) = Permit::claim(tasks) else {
        ::tracing::warn!(
            work = tasks.named,
            about = ?about,
            in_flight = tasks.ceiling,
            "this emulator is already carrying out as much of this work as it carries out at \
             once; this one is not carried out"
        );
        return false;
    };
    let named = tasks.named;
    let about = about.to_string();
    runtime.spawn(async move {
        // Moved into the task, so the permit is held for exactly as long as the task runs and is
        // released however it ends — including when it ends by panicking or by being dropped at
        // runtime shutdown, because the release is a `Drop`.
        let _permit = permit;
        if ::tokio::time::timeout(deadline, work).await.is_err() {
            ::tracing::warn!(
                work = named,
                about = ?about,
                deadline_secs = deadline.as_secs(),
                "this work was not carried out inside the deadline and was abandoned"
            );
        }
    });
    true
}

/// One task's claim on a permit of one kind of work, released when the task ends.
struct Permit(&'static Tasks);

impl Permit {
    /// Claim a permit of `tasks`, or `None` when its ceiling is already in flight.
    fn claim(tasks: &'static Tasks) -> Option<Self> {
        tasks
            .in_flight
            .try_update(
                ::std::sync::atomic::Ordering::SeqCst,
                ::std::sync::atomic::Ordering::SeqCst,
                |in_flight| (in_flight < tasks.ceiling).then_some(in_flight + 1),
            )
            .ok()
            .map(|_| Self(tasks))
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.0
            .in_flight
            .fetch_sub(1, ::std::sync::atomic::Ordering::SeqCst);
    }
}
