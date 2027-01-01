// SPDX-License-Identifier: CC0-1.0

//! The PYTHON INTERPRETER in the guest of a managed node: `python3`, RUNNING the program a
//! command's script hands it.
//!
//! # Why a script needs one
//!
//! The universal idiom for reading in-guest state through Run Command is a script that ends in
//! an inline Python program and prints one line for the client to parse:
//!
//! ```text
//! python3 - <<'EOF'
//! import json, os
//! print(json.dumps({"hits": os.environ.get("HITS", "")}))
//! EOF
//! ```
//!
//! What `GetCommandInvocation` reports as `StandardOutputContent` is what the invoked commands
//! wrote to standard output, so for such a script that stream carries the PROGRAM's own output
//! — a line the program computed — and nothing else. An interpreter the guest does not have
//! would leave a client parsing a diagnostic instead of its program's answer, which is no
//! answer at all.
//!
//! # Why it is installed from here
//!
//! The one contained Python engine this workspace embeds is the Lambda service crate's
//! ([`::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python`]), the same
//! engine an `aws:executeScript` automation step runs its script in
//! ([`super::automation::actions::script_step`]). The service that owns the GUEST cannot reach
//! it, so this crate installs the interpreter into the command's session beside the machine's
//! own programs ([`super::guest_execution::perform_in_guest`]) — the way the resolver clients
//! ([`super::guest_resolver`]) and the package-query client ([`super::guest_packages`]) are
//! installed — rather than a second execution substrate being stood up for the guest.
//!
//! Everything that CONTAINS and BOUNDS a run therefore lives in that one engine and is
//! maintained once: its native modules are an allow-list with no socket, subprocess,
//! memory-map, native-library or thread module in it, its `posix` is that crate's own with
//! every host-reaching call refused, every way of opening a HOST file is taken away before any
//! guest code runs, and the deadline, traced-step, memory, recursion and output bounds are
//! enforced in host code the program cannot reach — including the latch that makes a stopped
//! run's answer that stop whatever the program catches.
//!
//! # What this module adds
//!
//! * the INVOCATION read off the command's words ([`Invocation`]): the program on `-c`, the
//!   one on standard input (`-` or a here-document), a file of the machine's own storage, or
//!   the module `-m` names — the forms a script writes an interpreter in;
//! * the ENVIRONMENT the program runs with, which is the variables the session holds, handed
//!   to the engine so they are installed by the HOST before a line of the program is read —
//!   a value an earlier line of the script exported is what `os.environ` answers, beside what
//!   the command reads on STANDARD INPUT, which is the program's own `sys.stdin`: `… | python3
//!   -c …` is how a script hands an inline program the stage before it;
//! * the FILES the program reads and writes, which are the MACHINE's own storage — the tree
//!   the commands around it read and write ([`super::guest_machine_files`], where that rule
//!   and its bounds live), so the file one line of the script collected into is the file the
//!   program on the next line opens;
//! * the KERNEL ([`KERNEL_SOURCE`]) — ordinary Python, handed to the engine as the module the
//!   run resolves — which executes the program as `__main__` with its two output streams kept
//!   APART, so what the program wrote to standard output is the command's output and its
//!   traceback is the command's standard error, beside the status the program ended on;
//! * the BOUNDS one program and one REQUEST's programs are held to: the run's own budget and
//!   clock, one of this process's run places ([`RUN_PLACES`]), the allowance every program of
//!   one request spends from ([`ProgramAllowance`]), and the bounded wait the command gives the
//!   thread the run happens on ([`HOST_WAIT`]) — so what a request can make this process run is
//!   bounded whatever its script, its node selection and its arrival rate come to;
//! * the SEAM the program's own AWS SDK calls are made through, which is the MACHINE's — signed
//!   as the role the instance profile carries and held to what the machine's network carries
//!   ([`super::guest_execution::guest_sdk_access`]). "Applications on the instance retrieve the
//!   security credentials provided by the role" (Amazon EC2 User Guide), so a program inside the
//!   guest calls AWS as that role and its effects are real effects; a machine this emulator can
//!   sign no call for is given no seam, and its programs report every call as one that was not
//!   made.
//!
//! Nothing here starts a process, opens a host file or reaches a socket, and nothing is
//! reported for a program that did not run.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    AwsAccess, Budget, Clock, Completion, Stop, ENVIRONMENT_BUILD_SPAN, INIT_PHASE_LIMIT,
    RUN_STACK_BYTES,
};
use ::service_common::posix_shell_session::{
    BoundServedProgram, EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome,
    ProgramStreams, ServedProgramAnswer, ServedProgramRequest, SERVING_LAYER_MODULE,
    SERVING_LAYER_MODULE_PATH,
};

use super::guest_machine_files::{
    held_by_the_machine, keep_what_was_left, HeldByTheMachine, LeftOnTheMachine,
    GUEST_STORAGE_ROOT, MAX_STORAGE_BYTES, MAX_STORAGE_DEPTH, MAX_STORAGE_FILES,
    MAX_STORAGE_FILE_BYTES,
};

/// The names the interpreter is invoked under, which is the ONE catalog of them this
/// workspace reads ([`::service_common::static_web_servers::INTERPRETERS`], where the same two
/// names are read for the server module one of them serves a directory with).
use ::service_common::static_web_servers::INTERPRETERS;

/// The ports a server can be asked to listen on, read through the ONE statement of that range
/// this workspace has ([`::service_common::static_web_servers::SERVED_PORTS`]): a program
/// reporting anything outside it reports no port a server could be reached at.
use ::service_common::static_web_servers::SERVED_PORTS;

/// The module the kernel is handed to the engine as, and the entry point it resolves on it.
const KERNEL_MODULE: &str = "node_guest_python";

/// See [`KERNEL_MODULE`].
const KERNEL_HANDLER: &str = "node_guest_python.main";

/// The status a program that ran to its end without ending itself exits with.
const SUCCESS: i32 = 0;

/// The status the interpreter exits with for a program that ended on an uncaught exception,
/// which is what CPython exits with for one.
const RAISED: i32 = 1;

/// The status the interpreter exits with when it could not even read the program it was given:
/// a file it cannot open, and an option it does not perform — CPython's own usage failure.
const USAGE_FAILURE: i32 = 2;

/// How long ONE guest program may run in the RUN'S OWN time.
///
/// CHOSEN, not an AWS duration: the program runs in this process, inside the call that
/// performs the command, so this and the bounds beside it are what one caller-supplied program
/// can cost. It is a span of the RUN's own time rather than of this host's — read against a
/// clock the run itself drives ([`CLOCK_TICK`]) and spent by the waits the program asks for —
/// so what a program comes to is the same on an idle host and on a loaded one. What the run may
/// take of THIS host is bounded beside it ([`HOST_CEILING`]), and what every program of one
/// REQUEST may take between them is bounded above both ([`ProgramAllowance`]).
///
/// It has to cover a program that WAITS FOR ANOTHER NODE: a script delivered to two nodes of a
/// shared filesystem exchanges barrier files through it, so each node's program sits in a poll
/// loop until the peer's own delivery reaches the same point — a wait of the run's own time,
/// spent whether the peer is quick or slow. And a program that WAITS FOR A QUEUE, which is what
/// decides the span: a WORKER is a LOOP, and each pass of it asks the service for "the duration
/// (in seconds) for which the call waits for a message to arrive in the queue before returning"
/// (`ReceiveMessage$WaitTimeSeconds`, whose "valid values" are "1 to 20"), beside the span a
/// message it did not delete is held invisible for before the loop sees it again
/// (`QueueAttributeName$VisibilityTimeout`). So the span covers SEVERAL such waits — a loop of
/// nine passes at the longest wait a receive may ask for — rather than one: a span that covered a
/// single pass would report every worker written as a loop as a program this emulator stopped,
/// whatever it did on the queue. Held well inside what the programs of ONE request may take of
/// this host between them ([`MAX_HOST_TIME_PER_REQUEST`]), so one program still cannot hold a
/// thread of this process for longer than this emulator allows.
const RUN_CEILING: Duration = Duration::from_secs(180);

/// How far ONE reading of the run's clock moves it, sized so the whole step budget
/// ([`MAX_STEPS`]) spends well under [`RUN_CEILING`] — which leaves a program that computes
/// without end to be answered by the step budget, a count of its OWN work.
const CLOCK_TICK: Duration = Duration::from_nanos(100);

/// How much of THIS HOST's own time the ENGINE spends on one run BESIDE the program's own
/// span: the interpreter it builds before a line of the program is read
/// ([`ENVIRONMENT_BUILD_SPAN`]) and the imports the program's own first lines make in it
/// ([`INIT_PHASE_LIMIT`]).
///
/// Every bound this module states on this HOST's time has to cover this sum beside the span
/// the program itself is given, because the engine charges neither of those spans to the run
/// while a host ceiling is read from before the first of them: the ceiling runs from the
/// instant the run's clock was built (`python::Clock::within`), which is before this emulator
/// begins building the interpreter, whereas the engine judges that build against a deadline of
/// its own and the init phase against the run's own clock. A ceiling under this sum would
/// therefore stop a program this emulator had not finished standing an interpreter up for —
/// on a host running every other suite of a build beside it, and never on an idle one — and a
/// run stopped there answers nothing, so a server that would have answered is read as one
/// that produced no response at all.
const ENGINE_SPANS_PER_RUN: Duration =
    ENVIRONMENT_BUILD_SPAN.saturating_add(INIT_PHASE_LIMIT);

/// How much of THIS HOST's own time one run may take, past which the engine stops it whatever
/// its own clock reads.
///
/// CHOSEN: the span above bounds no CPU of this host — a program spending traced events, or
/// sitting in one long native call that delivers none, would hold a thread of this process for
/// as long as the host took over it. This is the bound that stops it, read from this host's own
/// clock at every traced event and by the engine's own watch over the run. It allows for every
/// span the engine spends on one run ([`ENGINE_SPANS_PER_RUN`]: standing the interpreter up,
/// then the program's own imports) beside the whole span the program itself is given, because
/// a program that FINISHED must be reported on what it came to rather than on this host's load.
const HOST_CEILING: Duration = ENGINE_SPANS_PER_RUN.saturating_add(RUN_CEILING);

/// How long the command that invoked the interpreter waits for the thread the run happens on,
/// at most: the host ceiling above plus the grace the engine's own stop needs to land, since
/// that stop is latched by the host and RAISED at the next traced event.
///
/// Past it the run has been GIVEN UP on: the command is answered rather than left waiting, the
/// thread keeps its place in the pool until it really ends ([`RUN_PERMITS`]), and the span it
/// spent is charged to the request's allowance all the same.
const HOST_WAIT: Duration = HOST_CEILING.saturating_add(Duration::from_secs(3));

/// How many guest programs this process runs AT ONCE.
///
/// CHOSEN: a program is a caller's text and each run stands an interpreter up on a thread of
/// its own, so without this the memory and CPU of one run would be multiplied by however many
/// requests arrive at once. A command that finds every place taken waits a bounded span
/// ([`PLACE_WAIT`]) and then reports a program it did not run, rather than queueing behind
/// another request's for as long as that one lasts. Above the handful of nodes one client drives
/// at once, because a program that WAITS — for a peer node, or for a queue — holds its place for
/// the span it waits, and a client driving several such nodes would otherwise have them queue.
const MAX_CONCURRENT_PROGRAMS: usize = 8;

