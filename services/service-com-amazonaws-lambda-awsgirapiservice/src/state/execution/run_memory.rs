// SPDX-License-Identifier: CC0-1.0

//! How much memory ONE run holds, as the HOST measures it.
//!
//! What a run is reported to have used is a reading, never an assumption, and it is the same
//! reading for every engine: the memory the run's own thread has faulted in since the instant
//! the host marked as this run's own — after the engine the handler runs in is standing and
//! before a line of the run's own code is read — bounded by what this whole process is HOLDING
//! over the leanest instant of that same stretch. So the figure covers the handler's work and
//! not the environment this emulator built to run it in, and it is comparable across the
//! engines ([`super::python`], [`super::node`]) because neither engine's own accounting is
//! what it comes from.
//!
//! WHY TWO READINGS, and why the smaller of them is the answer: what a run HOLDS is the quantity
//! a function's `MemorySize` bounds — "the amount of memory available to the function at
//! runtime" is a ceiling on what one run has at an instant, not on what it has moved through a
//! buffer over its life — and neither reading alone states it.
//!
//! * The faulted pages of the run's OWN thread are the only reading attributable to one run,
//!   which is what keeps the memory one invocation holds from ending another ([`Held`] is per
//!   run). But a fault count only ever RISES: a page the run touched, gave back and touched
//!   again is counted twice, so a handler that streams a payload through a buffer it releases
//!   each time — what every library that moves bytes in chunks does, the AWS SDK's managed
//!   transfers among them — would be charged the whole stream and ended for memory it is not
//!   holding.
//! * What this PROCESS is holding ([`::python_guest_substrate::process_held_bytes`], the bytes its
//!   allocator has handed out and not taken back) can never be less than what one of its runs
//!   holds, so it bounds the figure from the other side — but it is every run's and every standing
//!   environment's together, so it says nothing about which run holds it.
//!
//! Each is therefore an UPPER bound on what this run holds, and the smaller of the two is the
//! closest the host can come to the quantity itself: a run is ended for memory only where BOTH
//! readings say it holds more than its function allows.
//!
//! What the run put on a STORE this process keeps for it that is not the function's memory is
//! left out of both ([`Held::discount`]): the files a run writes to its function's ephemeral
//! storage are a disk on the real runtime and are held in this process's memory here, so
//! counting them would report a function as holding memory it is not. How much may be left out
//! is the HOST's own decision, bounded per run and for this process together
//! ([`super::python::Bounds::wrote_to_ephemeral_storage`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// How many bytes of memory THIS thread has faulted in, as the host reports it.
///
/// The reading is the SHARED one of this emulator's Python substrate
/// ([`::python_guest_substrate::faulted_bytes`]), so what a run of a function's handler is
/// judged to hold and what a run of a MicroVM's guest is judged to hold are the same figure
/// taken the same way.
fn faulted_bytes() -> u64 {
    ::python_guest_substrate::faulted_bytes()
}

/// How much memory this PROCESS is holding right now, as its own allocator counts it — the other
/// half of the reading above ([`Held`]).
fn process_held_bytes() -> u64 {
    ::python_guest_substrate::process_held_bytes()
}

/// What ONE run holds of the host: the baseline the host took for it, and the greatest
/// reading taken since.
///
/// Every reading of the run's own thread is that THREAD's, so both the baseline and every sample
/// are taken on the thread the run happens on. The baseline is taken by the HOST and by no
/// guest-reachable call: a run that could re-take its own baseline could hold the ceiling's worth
/// of memory again after every call.
#[derive(Debug)]
pub(super) struct Held {
    /// What the run's thread had faulted in when the host marked the run's own start.
    baseline: AtomicU64,
    /// The LEAST this process was holding at any instant from that same start onwards, which is
    /// what the process-wide reading is taken against: a run cannot be holding more than this
    /// process has grown since the leanest instant of the run's own stretch, and taking it
    /// against the baseline alone would read a run as holding nothing at all once another run
    /// beside it gave its memory back.
    held_floor: AtomicU64,
    /// The greatest reading of what the run holds beyond that baseline.
    peak: AtomicU64,
    /// Whether that instant has been marked yet, which is the instant from which a reading
    /// says something about THIS RUN.
    measured: AtomicBool,
    /// How much of what this thread has faulted in since that baseline is NOT the run's
    /// memory: the bytes the run put on a store this process keeps for it that is not memory
    /// at all ([`Self::discount`]).
    discounted: AtomicU64,
}