/// How long a command waits for one of [`MAX_CONCURRENT_PROGRAMS`] places, at most.
///
/// CHOSEN: as long as ONE run may take of this host ([`HOST_CEILING`]), so a command that
/// arrives while every place is taken waits for the run ahead of it to END rather than being
/// refused while a place is about to come free — which is what a client driving several nodes at
/// once, or several scripts of one node, does. It is still bounded, so the command is answered
/// either way, and a program that waited the whole wait has not been run at all.
const PLACE_WAIT: Duration = HOST_CEILING;

/// The places [`MAX_CONCURRENT_PROGRAMS`] hands out, for the whole process.
///
/// A SYNCHRONOUS pool, because the session a guest program runs in is driven synchronously
/// (`…ec2…::state::guest_commands`): a count of free places and the condition that a place was
/// given back. A place is MOVED INTO the thread the run happens on, so it is given back when
/// that thread really ends — including a run the command has already been given up on, which
/// would otherwise take this bound past its count while its thread was still going.
static RUN_PLACES: ::std::sync::LazyLock<RunPool> = ::std::sync::LazyLock::new(|| RunPool {
    free: ::std::sync::Mutex::new(MAX_CONCURRENT_PROGRAMS),
    given_back: ::std::sync::Condvar::new(),
});

/// The pool of places the runs of this process take ([`RUN_PLACES`]).
#[derive(Debug)]
struct RunPool {
    /// How many places are free.
    free: ::std::sync::Mutex<usize>,
    /// Signalled whenever a run gives its place back.
    given_back: ::std::sync::Condvar,
}

impl RunPool {
    /// Take one place, waiting at most `place_wait` for one — `None` when every place was
    /// still taken by then, which is a program this emulator did not run.
    fn taken(&'static self, place_wait: Duration) -> Option<RunPlace> {
        let mut free = self
            .free
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        let deadline = ::std::time::Instant::now() + place_wait;
        while *free == 0 {
            let left = deadline.saturating_duration_since(::std::time::Instant::now());
            if left.is_zero() {
                return None;
            }
            let (held, waited) = self
                .given_back
                .wait_timeout(free, left)
                .unwrap_or_else(::std::sync::PoisonError::into_inner);
            free = held;
            if waited.timed_out() && *free == 0 {
                return None;
            }
        }
        *free = free.saturating_sub(1);
        Some(RunPlace { pool: self })
    }

    /// Give one place back and tell whoever is waiting for one.
    fn give_back(&self) {
        let mut free = self
            .free
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        *free = free.saturating_add(1);
        drop(free);
        self.given_back.notify_one();
    }
}

/// One place of the pool, given back when it is DROPPED — on the thread the run happened on,
/// which is what keeps a run this emulator gave up on counted until it really ends.
#[derive(Debug)]
struct RunPlace {
    pool: &'static RunPool,
}

impl Drop for RunPlace {
    fn drop(&mut self) {
        self.pool.give_back();
    }
}

/// How many guest programs ONE REQUEST runs, over every command of every script it delivers.
///
/// CHOSEN: the request chooses how many commands its script carries and how many nodes it
/// delivers to, so each of those factors is bounded where it is read
/// (`…ec2…::state::guest_commands::MAX_GUEST_RUN_COMMANDS`,
/// [`super::commands::MAX_GUEST_DELIVERIES_PER_SEND`]) and their PRODUCT — how many programs
/// one request can make this process run — is bounded here, by an allowance every program of
/// that request spends from ([`ProgramAllowance`]).
const MAX_PROGRAMS_PER_REQUEST: usize = 16;

/// How much of THIS HOST's own time the programs of one request may take between them, which
/// is the same product bounded in the other direction: a request whose programs have spent it
/// runs no further program, however many of its allowance is left.
///
/// Above what SEVERAL programs that each wait for a queue or for a peer node come to
/// ([`RUN_CEILING`], which one such program may spend the whole of), because every pass of a
/// script a request delivers is a program of that one request: a script that polls a queue in
/// one program and reports what it found in the next is two of them.
const MAX_HOST_TIME_PER_REQUEST: Duration = Duration::from_secs(600);

/// What the programs of ONE REQUEST may spend between them: how many runs are left, and how
/// much of this host's own time.
///
/// One of these is made per request and shared by every guest session that request performs
/// ([`super::guest_execution::perform_in_guest`]), so the bound holds across the commands of
/// one script AND across the deliveries of one send rather than per invocation of the
/// interpreter. Spending is recorded by the host, in code no program can reach.
#[derive(Debug)]
pub struct ProgramAllowance {
    /// How many runs are left of [`MAX_PROGRAMS_PER_REQUEST`].
    runs_left: AtomicUsize,
    /// How many milliseconds of this host's own time are left of
    /// [`MAX_HOST_TIME_PER_REQUEST`].
    host_millis_left: AtomicU64,
}

impl ProgramAllowance {
    /// The allowance ONE request's programs share.
    #[must_use]
    pub fn for_one_request() -> Arc<Self> {
        Arc::new(Self {
            runs_left: AtomicUsize::new(MAX_PROGRAMS_PER_REQUEST),
            host_millis_left: AtomicU64::new(
                u64::try_from(MAX_HOST_TIME_PER_REQUEST.as_millis()).unwrap_or(u64::MAX),
            ),
        })
    }

    /// Whether this allowance is SPENT: no run is left of [`MAX_PROGRAMS_PER_REQUEST`], or none
    /// of the host time the programs of one request may take between them.
    ///
    /// Either factor alone leaves the request running no further program ([`Self::taken`]), so a
    /// caller that reads this knows the program it was about to set up will not be run — which is
    /// what lets a refusal cost nothing of this process ([`performed`]). It is a READ: a request
    /// whose allowance is spent stays spent, and one that is not may still find the last run
    /// taken by a program of its own running beside it, which [`Self::taken`] is what decides.
    fn spent_out(&self) -> bool {
        self.host_millis_left.load(Ordering::Relaxed) == 0
            || self.runs_left.load(Ordering::Relaxed) == 0
    }

    /// Take ONE run out of this allowance, answering whether there was one to take: `false` is
    /// a request that has already run the programs it may, which runs no further one.
    fn taken(&self) -> bool {
        if self.spent_out() {
            return false;
        }
        self.runs_left
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(1)
            })
            .is_ok()
    }

    /// Charge `elapsed` of this host's own time to the allowance, which is what the run just
    /// performed took of it.
    fn spent(&self, elapsed: Duration) {
        let took = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        let _ = self
            .host_millis_left
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                Some(left.saturating_sub(took))
            });
    }
}

/// How many traced events one program may execute.
///
/// CHOSEN: large enough for any value a script computes in an inline program — the frozen
/// standard library's own import chain spends a large share of it before the program's first
/// line — and far below what the span the run's clock gives it allows for, so a program that
/// loops without end is answered by THIS budget rather than by a clock.
const MAX_STEPS: u64 = 2_000_000;

/// How much memory one program may add to this process. CHOSEN, for the same reason.
///
/// It covers a program that starts CHILD PROCESSES over the machine's files: the files of the
/// machine cross to each child and back as the bytes they hold
/// (`…lambda…::state::execution::guest_process`), so a program that fetches an OBJECT onto the
/// machine with one command and computes over it with the next is measured holding that object
/// and the crossing beside it.
const MAX_MEMORY_BYTES: u64 = 512 * 1024 * 1024;

/// How much one program may write to the scratch directory of the environment it runs in.
/// CHOSEN, for the same reason: that directory is held in this process's memory.
const MAX_SCRATCH_BYTES: u64 = 64 * 1024 * 1024;

/// How deep one program may recurse. The interpreter's own default is below what the frozen
/// standard library's import chain needs, so this is the limit a run is given; the call that
/// would raise it is taken away by the engine before any program code runs.
const MAX_RECURSION: usize = 2_000;

/// How much of what one program WROTE this emulator holds while the run is in flight.
///
/// CHOSEN, of the same order as the scratch directory above because both are held in this
/// process's memory, and deliberately NOT the narrower bound on what a program's output comes
/// to: what a CALLER is told is cut by the published maximum of the plane that asked for the
/// run — Run Command reports the first 24,000 characters a plugin wrote
/// (`super::commands::truncated_plugin_output`), and a plane that carries a command's whole
/// stream refuses a run past its own response cap instead — so a smaller ceiling here would cut
/// a program's output short of what the asking plane publishes, with nothing saying it had been
/// cut. This is the memory guard behind those, not a reporting limit.
const MAX_LOG_BYTES: usize = 64 * 1024 * 1024;

/// How large the answer one run may hand back is: the two streams the kernel reports, the
/// status, and the files the program LEFT on the machine's storage, which cross back in that
/// same answer ([`super::guest_machine_files`]).
///
/// So it is what that crossing may carry — [`MAX_STORAGE_BYTES`] of files, as the base64 a
/// document holds bytes in (four characters per three bytes) — and room for the streams beside
/// them. A ceiling below that would stop a program for writing more than it may REPORT where
/// what it wrote is a file of the machine the crossing was going to carry anyway.
const MAX_ANSWER_BYTES: usize = 4 * MAX_STORAGE_BYTES / 3 + 1024 * 1024;

/// What one guest program run may spend, over the span `ceiling` gives it.
fn run_budget(ceiling: Duration) -> Budget {
    Budget {
        wall_clock: ceiling,
        steps: MAX_STEPS,
        memory_bytes: MAX_MEMORY_BYTES,
        ephemeral_bytes: MAX_SCRATCH_BYTES,
        log_bytes: MAX_LOG_BYTES,
        response_bytes: MAX_ANSWER_BYTES,
        recursion_limit: MAX_RECURSION,
    }
}

/// The SPANS one run is held to: how long the program's own clock gives it, how much of this
/// host's time it may take, how long the caller waits for the thread it happens on, and how long
/// it waits for one of this process's run places.
///
/// Two kinds of run reach this module and they are waited for by different callers, so the spans
/// are stated per kind rather than once ([`DELIVERED_PROGRAM`], [`SERVED_ANSWER`]): a program a
/// COMMAND delivered is waited for by the agent performing that command, which is the request
/// that sent it, while a program run to ANSWER AN INBOUND REQUEST is waited for by whatever made
/// that request — a client of the machine, or a load balancer's health check — and must come back
/// inside the span such a caller waits for a server at all.
#[derive(Debug, Clone, Copy)]
struct RunSpans {
    /// How long the run's own clock gives the program ([`RUN_CEILING`]).
    ceiling: Duration,
    /// How much of THIS host's own time it may take, past which the engine stops it
    /// ([`HOST_CEILING`]).
    host_ceiling: Duration,
    /// How long the caller waits for the thread the run happens on, past which the run has been
    /// given up on ([`HOST_WAIT`]).
    host_wait: Duration,
    /// How long it waits for one of this process's run places ([`PLACE_WAIT`]).
    place_wait: Duration,
}

/// The spans a program a COMMAND DELIVERED is held to: the ones this module has always given
/// one.
const DELIVERED_PROGRAM: RunSpans = RunSpans {
    ceiling: RUN_CEILING,
    host_ceiling: HOST_CEILING,
    host_wait: HOST_WAIT,
    place_wait: PLACE_WAIT,
};

/// The spans a program run to ANSWER ONE INBOUND REQUEST is held to ([`ServingProgram`]).
///
/// CHOSEN, and the PROGRAM's own span is far shorter than the one above, because a different
/// caller waits for it: a client of the machine, or the health check of a load balancer in front
/// of it, is answered inside the span it gives a server rather than inside the span a delivered
/// script may take. It is seconds, above the timeout a load balancer's own health check may be
/// configured with at its low end (`HealthCheckTimeoutSeconds`, "the range is 2-120 seconds"), so
/// a handler that answers promptly is never cut off by this rather than by the check's own
/// timeout, and far below the minutes a delivered program may spend. That span is the RUN's own,
/// read against a clock the run drives, so it is the same span on an idle host and on a loaded
/// one.
///
/// What the spans of THIS HOST add to it is this emulator's own work on one run — the interpreter
/// it builds and the program's own imports read in it ([`ENGINE_SPANS_PER_RUN`]) — which is work
/// of this process rather than of the program, exactly as [`HOST_CEILING`] is composed: a host
/// ceiling of the program's span alone would answer for a server this emulator had not finished
/// standing an interpreter up for, and a server that answered nothing is a server that did not
/// respond. The wait for a PLACE is the host time ONE run may take, for the same reason the
/// delivered path's is ([`PLACE_WAIT`]): a request that arrives while every place is taken waits
/// for the run ahead of it to END rather than being refused while a place is about to come free.
const SERVED_ANSWER: RunSpans = RunSpans {
    ceiling: SERVED_ANSWER_CEILING,
    host_ceiling: SERVED_ANSWER_HOST_CEILING,
    host_wait: SERVED_ANSWER_HOST_CEILING.saturating_add(Duration::from_secs(3)),
    place_wait: SERVED_ANSWER_HOST_CEILING,
};

/// How long the PROGRAM answering one inbound request may run of its own time; see
/// [`SERVED_ANSWER`].
const SERVED_ANSWER_CEILING: Duration = Duration::from_secs(5);

/// How much of THIS host's own time such a run may take: the program's own span above, plus
/// every span the engine spends on one run beside it ([`ENGINE_SPANS_PER_RUN`]), exactly as
/// [`HOST_CEILING`] is composed.
const SERVED_ANSWER_HOST_CEILING: Duration =
    ENGINE_SPANS_PER_RUN.saturating_add(SERVED_ANSWER_CEILING);

/// The interpreter a command's script runs its inline programs with.
///
/// Holds the allowance the programs of THIS REQUEST spend from and the SEAM a program's own AWS
/// SDK calls are made through, and nothing else: the engine is the process's, and everything one
/// run is given — the program, its arguments and its environment — comes from the invocation
/// itself. No store guard, no engine handle and no host handle is reachable from a program.
#[derive(Debug)]
pub struct GuestInterpreter {
    /// What every program of this request may spend between them ([`ProgramAllowance`]).
    allowance: Arc<ProgramAllowance>,
    /// How a program of this guest reaches the rest of this emulator through the AWS SDK the
    /// interpreter supplies it: signed as the role the machine runs as, and held to what the
    /// machine's own network carries ([`super::guest_execution::guest_sdk_access`]). `None`
    /// for a machine this emulator can sign no call for, whose programs then report every
    /// call as one that was not made.
    aws: Option<AwsAccess>,
    /// The NETWORK FILE SYSTEMS this machine can have mounted, as the data plane that serves
    /// them reads them — `None` for an emulator with no such data plane beside the machine.
    ///
    /// A program of a machine reads and writes the machine's own storage, which the run is
    /// handed before a line of it is read and hands back afterwards
    /// ([`super::guest_machine_files`]). A file of a MOUNTED filesystem is not the machine's
    /// storage: it is the one tree every client of that filesystem shares, so what another
    /// machine writes into it while this program runs is a file this program reads — which a
    /// copy handed over at the start cannot be. Those paths are therefore served LIVE, out of
    /// the filesystem itself, for exactly as long as the program runs.
    exports: Option<::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::NfsClient>,
    /// The PROGRAMS THE MACHINE has installed in its guest, which a program this interpreter
    /// runs starts as a CHILD ([`MachinePrograms`]).
    machine: Arc<MachinePrograms>,
    /// The servers the program this interpreter ran LAST bound, waiting to be taken by the
    /// component that holds the ports the machine is listening on
    /// ([`EnvironmentPrograms::bound_served_programs`]).
    ///
    /// A program may be a SERVER — it binds a port and answers requests on it for as long as
    /// the machine runs — and which port that was is not something the status the run answered
    /// with can say. So it is reported here, straight after the invocation, and TAKEN: one run's
    /// servers are recorded once.
    bound: ::std::sync::Mutex<Vec<BoundServedProgram>>,
}

/// The programs of the guest this interpreter is installed in, as the interpreter reaches them.
///
/// A program running on a machine starts the machine's own programs: `subprocess.run(["aws",
/// …])` in a guest runs the AWS CLI the image ships, exactly as the line `aws …` of the script
/// around it does — and `subprocess.run(["findmnt", …])` runs the machine's own program for it,
/// which the service that owns the machine installs and this one does not hold. So the catalog
/// a child is resolved against is the WHOLE catalog of the SESSION the program runs in, which
/// cannot be held here as this crate's own: it is declared by the session as it takes the
/// catalog ([`EnvironmentPrograms::installed_in_session`]), and held WEAKLY, so the catalog that
/// holds this interpreter is not kept alive by it.
///
/// The catalog of a session that still STANDS is the one a child resolves against: a session
/// that is over holds nothing, and a child started from inside a program is always started while
/// that program's own session stands. So a declaration made while a live one is held changes
/// nothing — the session a program runs in installs its catalog before a line of the script is
/// read, and the sessions a CHILD of that program runs in are inside it.
///
/// A delivery whose program was never installed in a session at all leaves the interpreter's
/// programs with no child catalog: a child then resolves against the environment's own
/// utilities alone, which is what a program of an environment with nothing installed in it
/// starts.
#[derive(Debug, Default)]
pub struct MachinePrograms {
    /// The catalog of the session these programs are installed in, for as long as it stands.
    held: ::std::sync::Mutex<Option<::std::sync::Weak<dyn EnvironmentPrograms>>>,
}

impl MachinePrograms {
    /// Declare `catalog` the programs of the guest these programs are installed in, for as long
    /// as the session holding it stands.
    ///
    /// A declaration made while a catalog that still stands is held changes nothing (see the
    /// type's own docs).
    pub fn installed_in(&self, catalog: &Arc<dyn EnvironmentPrograms>) {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        if held.as_ref().and_then(::std::sync::Weak::upgrade).is_some() {
            return;
        }
        *held = Some(Arc::downgrade(catalog));
    }

    /// The guest's catalog, for as long as it stands.
    fn catalog(&self) -> Option<Arc<dyn EnvironmentPrograms>> {
        self.held
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(::std::sync::Weak::upgrade)
    }
}

/// The Python interpreter for the guest of a managed node, as the programs its environment
/// provides — spending from `allowance`, which is the REQUEST's and is shared by every guest
/// session that request performs, and making the AWS calls of the programs it runs through
/// `aws`, which is the MACHINE's own seam.
///
/// `exports` is the network-filesystem data plane beside this machine, which is what serves a
/// path of a filesystem the machine has MOUNTED to the program live
/// ([`GuestInterpreter::exports`]).
#[must_use]
pub fn interpreter_programs(
    allowance: &Arc<ProgramAllowance>,
    aws: Option<AwsAccess>,
    exports: Option<::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::NfsClient>,
    machine: &Arc<MachinePrograms>,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(GuestInterpreter {
        allowance: Arc::clone(allowance),
        aws,
        exports,
        machine: Arc::clone(machine),
        bound: ::std::sync::Mutex::new(Vec::new()),
    })
}

/// The filesystems the machine has MOUNTED that this interpreter serves LIVE to a program,
/// read off the session's own mount table.
///
/// Each mount of the session names what was mounted, exactly as the command that made it wrote
/// it ([`::service_common::posix_shell_volume::MountFacts::source`]), so the data plane that
/// served that mount resolves the FILE SYSTEM back from the same name it answered the mount
/// at — under the same admission, which is why the options that mount was made with are handed
/// over with the name: an export that served its mount against a credential hands its files to
/// this second reader against the same one. A mount it answers for none of (another data
/// plane's, a local device) is left to the machine's own storage. The handle each one carries
/// is the shared tree, never a copy.
fn mounted_file_systems(
    exports: Option<
        &::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::NfsClient,
    >,
    files: &dyn ProgramFiles,
) -> Vec<::service_com_amazonaws_lambda_awsgirapiservice::state::FileSystemMount> {
    let Some(exports) = exports else {
        return Vec::new();
    };
    let mut mounted = Vec::new();
    for (point, facts) in files.mounts() {
        let Some((server, export_path)) =
            ::service_common::posix_shell_mounts::mount_source(&facts.source)
        else {
            continue;
        };
        let Some(exported) = exports.exported_file_system(&server, Some(&facts.options)) else {
            continue;
        };
        mounted.push(
            ::service_com_amazonaws_lambda_awsgirapiservice::state::FileSystemMount {
                local_mount_path: point,
                device: ::service_com_amazonaws_lambda_awsgirapiservice::state::device_of(
                    &exported.file_system_id,
                ),
                file_system_id: exported.file_system_id,
                // A machine mounts the FILE SYSTEM, not an access point of it, so nothing
                // enforces an identity or a root directory other than the one the mount
                // itself was rooted at, and the mount is as writable as the mount command
                // made it.
                access_point_id: String::new(),
                root_directory: export_path,
                uid: None,
                gid: None,
                secondary_gids: Vec::new(),
                root_creation: None,
                // ... and the mount is as writable as the mount COMMAND made it: a filesystem
                // mounted read-only is read-only to the program too, which is the same reading
                // the session's own commands take of those options
                // (`::service_common::posix_shell_volume::ShellVolume::is_read_only`).
                writable: !::service_common::posix_shell_mounts::is_read_only(&facts.options),
                files: exported.files,
                // ... and WHAT the machine's own mount table reports this mount as, which is
                // what a CHILD of the program asks about it: the row the command that made the
                // mount wrote.
                reported_as: Some(facts),
            },
        );
    }
    mounted
}