impl Held {
    /// A measurement of a run that has not reached its own code yet: the baseline stands at
    /// what this thread has faulted in now, and no reading of the run has been taken.
    pub(super) fn new() -> Self {
        Self {
            baseline: AtomicU64::new(faulted_bytes()),
            held_floor: AtomicU64::new(process_held_bytes()),
            peak: AtomicU64::new(0),
            measured: AtomicBool::new(false),
            discounted: AtomicU64::new(0),
        }
    }

    /// Measure this run from HERE: what this thread has faulted in now is the baseline every
    /// later reading is taken against, and what this process holds now is where the
    /// process-wide reading starts from.
    pub(super) fn measure_from_here(&self) {
        self.baseline.store(faulted_bytes(), Ordering::Relaxed);
        self.held_floor
            .store(process_held_bytes(), Ordering::Relaxed);
        // Last, so no reading is ever judged against a baseline that is still the one taken
        // when this measurement was built.
        self.measured.store(true, Ordering::SeqCst);
    }

    /// Hold `bytes` of what this thread has faulted in since the baseline to be something
    /// OTHER than the run's own memory, which is what every reading below then leaves out.
    ///
    /// The figure is an ABSOLUTE one and is only ever raised, because the faulted-page count
    /// it is taken out of only ever rises as well: pages this run touched for such a store
    /// stay counted after the run has given the store's bytes back, so a reading that stopped
    /// leaving them out would report them as the run's memory. How much may be left out is
    /// decided and bounded by the HOST before this is called
    /// ([`super::python::Bounds::wrote_to_ephemeral_storage`]), so no guest can discount
    /// memory of its own.
    pub(super) fn discount(&self, bytes: u64) {
        self.discounted.fetch_max(bytes, Ordering::Relaxed);
    }

    /// Read what the run holds beyond its baseline, keep it if it is the greatest reading so
    /// far, and report it.
    ///
    /// Before the run's own start was marked there is no reading that speaks for the run, so
    /// none is kept.
    pub(super) fn sample(&self) -> u64 {
        let discounted = self.discounted.load(Ordering::Relaxed);
        let faulted = faulted_bytes()
            .saturating_sub(self.baseline.load(Ordering::Relaxed))
            .saturating_sub(discounted);
        let held = faulted.min(self.process_grown(discounted));
        if self.measured.load(Ordering::Relaxed) {
            self.peak.fetch_max(held, Ordering::Relaxed);
        }
        held
    }

    /// How much this process is holding beyond the leanest instant of this run's own stretch,
    /// with the run's own non-memory store left out — the bound no run of this process can be
    /// holding more than.
    ///
    /// The floor falls with the reading, so the span the growth is measured over is the one
    /// ending now: a process that gave memory back while this run was running is one whose
    /// later growth is read from there, and a run that then allocates is read as holding what
    /// it allocated rather than nothing at all.
    fn process_grown(&self, discounted: u64) -> u64 {
        let held = process_held_bytes();
        let floor = self.held_floor.fetch_min(held, Ordering::Relaxed);
        held.saturating_sub(floor.min(held))
            .saturating_sub(discounted)
    }

    /// The MOST memory the run was measured holding, in bytes: the greatest reading taken of
    /// it, including one taken here — so a run whose last stretch of work was not sampled is
    /// still reported on a reading that covers it.
    pub(super) fn max_bytes(&self) -> u64 {
        self.sample();
        self.peak.load(Ordering::Relaxed)
    }
}