impl EnvironmentPrograms for GuestInterpreter {
    /// The invocation performed for a caller that asks this form: with no environment, because
    /// this form carries none, and reporting what the program wrote to standard output alone.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let invocation = ProgramInvocation {
            name,
            arguments,
            standard_input: None,
            working_directory: "",
            environment: &BTreeMap::new(),
            error_stream_file: None,
        };
        self.run_invocation(&invocation, files)
            .map(|streams| ProgramOutcome {
                status: streams.status,
                output: streams.output,
            })
    }

    /// The form the session asks, answered as the BYTES the program wrote on standard output: a
    /// program's standard output is a sequence of bytes, and a program that writes a payload
    /// through the binary buffer under that stream writes bytes that are no text at all — so what
    /// it wrote is answered as those bytes and lands on a redirected stream, and in the stage of a
    /// pipeline after it, exactly as it was written.
    fn performed_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<::service_common::posix_shell_session::ProgramAnswer> {
        let (streams, output) = self.performed_program(invocation, files)?;
        Some(::service_common::posix_shell_session::ProgramAnswer::Bytes(
            ::service_common::posix_shell_session::ProgramByteStreams {
                status: streams.status,
                output,
                errors: streams.errors,
            },
        ))
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.performed_program(invocation, files)
            .map(|(streams, _)| streams)
    }

    /// The interpreter itself, under either name it is installed under: a program of the guest
    /// a caller may ask whether the environment has at all, which is how a child naming it is
    /// resolved before anything is run.
    fn provides(&self, name: &str) -> bool {
        let name = name.rsplit('/').next().unwrap_or(name);
        INTERPRETERS.contains(&name)
    }

    /// The servers the program this interpreter ran last BOUND ([`GuestInterpreter::bound`]),
    /// taken: the component that holds the ports of the machine records them, and one run's
    /// servers are reported once.
    fn bound_served_programs(&self) -> Vec<BoundServedProgram> {
        let mut bound = self
            .bound
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        ::std::mem::take(&mut *bound)
    }

    /// The catalog a CHILD of a program this interpreter runs is resolved against: the whole
    /// catalog of the session the program runs in, which is the machine's own programs beside
    /// the ones this service installed ([`MachinePrograms`]).
    fn installed_in_session(&self, catalog: &Arc<dyn EnvironmentPrograms>) {
        self.machine.installed_in(catalog);
    }
}

impl GuestInterpreter {
    /// ONE invocation of this interpreter, performed: what the command reports and the BYTES the
    /// program wrote on standard output, which both forms this catalog answers from
    /// ([`EnvironmentPrograms::run_invocation`] reports the lines those bytes spell,
    /// [`EnvironmentPrograms::performed_invocation`] the bytes themselves).
    ///
    /// `None` for a name this environment provides no program for, which is every name but the
    /// interpreter's own: nothing of such an invocation is performed here.
    fn performed_program(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<(ProgramStreams, Vec<u8>)> {
        // A program named by its absolute path is the same program, as a shell resolving a
        // name on `PATH` finds.
        let name = invocation
            .name
            .rsplit('/')
            .next()
            .unwrap_or(invocation.name);
        if !INTERPRETERS.contains(&name) {
            return None;
        }
        let read = Invocation::read(invocation.arguments, invocation.standard_input, files);
        Some(match read {
            Invocation::Usage { message, status } => (
                ProgramStreams {
                    status,
                    output: Vec::new(),
                    errors: vec![format!("{name}: {message}")],
                },
                Vec::new(),
            ),
            // A stream with nothing on it is a program with nothing in it, which is what an
            // interpreter reading its program from one that is at its end runs.
            Invocation::Nothing => (
                ProgramStreams {
                    status: SUCCESS,
                    ..ProgramStreams::default()
                },
                Vec::new(),
            ),
            // A program to run: it runs ON the machine, so it is handed the files the
            // machine's storage holds before a line of it is read and what it left is kept on
            // that storage afterwards ([`super::guest_machine_files`]).
            Invocation::Program { event } => {
                let held = held_by_the_machine(files);
                let file_systems = mounted_file_systems(self.exports.as_ref(), files);
                let ran = performed(
                    PerformedProgram {
                        name,
                        event: &with_the_machines_files(event.clone(), &held),
                        environment: invocation.environment,
                        allowance: &self.allowance,
                        aws: self.aws.clone(),
                        file_systems: &file_systems,
                        machine: self.machine.catalog(),
                    },
                    // A program a COMMAND delivered: the agent performing that command waits
                    // for it, so it is held to the spans such a program has always had.
                    DELIVERED_PROGRAM,
                );
                keep_what_was_left(files, &ran.left);
                // A program that got as far as its own accept loop is SERVING: the ports it
                // bound are ports this machine is listening on from here on, and what each of
                // them answers is this same program, run again over whatever the machine holds
                // when the request arrives ([`ServingProgram`]).
                //
                // ONE handle for the whole program, however many ports it bound: the program,
                // its arguments and its environment are the same for each of them, so the ports
                // share the handle rather than each holding a copy of the program's text.
                if !ran.bound.is_empty() {
                    let program: Arc<dyn ::service_common::posix_shell_session::ServedProgram> =
                        Arc::new(ServingProgram {
                            name: name.to_string(),
                            event: event.clone(),
                            environment: invocation.environment.clone(),
                            aws: self.aws.clone(),
                            answered: ::std::sync::Mutex::new(None),
                        });
                    let mut bound = self
                        .bound
                        .lock()
                        .unwrap_or_else(::std::sync::PoisonError::into_inner);
                    for port in &ran.bound {
                        bound.push(BoundServedProgram {
                            port: *port,
                            program: Arc::clone(&program),
                        });
                    }
                }
                (ran.streams, ran.output_bytes)
            }
        })
    }
}

/// A SERVER one of this guest's own Python programs is: the program that bound the port, run
/// again for each request that port is asked.
///
/// A program that serves does not return — it sits in its own accept loop for the life of the
/// machine — so there is no run to hold open and no thread of this process waiting in one.
/// What stands instead is the program ITSELF: each request runs it again, over the machine's
/// storage AS IT STANDS at that instant, and stops it at the same accept loop, and the request
/// is then handed to the server it started through that server's own accept path. So the
/// status, the media type and the bytes a client reads back are what the program's own handler
/// produced, and a handler that reads a file of the machine answers out of what the machine
/// holds now.
#[derive(Debug)]
struct ServingProgram {
    /// The name the interpreter was invoked under, which its diagnostics carry.
    name: String,
    /// The program itself, as the event the kernel is handed: its source, the file name its
    /// frames carry and the arguments it reads as `sys.argv`.
    event: ::serde_json::Value,
    /// The variables the session the server was started in held, which is the environment the
    /// program runs with — the environment a service started by the init system keeps.
    environment: BTreeMap<String, String>,
    /// The seam the program's own AWS SDK calls are made through
    /// ([`GuestInterpreter::aws`]).
    aws: Option<AwsAccess>,
    /// The answer this server last produced, with the REQUEST it answered and the state of the
    /// machine it answered out of ([`Answered`]).
    ///
    /// A load balancer in front of such a server asks it the same question over and over —
    /// `HealthCheckIntervalSeconds` apart, for as long as the target is registered — and a
    /// script that waits for its own endpoint asks it twice in a row. The same program over the
    /// same storage for the same request computes the same answer, so the one it already
    /// computed is the answer, and the program is run again as soon as anything it reads has
    /// moved. That is what keeps a machine whose workload is a program of its own as cheap to
    /// READ as one whose workload is a packaged server.
    answered: ::std::sync::Mutex<Option<Answered>>,
}

/// The answer [`ServingProgram`] last produced, and what it was the answer TO: the request, and
/// the state of the machine's storage the program read it out of.
#[derive(Debug)]
struct Answered {
    /// The request the program was asked.
    request: ServedProgramRequest,
    /// What the machine held when it answered, as the digest of the files and directories the
    /// program was handed — so any write to the machine between two requests is a new state and
    /// the program runs again.
    machine: u64,
    /// What it answered.
    answer: ServedProgramAnswer,
}

impl ::service_common::posix_shell_session::ServedProgram for ServingProgram {
    fn answer(
        &self,
        request: &ServedProgramRequest,
        files: &dyn ProgramFiles,
    ) -> Option<ServedProgramAnswer> {
        let held = held_by_the_machine(files);
        let machine = digest_of_the_machine(&held);
        if let Some(answered) = self
            .answered
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
            .as_ref()
            .filter(|answered| answered.machine == machine && &answered.request == request)
        {
            return Some(answered.answer.clone());
        }
        let mut event = with_the_machines_files(self.event.clone(), &held);
        if let Some(members) = event.as_object_mut() {
            members.insert(
                "request".to_string(),
                ::serde_json::json!({
                    "method": request.method,
                    "path": request.path,
                    "port": request.port,
                }),
            );
        }
        // A request is not the send that started the server, so it spends an allowance of its
        // own: the programs of the request that deployed this workload are long finished, and
        // a server that answered one request is not thereby one run closer to answering none.
        // What bounds THIS run instead is the span the caller waiting for the answer gives a
        // server at all ([`SERVED_ANSWER`]) — the run's own clock, the host time it may take,
        // the wait for one of this process's places and the wait for its thread, each of them
        // seconds rather than the minutes a delivered program may spend.
        let ran = performed(
            PerformedProgram {
                name: &self.name,
                event: &event,
                environment: &self.environment,
                allowance: &ProgramAllowance::for_one_request(),
                aws: self.aws.clone(),
                // A server answers out of the machine's own storage, which the run is handed
                // whole: the filesystems the machine had MOUNTED are resolved from a session's
                // own mount table and there is no session here, and a child of this program is
                // resolved against the guest's catalog, which stands for the life of the
                // delivery that assembled it rather than for the life of the server.
                file_systems: &[],
                machine: None,
            },
            SERVED_ANSWER,
        );
        let answer = ran.response?;
        *self
            .answered
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner) = Some(Answered {
            request: request.clone(),
            machine,
            answer: answer.clone(),
        });
        Some(answer)
    }
}

/// What the machine HELD when a program of it was run, as one number
/// ([`Answered::machine`]): the files it was handed and the directories they stand in, in the
/// order the crossing lists them.
fn digest_of_the_machine(held: &HeldByTheMachine) -> u64 {
    use ::std::hash::{Hash, Hasher};
    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    held.directories.hash(&mut hasher);
    held.files.hash(&mut hasher);
    hasher.finish()
}

/// `event` with the files of the machine's storage in it, and the bounds the run hands them
/// back under ([`super::guest_machine_files`]): what the program reads and writes is the
/// machine's own tree, which the kernel puts in the run's filesystem before the program runs
/// and reports the difference of afterwards.
fn with_the_machines_files(
    mut event: ::serde_json::Value,
    held: &HeldByTheMachine,
) -> ::serde_json::Value {
    let storage = ::serde_json::json!({
        "root": GUEST_STORAGE_ROOT,
        "directories": held.directories,
        "files": held.files,
        "maxFiles": MAX_STORAGE_FILES,
        "maxFileBytes": MAX_STORAGE_FILE_BYTES,
        "maxBytes": MAX_STORAGE_BYTES,
        "maxDepth": MAX_STORAGE_DEPTH,
    });
    if let Some(members) = event.as_object_mut() {
        members.insert("storage".to_string(), storage);
    }
    event
}

/// What a command's words ask the interpreter to run.
#[derive(Debug)]
enum Invocation {
    /// A program to run, as the event the kernel is handed.
    Program {
        /// The event document: the source or the module, the file name its frames carry, and
        /// the arguments the program reads as `sys.argv`.
        event: ::serde_json::Value,
    },
    /// Nothing to run at all.
    Nothing,
    /// The interpreter's own usage failure: what it reports and the status it exits with.
    Usage { message: String, status: i32 },
}

/// The options the interpreter takes a VALUE for in the next word, each of which changes
/// nothing a program of this guest observes: the warning filter, the implementation option, and
/// where the interpreter would start a check from.
const VALUED_OPTIONS: &[&str] = &["-W", "-X", "--check-hash-based-pycs"];

/// The flag options this interpreter performs by IGNORING them: each one changes how the
/// interpreter itself is set up — unbuffered streams, which paths are on the import path,
/// whether bytecode is written, how loudly it reports — and none of them changes what a
/// program computes or writes, which is what a command reads back.
const IGNORED_OPTIONS: &[&str] = &[
    "-b", "-B", "-d", "-E", "-I", "-O", "-OO", "-P", "-q", "-s", "-S", "-u", "-v", "-x",
];

/// The option that names the program on the command line itself.
const COMMAND_OPTION: &str = "-c";

/// The option that names a MODULE to run as `__main__`.
const MODULE_OPTION: &str = "-m";

/// The operand that names standard input as where the program is read from.
const STANDARD_INPUT_OPERAND: &str = "-";

/// The file name the frames of a program read from standard input carry, which is what CPython
/// names it.
const STANDARD_INPUT_FILE: &str = "<stdin>";

/// The file name the frames of a program given on the command line carry.
const COMMAND_FILE: &str = "<string>";

/// How large a program this interpreter reads at all.
///
/// The program is a caller's text — the script's own here-document, or a file of the machine's
/// storage — so what one invocation can hand the engine is bounded here. It is the size one
/// line of a command document can carry in full.
const MAX_PROGRAM_BYTES: usize = 256 * 1024;

/// How many words one program reads as its arguments.
const MAX_ARGUMENTS: usize = 256;

impl Invocation {
    /// What `arguments` ask the interpreter to run, with `standard_input` as what the command
    /// would read on standard input and `files` as the machine's own storage.
    ///
    /// The option grammar is CPython's own, in the forms a script written against an
    /// interpreter uses: the program on [`COMMAND_OPTION`], the module on [`MODULE_OPTION`],
    /// standard input for [`STANDARD_INPUT_OPERAND`] and a file of the machine's storage for a
    /// path — with the words after the program its own arguments, as `sys.argv` carries them.
    /// An option this reading does not perform is reported as the interpreter's own usage
    /// failure rather than performed as something else.
    fn read(
        arguments: &[String],
        standard_input: Option<&str>,
        files: &dyn ProgramFiles,
    ) -> Self {
        let mut words = arguments.iter().map(String::as_str);
        while let Some(word) = words.next() {
            if word == COMMAND_OPTION {
                let Some(source) = words.next() else {
                    return Self::usage(format!("Argument expected for the {COMMAND_OPTION} option"));
                };
                return Self::source(source, COMMAND_FILE, COMMAND_OPTION, words, standard_input);
            }
            if word == MODULE_OPTION {
                let Some(module) = words.next() else {
                    return Self::usage(format!("Argument expected for the {MODULE_OPTION} option"));
                };
                return Self::module(module, words, standard_input);
            }
            if word == STANDARD_INPUT_OPERAND {
                return Self::from_standard_input(standard_input, words);
            }
            if VALUED_OPTIONS.contains(&word) {
                if words.next().is_none() {
                    return Self::usage(format!("Argument expected for the {word} option"));
                }
                continue;
            }
            if IGNORED_OPTIONS.contains(&word) {
                continue;
            }
            if word == "-V" || word == "--version" {
                // The release is the interpreter's OWN, read off the interpreter running the
                // program rather than written out here.
                return Self::source(VERSION_PROGRAM, COMMAND_FILE, COMMAND_OPTION, words, None);
            }
            if word.starts_with('-') {
                return Self::Usage {
                    message: format!("Unknown option: {word}"),
                    status: USAGE_FAILURE,
                };
            }
            // A path operand: the program is the file the machine's storage holds there, which
            // is where a script that WROTE a program runs it from.
            let Some(source) = files.read(word) else {
                return Self::Usage {
                    message: format!(
                        "can't open file '{word}': [Errno 2] No such file or directory"
                    ),
                    status: USAGE_FAILURE,
                };
            };
            if source.len() > MAX_PROGRAM_BYTES {
                return Self::too_large();
            }
            return Self::source(&source, word, word, words, standard_input);
        }
        // No program named at all: the interpreter reads one from standard input, as it does
        // when it is given neither a file nor a command.
        Self::from_standard_input(standard_input, words)
    }

    /// The invocation of a program read from STANDARD INPUT — a here-document, a pipeline's
    /// earlier stage, or the file an input redirection named.
    ///
    /// The program ITSELF came off that stream, so the program reads nothing on it: an
    /// interpreter that read its program from standard input leaves the stream at its end,
    /// which is what a program reading it then finds.
    fn from_standard_input<'a>(
        standard_input: Option<&str>,
        rest: impl Iterator<Item = &'a str>,
    ) -> Self {
        match standard_input {
            Some(source) if source.len() > MAX_PROGRAM_BYTES => Self::too_large(),
            Some(source) => Self::source(
                source,
                STANDARD_INPUT_FILE,
                STANDARD_INPUT_OPERAND,
                rest,
                None,
            ),
            None => Self::Nothing,
        }
    }

    /// The invocation of the program `source`, whose frames name `file`, with `first` as the
    /// word the program reads as `sys.argv[0]`, `rest` as the arguments after it and `stdin` as
    /// what the command reads on STANDARD INPUT — which is what a program reading `sys.stdin`
    /// reads, the way `… | python3 -c …` hands a program the stage before it.
    fn source<'a>(
        source: &str,
        file: &str,
        first: &str,
        rest: impl Iterator<Item = &'a str>,
        stdin: Option<&str>,
    ) -> Self {
        Self::Program {
            event: ::serde_json::json!({
                "source": source,
                "file": file,
                "argv": argv(first, rest),
                "stdin": stdin.unwrap_or_default(),
            }),
        }
    }

    /// The invocation of the MODULE `module`, run as `__main__` the way `-m` runs one, with
    /// `stdin` as what it reads on standard input.
    fn module<'a>(
        module: &str,
        rest: impl Iterator<Item = &'a str>,
        stdin: Option<&str>,
    ) -> Self {
        Self::Program {
            event: ::serde_json::json!({
                "module": module,
                "argv": argv(module, rest),
                "stdin": stdin.unwrap_or_default(),
            }),
        }
    }

    /// The usage failure of an option written without the value it takes.
    fn usage(message: String) -> Self {
        Self::Usage {
            message,
            status: USAGE_FAILURE,
        }
    }

    /// The failure of a program larger than this interpreter reads at all.
    fn too_large() -> Self {
        Self::Usage {
            message: format!(
                "the program is larger than the {MAX_PROGRAM_BYTES} bytes one invocation may \
                 carry"
            ),
            status: USAGE_FAILURE,
        }
    }
}

/// What a program reads as `sys.argv`: the word naming the program itself, then the words
/// after it, bounded by [`MAX_ARGUMENTS`].
fn argv<'a>(first: &str, rest: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut argv = vec![first.to_string()];
    argv.extend(rest.take(MAX_ARGUMENTS).map(str::to_string));
    argv
}

/// The program `-V` runs: the release of the interpreter the program is running on, in the one
/// line CPython writes for that option.
const VERSION_PROGRAM: &str = "import sys\n\
     print('Python ' + '.'.join(str(part) for part in sys.version_info[:3]))\n";

/// Run `event`'s program in the contained interpreter and answer what it came to — or, where
/// this emulator will run no program for this command, report exactly that.
///
/// Three bounds are taken BEFORE a line of the program is read, and each of them is the host's:
///
/// * the REQUEST's own allowance ([`ProgramAllowance`]), which every program of every script
///   that request delivers spends from, so what one request can make this process run is
///   bounded whatever its script and its node selection come to. It is READ first of all
///   ([`ProgramAllowance::spent_out`]) and TAKEN once a place is held, so a program this
///   emulator will not run is reported without anything being set up for it;
/// * one of this process's run PLACES ([`RUN_PLACES`]), waited for only a bounded span and
///   charged to the request whether or not a program then runs, so a program never queues
///   behind another request's for as long as that one lasts and the interpreters standing at one
///   instant are bounded;
/// * the run's own budget and clock ([`run_budget`], [`HOST_CEILING`]).
///
/// None of those waits happens on a worker of the asynchronous runtime: the caller serving a
/// request performs the whole delivery on a blocking thread
/// ([`super::guest_execution::perform_delivery`]), which is what keeps that request cancellable
/// while a program runs.
///
/// The run happens on a THREAD OF ITS OWN, given the stack a run of caller-supplied code is
/// given ([`RUN_STACK_BYTES`]): the interpreter is recursive over the program's own syntax, so
/// a program inside the recursion limit the engine clamps is answered by that limit rather than
/// by the stack of whichever thread served the request. That thread holds the place and is
/// waited for no longer than [`HOST_WAIT`] — past which the run has been given up on, the
/// command is answered, and the thread keeps its place until it really ends — so the command
/// that invoked the interpreter is never left waiting on it. A run that unwound is contained ON
/// that thread, because this is performed with the guest's own store guard held (the one place
/// every program of a guest runs), so an unwind reaching the thread that served the request
/// would poison that guard for every later caller.
/// ONE program this module is to run, as the caller states it: everything about the run that is
/// not the SPANS it is held to ([`RunSpans`], which the two kinds of caller state differently).
struct PerformedProgram<'a> {
    /// The name the interpreter was invoked under, which its diagnostics carry.
    name: &'a str,
    /// The event the kernel is handed: the program, its arguments, what it reads on standard
    /// input, and what the machine holds.
    event: &'a ::serde_json::Value,
    /// The variables the program runs with.
    environment: &'a BTreeMap<String, String>,
    /// What the programs of this request may spend between them ([`ProgramAllowance`]).
    allowance: &'a Arc<ProgramAllowance>,
    /// The seam the program's own AWS SDK calls are made through.
    aws: Option<AwsAccess>,
    /// The filesystems the machine has MOUNTED, served live to the program.
    file_systems: &'a [::service_com_amazonaws_lambda_awsgirapiservice::state::FileSystemMount],
    /// The programs of the guest a CHILD of this program is resolved against.
    machine: Option<Arc<dyn EnvironmentPrograms>>,
}

fn performed(program: PerformedProgram<'_>, spans: RunSpans) -> Ran {
    let PerformedProgram {
        name,
        event,
        environment,
        allowance,
        aws,
        file_systems,
        machine,
    } = program;
    // The REQUEST's own allowance is READ first of all: a request this emulator will run no
    // further program for is answered here, because whether a place of this process is free
    // changes nothing about such a program — so it is reported straight away rather than queued
    // for an interpreter it would hand straight back unused, which would make a refusal cost as
    // much of this host as a run, and cost MORE the busier this process is.
    if allowance.spent_out() {
        return no_allowance_left(name);
    }
    // Then ONE of this process's places, before anything of the program is set up — and the wait
    // for it is charged to the request whether or not a program then runs.
    let began = ::std::time::Instant::now();
    let place = RUN_PLACES.taken(spans.place_wait);
    allowance.spent(began.elapsed());
    let Some(place) = place else {
        return not_run(
            name,
            &format!(
                "no interpreter of this emulator was free: it runs {MAX_CONCURRENT_PROGRAMS} \
                 programs at once"
            ),
        );
    };
    if !allowance.taken() {
        // The place goes straight back: nothing of this program runs.
        drop(place);
        return no_allowance_left(name);
    }
    let event = event.to_string();
    let environment = environment.clone();
    // The filesystems the machine has MOUNTED, which the program's own filesystem calls are
    // served out of for the paths that lie on them ([`GuestInterpreter::exports`]): the shared
    // trees themselves, so they cross onto the run's thread as handles and not as copies.
    let file_systems = file_systems.to_vec();
    // The thread answers through this, so the command can give up on a run without giving up
    // the thread: a run this emulator stopped waiting for keeps its permit until it ends.
    let (sender, receiver) = ::std::sync::mpsc::sync_channel(1);
    let spawned = ::std::thread::Builder::new()
        .name("node-guest-python".to_string())
        .stack_size(RUN_STACK_BYTES)
        .spawn(move || {
            // Held for as long as the run really lasts, whoever is still waiting for it.
            let _place = place;
            let run = || {
                let modules = vec![
                    PackageModule {
                        path: format!("{KERNEL_MODULE}.py"),
                        source: KERNEL_SOURCE.to_string(),
                    },
                    // ... and the ONE serving layer this workspace puts under a program that
                    // binds a port, which the kernel imports
                    // ([`::service_common::posix_shell_session::SERVING_LAYER_MODULE`]).
                    PackageModule {
                        path: SERVING_LAYER_MODULE_PATH.to_string(),
                        source: SERVING_LAYER_MODULE.to_string(),
                    },
                ];
                // The run is served in an execution environment this process already has
                // STANDING where there is one ([`warm_pool::serve_program`]): standing one up
                // is the larger half of what a run costs and none of it depends on the program,
                // so a client that reads its machines through one program after another pays
                // that half once rather than per program. An environment a program has run in
                // is not kept, and one that finds none standing builds its own on THIS thread
                // — so what a program observes is the same either way.
                ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::warm_pool::serve_program(
                    ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::warm_pool::GuestServed {
                        modules,
                        handler: KERNEL_HANDLER.to_string(),
                        // The environment the program runs with: the variables the session
                        // holds, which the engine installs where a program reads them
                        // (`os.environ`) before any of its code is read. Nothing of THIS
                        // process's own environment is in it — the session's variables are the
                        // machine's and the script's.
                        environment,
                        // The instruction set the environment the program runs in has, which
                        // the run reports as its own machine. The guest names none here — what
                        // `uname` answers in the guest is the machine's own program's answer —
                        // so it is the one the engine reports when none is named.
                        architecture:
                            ::service_com_amazonaws_lambda_awsgirapiservice::state::DEFAULT_ARCHITECTURE
                                .to_string(),
                        event: Some(event),
                        budget: run_budget(spans.ceiling),
                        // How the program reaches the rest of this emulator through the AWS
                        // SDK the interpreter supplies: the MACHINE's own seam, signed as the
                        // role its instance profile carries and held to what its network
                        // carries ([`super::guest_execution::guest_sdk_access`]). A machine
                        // this emulator can sign no call for is given none, and its programs
                        // report every call as one that was not made.
                        aws,
                        // And it mounts no Amazon EFS file system as a FUNCTION does — but the
                        // MACHINE may have mounted one, and a path of a filesystem the machine
                        // mounted is that filesystem's own rather than the machine's storage,
                        // so it is served live out of the one tree every client of it shares
                        // ([`GuestInterpreter::exports`]). Every other path is the machine's
                        // own, served at its root ([`super::guest_machine_files`]).
                        file_systems,
                        // The run's writable storage is the MACHINE's own, served at its root:
                        // the files the program opens are the machine's, at the paths the
                        // commands of the same script name them by
                        // ([`super::guest_machine_files`]).
                        storage_root: GUEST_STORAGE_ROOT.to_string(),
                        // ... and the programs a CHILD of this program is resolved against are
                        // the machine's own ([`MachinePrograms`]): a program of a guest starts
                        // the guest's programs, so `subprocess` reaches the AWS CLI the image
                        // ships exactly as the line of the script around it does.
                        guest: python::GuestEnvironment::providing(machine.as_ref()),
                        // The clock the run's own span is read against: one the RUN drives, a
                        // tick per traced event it delivers and the waits it asks for, stating
                        // beside it what the run may take of THIS host.
                        //
                        // A wait the program asks for REALLY passes ([`Clock::waiting`]): a
                        // program of a guest is observed WHILE IT IS IN FLIGHT by whatever runs
                        // beside it — the program a command delivered to another node of the
                        // same shared filesystem, which the two exchange barrier files through
                        // — so a wait spent on the run's own clock alone would be a wait
                        // nothing else could make progress during.
                        clock: Clock::driven(CLOCK_TICK).within(spans.host_ceiling).waiting(),
                    },
                )
            };
            let contained =
                ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(run)).ok();
            let _ = sender.send(contained);
        });
    if spawned.is_err() {
        return not_run(name, "the program could not be given a thread to run on");
    }
    match receiver.recv_timeout(spans.host_wait) {
        Ok(Some(finished)) => {
            // What the run took of THIS host is charged to the request, so the programs of one
            // request cannot spend more of it between them than the allowance allows.
            allowance.spent(finished.elapsed);
            answered(name, &finished.completion, spans)
        }
        // The thread ended without answering: there is no outcome of a program to report.
        Ok(None) => not_run(name, "the program ended without answering"),
        // The thread has still not answered a grace period past the host time one run may take
        // — which the engine has by then stopped the run on — so this emulator gave up on it,
        // and the command says exactly that.
        Err(_) => {
            allowance.spent(spans.host_wait);
            not_run(
                name,
                &format!(
                    "the program was given up on: it had not answered within the {} seconds \
                     this emulator waits for one run",
                    spans.host_wait.as_secs()
                ),
            )
        }
    }
}

/// What one run of a guest program came to: the two streams and the status the command reports
/// ([`ProgramStreams`]), and what the program LEFT on the machine's storage
/// ([`LeftOnTheMachine`], kept on that storage by the caller).
#[derive(Debug, Default)]
struct Ran {
    /// What the command reports.
    streams: ProgramStreams,
    /// What the program wrote on standard OUTPUT, as the BYTES it wrote: a program's standard
    /// output is a sequence of bytes, and a program that writes a payload through the binary
    /// buffer under that stream writes bytes that are no text at all, so what it wrote crosses
    /// back as those bytes ([`ProgramByteStreams`]). The same bytes are reported as the LINES they
    /// spell in `streams` for a caller that reads lines.
    output_bytes: Vec<u8>,
    /// What the machine holds afterwards that it did not hold before.
    left: LeftOnTheMachine,
    /// The ports the program BOUND a server on, in the order it bound them — empty for a
    /// program that started no server ([`ServingProgram`]).
    bound: Vec<i32>,
    /// What the server the program started answered the request this run carried, where it
    /// carried one — `None` for a run that was given no request, and for one whose server
    /// wrote no response at all.
    response: Option<ServedProgramAnswer>,
}

/// What the command reports for a run the engine answered for.
fn answered(name: &str, completion: &Completion, spans: RunSpans) -> Ran {
    match completion {
        Completion::Returned(returned) => read_answer(name, returned),
        // The engine's LATCH: a run whose budget was spent is a stopped run whatever the
        // program went on to return or catch, so the bound is what this reports.
        Completion::Stopped(stop) => Ran {
            streams: ProgramStreams {
                status: RAISED,
                output: Vec::new(),
                errors: vec![format!("{name}: {}", stopped(*stop, spans))],
            },
            ..Ran::default()
        },
        // The kernel reports the program's own exception itself, so one that reaches here is
        // the kernel's or the interpreter's rather than the program's.
        Completion::Raised {
            error_type,
            error_message,
            ..
        } => Ran {
            streams: ProgramStreams {
                status: RAISED,
                output: Vec::new(),
                errors: vec![format!("{name}: {error_type}: {error_message}")],
            },
            ..Ran::default()
        },
        Completion::Internal(detail) => not_run(name, detail),
        Completion::Streamed { .. } => {
            not_run(name, "the program's answer was not the one the kernel reports")
        }
    }
}

/// How a run the engine STOPPED is reported, in the words of the bound it ran past.
fn stopped(stop: Stop, spans: RunSpans) -> String {
    match stop {
        Stop::Deadline => format!(
            "the program was stopped after the {} seconds one program of this guest may run",
            spans.ceiling.as_secs()
        ),
        Stop::HostCeiling => format!(
            "the program was stopped: it took more of this host's own time than the {} seconds \
             one program of this guest may take of it",
            spans.host_ceiling.as_secs()
        ),
        Stop::Steps => "the program was stopped after spending its step budget".to_string(),
        Stop::Memory => {
            "the program was stopped after taking more memory than one program of this guest may"
                .to_string()
        }
        Stop::Response => {
            "the program was stopped: it wrote more than one program of this guest may report"
                .to_string()
        }
        // The program took the language's own exit, which ends the interpreter running it
        // rather than passing a bound of this guest's.
        Stop::RuntimeExit { status } => {
            format!("the program exited with status {status}")
        }
        // The interpreter the program would have run in was never started. A program of this
        // guest is run by this engine directly rather than through a program of an execution
        // environment, so nothing of a run here reaches this end.
        Stop::Entrypoint => {
            "the interpreter the program would have run in was never started".to_string()
        }
    }
}

/// What a program the REQUEST's own allowance has no room for reports, in the words of BOTH its
/// factors: either one of them — the runs one request may make, and the host time they may take
/// between them — leaves that request running no further program ([`ProgramAllowance`]), and
/// which of them a program met is not a fact about that program.
///
/// One place, because the allowance is read twice for one program: before anything is set up for
/// it, and again when the run itself is taken.
fn no_allowance_left(name: &str) -> Ran {
    not_run(
        name,
        &format!(
            "this emulator has run the {MAX_PROGRAMS_PER_REQUEST} programs one request may run, \
             or the host time they may take between them"
        ),
    )
}

/// What a run that did not happen reports: the reason on standard error and a non-zero status,
/// and no output for work nothing performed — and nothing left on the machine, because nothing
/// of the program ran.
fn not_run(name: &str, reason: &str) -> Ran {
    Ran {
        streams: ProgramStreams {
            status: RAISED,
            output: Vec::new(),
            errors: vec![format!("{name}: {reason}")],
        },
        ..Ran::default()
    }
}

/// The two streams and the status the kernel ANSWERED with, as the command reports them, beside
/// what the program left on the machine's storage.
///
/// Each stream is reported in the LINES the program wrote it in, which is what the session
/// writes to its own standard output and standard error; a stream the program left unterminated
/// is still the line it wrote.
fn read_answer(name: &str, answer: &str) -> Ran {
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(answer) else {
        return not_run(name, "the program's answer could not be read");
    };
    // What the program wrote on standard OUTPUT, as the bytes it wrote: the kernel carries them
    // encoded, because a stream carries bytes and a payload a program computed is no text at all.
    let output_bytes = document
        .get("stdoutBytes")
        .and_then(::serde_json::Value::as_str)
        .and_then(|encoded| {
            ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, encoded).ok()
        })
        .unwrap_or_default();
    let lines = |written: &str| -> Vec<String> {
        let mut lines: Vec<String> = written.split('\n').map(str::to_string).collect();
        // A stream ending in a line break describes no line after the break.
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    };
    let written = |member: &str| -> Vec<String> {
        lines(
            document
                .get(member)
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default(),
        )
    };
    Ran {
        streams: ProgramStreams {
            status: document
                .get("exitCode")
                .and_then(::serde_json::Value::as_i64)
                .and_then(|status| i32::try_from(status).ok())
                .unwrap_or(SUCCESS),
            // The LINES those bytes spell, for a caller that reads the stream as text.
            output: lines(&String::from_utf8_lossy(&output_bytes)),
            errors: written("stderr"),
        },
        output_bytes,
        left: LeftOnTheMachine::read(&document),
        bound: read_bound_ports(document.get("bound")),
        response: read_response(document.get("response")),
    }
}

/// How many ports ONE run may report having BOUND a server on.
///
/// THE EMULATOR'S OWN BOUND: the list comes out of a caller-supplied program's own answer, and
/// each entry is a port the machine then holds a server for — so what one run can make this
/// process hold is bounded here rather than by the length that program chose. It is the number
/// of ports one guest may listen on at all
/// (`…ec2…::state::guest_services::MAX_GUEST_SERVERS`), past which the machine takes no further
/// server anyway.
const MAX_BOUND_PORTS: usize = 8;

/// The ports the program reported having BOUND a server on, as the machine may hold them:
/// within the range of a TCP port, each one once, and no more than [`MAX_BOUND_PORTS`] of them.
///
/// Read as a bound list rather than as whatever the program's answer carried, because the answer
/// is a caller-supplied program's own: a value outside the range names no port a server could be
/// reached at, a repeated one names the server already recorded, and the count is this
/// emulator's.
fn read_bound_ports(reported: Option<&::serde_json::Value>) -> Vec<i32> {
    let mut bound: Vec<i32> = Vec::new();
    let Some(ports) = reported.and_then(::serde_json::Value::as_array) else {
        return bound;
    };
    for port in ports
        .iter()
        .filter_map(::serde_json::Value::as_i64)
        .filter_map(|port| i32::try_from(port).ok())
        .filter(|port| SERVED_PORTS.contains(port))
    {
        if bound.len() >= MAX_BOUND_PORTS {
            break;
        }
        if !bound.contains(&port) {
            bound.push(port);
        }
    }
    bound
}

/// The response field whose value is the MEDIA TYPE of what a server wrote, which is the one
/// header of a served answer this reading takes: the rest are the program's own and travel
/// nowhere this emulator reports them.
const CONTENT_TYPE_FIELD: &str = "content-type";

/// What the server the program started ANSWERED, as the kernel reported it — `None` for a run
/// that was given no request and for one whose server wrote no response at all.
///
/// The body crosses as base64, because a server answers BYTES: a response is a document, an
/// image or anything else the handler wrote, so the bytes come back unchanged. A report this
/// reading cannot make sense of is no answer, which the caller reports as a server that did
/// not respond rather than as a response nothing wrote.
fn read_response(reported: Option<&::serde_json::Value>) -> Option<ServedProgramAnswer> {
    let reported = reported?.as_object()?;
    let status = reported
        .get("status")
        .and_then(::serde_json::Value::as_u64)
        .and_then(|status| u16::try_from(status).ok())?;
    let content_type = reported
        .get("headers")
        .and_then(::serde_json::Value::as_array)
        .and_then(|headers| {
            headers
                .iter()
                .filter_map(::serde_json::Value::as_array)
                .find(|field| {
                    field
                        .first()
                        .and_then(::serde_json::Value::as_str)
                        .is_some_and(|name| name.eq_ignore_ascii_case(CONTENT_TYPE_FIELD))
                })
                .and_then(|field| field.get(1))
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        })
        .filter(|declared| !declared.is_empty());
    let body = reported
        .get("body")
        .and_then(::serde_json::Value::as_str)
        .and_then(|encoded| {
            ::base64::Engine::decode(
                &::base64::engine::general_purpose::STANDARD,
                encoded,
            )
            .ok()
        })
        .unwrap_or_default();
    let took = reported
        .get("tookSeconds")
        .and_then(::serde_json::Value::as_f64)
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or(Duration::ZERO);
    Some(ServedProgramAnswer {
        status,
        content_type,
        body,
        took,
    })
}

/// The KERNEL one run resolves: the program that executes what the invocation named as
/// `__main__` and answers with the two streams it wrote and the status it ended on.
///
/// Ordinary Python, the way every module this workspace hands the interpreter is. It is NOT the
/// containment — that is the engine's, in host code the program cannot reach — it is the
/// INVOCATION: the program's `sys.argv`; its two output streams kept APART, because the
/// invocation reports each as a member of its own; and the status it ended on, which is zero
/// for a program that ran to its end, the status a `SystemExit` named, and one for a program
/// that ended on an uncaught exception, as CPython exits for each. What the command reads on
/// STANDARD INPUT is installed as the program's own `sys.stdin`, which is what `… | python3 -c
/// …` hands a program. Each of the three carries the BINARY BUFFER a standard stream of a Python
/// program has under it — "to write or read binary data from/to the standard streams, use the
/// underlying binary buffer object … `sys.stdout.buffer.write(b'abc')`" (the `sys` module's
/// documentation of `sys.stdin`, `sys.stdout` and `sys.stderr`) — so a program that writes the
/// bytes it computed, rather than lines of text, writes them to the stream its invocation was
/// given instead of ending on an attribute the stream does not have. The program's own
/// ENVIRONMENT is not this kernel's either: the host installs it before this runs.
///
/// It is also the two crossings of the boundary between the run's own filesystem and the
/// MACHINE's storage ([`super::guest_machine_files`], where the rule and the bounds live): the
/// files the machine holds are put in that filesystem before a line of the program is read, and
/// what the program LEFT — the files it wrote or changed and the ones it removed, as the
/// difference from what it was handed — is answered beside the two streams, for the host to keep
/// on the machine.
const KERNEL_SOURCE: &str = r#"
"""The program one `python3` invocation of a node's guest runs."""

import base64
import io
import os
import sys
import traceback

# The ONE serving layer this workspace puts under a program that binds a port and answers
# requests on it (`service_common::posix_shell_session::SERVING_LAYER_MODULE`), supplied to this
# run beside this kernel: the bind that reaches no operating system, the accept loop the program
# is stopped at, and the connection one request is handed to the server on.
import _served_program

# The two CROSSINGS of the MACHINE's own storage, supplied by the runtime this program is run
# by (`…lambda…::state::execution::guest_ephemeral`, whose `_machine_storage_serve` registers
# this module): what the machine holds is put in this run's filesystem through ONE call, and
# what the run holds afterwards is read back through one more — rather than a filesystem call
# per file in each direction, which is what handing over a machine's tree used to cost.
import _machine_storage


class _WrittenBytes:
    """The BINARY BUFFER under a standard stream the program WRITES, which is what
    `sys.stdout.buffer` and `sys.stderr.buffer` name: "to write or read binary data from/to the
    standard streams, use the underlying binary buffer object … `sys.stdout.buffer.write(b'abc')`"
    (the `sys` module's documentation of those streams).

    The bytes go on the stream as they are, so a program that writes a payload it computed — bytes
    that are no text at all — writes exactly those bytes.
    """

    def __init__(self, stream):
        self._stream = stream

    def write(self, data):
        """Write `data` on the stream, answering the bytes written, as this layer's write does."""
        held = bytes(data)
        self._stream.append(held)
        return len(held)

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def flush(self):
        """Nothing is buffered beside the stream itself."""

    def isatty(self):
        """No terminal is behind any stream of this run."""
        return False

    def fileno(self):
        raise OSError("this stream has no file descriptor")


class _Written:
    """ONE standard stream the program WRITES, held as the BYTES written to it.

    A stream is a sequence of bytes, and the text written on it is the bytes of that text in the
    encoding the stream carries — UTF-8, which is what a program's standard streams carry — so a
    program that writes lines and one that writes a payload through the binary buffer under it
    ([`_WrittenBytes`]) reach the same stream, and what the invocation reports is exactly the
    bytes written.
    """

    def __init__(self):
        self._held = []
        self.buffer = _WrittenBytes(self)

    def append(self, held):
        """Put `held`, which is bytes, on the stream."""
        self._held.append(held)

    def write(self, text):
        """Write `text` on the stream, answering the characters written, as a text stream does."""
        held = str(text)
        self._held.append(held.encode("utf-8"))
        return len(held)

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def flush(self):
        """Nothing is buffered beside the stream itself."""

    def isatty(self):
        return False

    def fileno(self):
        raise OSError("this stream has no file descriptor")

    def written(self):
        """Everything written on the stream, as the bytes it carries."""
        return b"".join(self._held)


class _ReadBytes:
    """The BINARY BUFFER under the standard stream the program READS, which is what
    `sys.stdin.buffer` names.

    What the command was given on standard input is TEXT, so what this reads are the bytes that
    text spells.
    """

    def __init__(self, text):
        self._text = text

    def read(self, size=-1):
        if size is None or size < 0:
            return self._text.read().encode("utf-8")
        return self._text.read(size).encode("utf-8")

    def readline(self, size=-1):
        if size is None or size < 0:
            return self._text.readline().encode("utf-8")
        return self._text.readline(size).encode("utf-8")

    def readlines(self):
        return [line.encode("utf-8") for line in self._text.readlines()]

    def flush(self):
        """Nothing is buffered beside the stream itself."""

    def isatty(self):
        return False

    def fileno(self):
        raise OSError("this stream has no file descriptor")


class _Given:
    """The standard stream the program READS: the text the command was given, with the binary
    buffer under it ([`_ReadBytes`]).

    Everything else a program asks of that stream is the text stream's own, so it is asked of that
    stream itself.
    """

    def __init__(self, initial=""):
        self._text = io.StringIO(initial)
        self.buffer = _ReadBytes(self._text)

    def __getattr__(self, name):
        return getattr(self.__dict__["_text"], name)

    def __iter__(self):
        return iter(self._text)


def _ran(event, namespace):
    """Execute what the invocation named, as `__main__`."""
    module = event.get("module")
    if module:
        import runpy

        runpy.run_module(module, run_name="__main__", alter_sys=True)
        return
    source = event.get("source") or ""
    name = event.get("file") or "<stdin>"
    exec(compile(source, name, "exec"), namespace)


def _reported(out, err):
    """The traceback of the exception in flight, as the interpreter writes one.

    The frame this kernel ran the program from is dropped, so the traceback names the
    program's own frames and nothing of the kernel around them.
    """
    kind, value, frames = sys.exc_info()
    inner = frames.tb_next if frames is not None else None
    err.write("".join(traceback.format_exception(kind, value, inner or frames)))


def _storage(event):
    """What the host stated about the MACHINE's storage: where it is served, what it holds and
    the bounds the files of it cross this boundary under."""
    stated = event.get("storage") or {}
    return {
        "root": stated.get("root") or "/",
        "directories": stated.get("directories") or [],
        "files": stated.get("files") or {},
        "maxFiles": int(stated.get("maxFiles") or 0),
        "maxFileBytes": int(stated.get("maxFileBytes") or 0),
        "maxBytes": int(stated.get("maxBytes") or 0),
        "maxDepth": int(stated.get("maxDepth") or 0),
    }


def _held(storage):
    """Put what the MACHINE holds in this run's filesystem, before a line of the program is read:
    the directories it has, then the files the commands around the program wrote, at the
    machine's own paths.

    The crossing is ONE call into the storage itself (`_machine_storage.restore`), which holds
    every entry the way a write through the filesystem's own calls holds one and charges it the
    same: a file of a machine's storage is BYTES, so the content crosses this boundary as base64
    and is held as the bytes it is — a program that opens an object its script fetched reads that
    object, not a reading of it as text.
    """
    sent = storage["files"]
    held = {}
    for path in sent:
        try:
            held[path] = base64.b64decode(sent[path])
        except ValueError:
            continue
    _machine_storage.restore(storage["directories"], held)
    return sent


def _left(storage, sent):
    """What the program LEFT on the machine: the files it wrote or changed, and the ones it
    removed.

    The DIFFERENCE from what the run was handed, so what crosses back is what the program really
    changed: a file it only read is not written again, and a path it removed is reported as
    removed rather than as a file a bound left out. What the storage holds is read back through
    ONE call (`_machine_storage.contents`) and compared here, within the same bounds a walk of it
    was held to — how many files cross back, how large one of them may be and how many bytes they
    come to between them.
    """
    found = {}
    bytes_found = 0
    holds = _machine_storage.contents()
    for path in sorted(holds):
        content = holds[path]
        if len(content) > storage["maxFileBytes"]:
            continue
        if len(found) >= storage["maxFiles"] or bytes_found >= storage["maxBytes"]:
            break
        bytes_found = bytes_found + len(content)
        found[path] = base64.b64encode(content).decode("ascii")
    written = {}
    for path in sorted(found):
        if sent.get(path) != found[path]:
            written[path] = found[path]
    removed = [path for path in sorted(sent) if path not in holds]
    return written, removed


def _served(request):
    """Hand ONE request to the server the program started, through the ONE serving layer this
    workspace supplies under such a program (`_served_program`): the server that bound the port
    the request addressed answers it, through its own accept path.

    `None` when the program started no server for that port, and when the one it started wrote
    no response at all.
    """
    try:
        port = int(request.get("port") or 0)
    except (TypeError, ValueError):
        port = 0
    return _served_program.answer(_served_program.server_on(port), request)


def main(event, context):
    storage = _storage(event)
    sent = _held(storage)
    out = _Written()
    err = _Written()
    given = _Given(event.get("stdin") or "")
    namespace = {"__name__": "__main__", "__file__": event.get("file") or ""}
    held_out, held_err, held_argv = sys.stdout, sys.stderr, sys.argv
    held_in = sys.stdin
    sys.stdout, sys.stderr, sys.stdin = out, err, given
    sys.argv = list(event.get("argv") or [""])
    status = 0
    response = None
    try:
        _served_program.install()
        try:
            _ran(event, namespace)
        except _served_program.Serving:
            # The program is SERVING: it got as far as its own accept loop, which is where a
            # real run of it stays for the life of the process.
            status = 0
        except SystemExit as ended:
            code = ended.code
            if code is None:
                status = 0
            elif isinstance(code, int):
                status = code
            else:
                # "If another type of object is passed, … it is printed to stderr and
                # results in an exit code of 1."
                err.write(str(code) + "\n")
                status = 1
        except BaseException:
            _reported(out, err)
            status = 1
        requested = event.get("request")
        if requested is not None and status == 0:
            try:
                response = _served(requested)
            except BaseException:
                _reported(out, err)
                response = None
    finally:
        sys.stdout, sys.stderr, sys.argv = held_out, held_err, held_argv
        sys.stdin = held_in
    written, removed = _left(storage, sent)
    return {
        "stdoutBytes": base64.b64encode(out.written()).decode("ascii"),
        "stderr": err.written().decode("utf-8", "replace"),
        "exitCode": status,
        "files": written,
        "removed": removed,
        "bound": _served_program.bound_ports(),
        "response": response,
    }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the allowance table: what a request's programs have spent of it, and whether
    /// this emulator then runs a further program of that request.
    #[derive(Debug)]
    struct AllowanceCase {
        case: &'static str,
        /// How many runs its programs have taken out of it already.
        taken: usize,
        /// How much of this host's own time those programs have been charged.
        spent: Duration,
        /// Whether a further program of the request is then run at all.
        runs: bool,
    }

    /// RULE: the allowance the programs of ONE REQUEST share is spent by EITHER of its factors —
    /// the runs it has left and the host time its programs may take between them — so a request
    /// that has spent either one runs no further program, whatever is left of the other.
    ///
    /// The rows span both factors and each side of both bounds: nothing spent, part of each, the
    /// last unit of each, exactly the bound, and past it.
    #[test]
    fn a_request_whose_allowance_is_spent_by_either_factor_runs_no_further_program() {
        let rows = [
            AllowanceCase {
                case: "a request that has run nothing yet",
                taken: 0,
                spent: Duration::ZERO,
                runs: true,
            },
            AllowanceCase {
                case: "one run short of the runs it may make",
                taken: MAX_PROGRAMS_PER_REQUEST - 1,
                spent: Duration::ZERO,
                runs: true,
            },
            AllowanceCase {
                case: "every run it may make",
                taken: MAX_PROGRAMS_PER_REQUEST,
                spent: Duration::ZERO,
                runs: false,
            },
            AllowanceCase {
                case: "more runs asked for than it may make",
                taken: MAX_PROGRAMS_PER_REQUEST + 3,
                spent: Duration::ZERO,
                runs: false,
            },
            AllowanceCase {
                case: "part of the host time its programs may take",
                taken: 2,
                spent: MAX_HOST_TIME_PER_REQUEST / 2,
                runs: true,
            },
            AllowanceCase {
                case: "a millisecond short of that host time",
                taken: 0,
                spent: MAX_HOST_TIME_PER_REQUEST - Duration::from_millis(1),
                runs: true,
            },
            AllowanceCase {
                case: "exactly that host time, with every run still left",
                taken: 0,
                spent: MAX_HOST_TIME_PER_REQUEST,
                runs: false,
            },
            AllowanceCase {
                case: "more of that host time than there was, with runs left",
                taken: 1,
                spent: MAX_HOST_TIME_PER_REQUEST * 2,
                runs: false,
            },
            AllowanceCase {
                case: "both factors spent",
                taken: MAX_PROGRAMS_PER_REQUEST,
                spent: MAX_HOST_TIME_PER_REQUEST,
                runs: false,
            },
        ];

        for row in &rows {
            let allowance = ProgramAllowance::for_one_request();
            for _ in 0..row.taken {
                let _ = allowance.taken();
            }
            allowance.spent(row.spent);
            // A program is only set up for a request whose allowance is not spent, so the read
            // and the take have to agree about a request that has spent it.
            assert_eq!(
                allowance.spent_out(),
                !row.runs,
                "case {:?}: expected the allowance to read as spent={}, got {allowance:?}",
                row.case,
                !row.runs
            );
            assert_eq!(
                allowance.taken(),
                row.runs,
                "case {:?}: expected a further program to be run={}, got {allowance:?}",
                row.case,
                row.runs
            );
        }
    }

    /// One row of the span table: a KIND of run this module performs, and the spans it holds
    /// that kind to.
    #[derive(Debug)]
    struct SpanCase {
        case: &'static str,
        spans: RunSpans,
    }

    /// RULE: a bound on how much of THIS HOST's own time one run of a guest's program may take
    /// covers every span the engine spends on that run — the interpreter it builds before a line
    /// of the program is read and the program's own imports read in it, neither of which the
    /// engine charges to the run — beside the whole span the program itself is given; and the
    /// waits around it, for the thread the run happens on and for one of this process's places,
    /// are no shorter than that ceiling. A bound under that sum is spent by this emulator's own
    /// setting-up, so the same program answers on an idle host and is reported as one that
    /// produced nothing on a loaded one.
    ///
    /// The rows span the kinds of run this module states spans for, which is what the rule
    /// generalises over: a program a command delivered, and a program run to answer one inbound
    /// request. The spans the engine itself spends are read from the engine's own published
    /// constants rather than from this module's composition of them.
    #[test]
    fn every_host_bound_covers_the_engine_spans_of_one_run() {
        let rows = [
            SpanCase {
                case: "a program a command delivered",
                spans: DELIVERED_PROGRAM,
            },
            SpanCase {
                case: "a program run to answer one inbound request",
                spans: SERVED_ANSWER,
            },
        ];

        for row in &rows {
            let engine_spans = ENVIRONMENT_BUILD_SPAN
                .saturating_add(INIT_PHASE_LIMIT)
                .saturating_add(row.spans.ceiling);
            assert!(
                row.spans.host_ceiling >= engine_spans,
                "case {:?}: expected a host ceiling of at least {engine_spans:?} — the \
                 interpreter the engine builds ({ENVIRONMENT_BUILD_SPAN:?}), the program's own \
                 imports ({INIT_PHASE_LIMIT:?}) and the span the program is given ({:?}) — got \
                 {:?}",
                row.case,
                row.spans.ceiling,
                row.spans.host_ceiling
            );
            assert!(
                row.spans.host_wait > row.spans.host_ceiling,
                "case {:?}: expected the wait for the run's thread to outlast the host ceiling \
                 {:?}, so the engine's own stop lands before the caller gives up, got {:?}",
                row.case,
                row.spans.host_ceiling,
                row.spans.host_wait
            );
            assert!(
                row.spans.place_wait >= row.spans.host_ceiling,
                "case {:?}: expected the wait for one of this process's places to be at least \
                 the host time one run may take ({:?}), so a caller waits for the run ahead of \
                 it to end rather than being refused while a place is about to come free, got \
                 {:?}",
                row.case,
                row.spans.host_ceiling,
                row.spans.place_wait
            );
        }
    }

    /// RULE: a program this emulator runs nothing of reports the bound it met on standard error
    /// beside a non-zero status, and reports NOTHING of a program's own — no output, and nothing
    /// left on the machine's storage.
    #[test]
    fn a_program_the_allowance_has_no_room_for_reports_the_bound_and_nothing_else() {
        for name in INTERPRETERS {
            let reported = no_allowance_left(name);
            assert_eq!(
                reported.streams.status, RAISED,
                "case {name:?}: expected a non-zero status for a program that was not run, got \
                 {reported:?}"
            );
            assert!(
                reported.streams.output.is_empty(),
                "case {name:?}: expected no output for a program that was not run, got {reported:?}"
            );
            let errors = reported.streams.errors.join("\n");
            for carried in [
                name,
                "programs one request may run",
                &MAX_PROGRAMS_PER_REQUEST.to_string(),
                "the host time they may take between them",
            ] {
                assert!(
                    errors.contains(carried),
                    "case {name:?}: expected standard error to carry {carried:?}, got {errors:?}"
                );
            }
            assert!(
                reported.left.written.is_empty() && reported.left.removed.is_empty(),
                "case {name:?}: expected nothing left on the machine by a program that was not \
                 run, got {:?}",
                reported.left
            );
        }
    }
}
