// SPDX-License-Identifier: CC0-1.0

//! The JAVASCRIPT engine one invocation runs in, and everything that bounds and contains
//! it.
//!
//! A `nodejs*` function's answer is whatever its handler returned, so the handler is RUN:
//! the deployment package's own modules are compiled and executed by the engine this module
//! builds, in this process, and the value the handler produced is serialized by that same
//! engine. Nothing about a run is synthesised — a payload, a log line, an error type or a
//! duration here is the one the guest produced.
//!
//! The engine is built ONCE per execution environment ([`Standing`]) and serves invocation
//! after invocation in it, which is what the pool that keeps those environments standing is
//! for ([`super::warm_pool`]): what an invocation brings is its own event, log, bounds and SDK
//! seam ([`Session`]), and what it inherits is everything the environment holds — the modules
//! already loaded, what a handler left in module scope, and the work its event loop still has
//! to run.
//!
//! # Containment
//!
//! The guest reaches exactly what this module installs, and nothing else:
//!
//! * the engine is QuickJS through `rquickjs` with the `dyn-load` feature left OUT of the
//!   build (see this crate's `Cargo.toml`), so there is no native-library loader in the
//!   binary, and the engine itself exposes no filesystem, process, socket, environment or
//!   host-clock-setting API of its own: an unaugmented context can reach the host through
//!   nothing at all;
//! * the host functions [`install_host`] installs are the whole host surface of a run —
//!   the invocation log, a package entry's source and the package's entry list, a core
//!   module's source, the pure computations `crypto` and `zlib` are served by (a digest, a
//!   keyed digest, the two key derivations, a symmetric transform, random bytes, the two
//!   directions of a deflate stream and a checksum), the ONE reading of a host name the
//!   execution environment's own resolver answers ([`super::guest_resolver`], which asks
//!   nothing of any network and answers out of this emulator's own zones), the ONE AWS SDK
//!   call and the ONE request a handler sends itself — and the runtime source takes every one
//!   of them off the global object as soon as it holds them
//!   ([`runtime`]). What stays reachable from guest code is the runtime's own frozen
//!   protocol object, through which a handler can at most decide its own answer — which
//!   returning a value already does — because every bound is held here, in host code;
//! * module resolution is this emulator's ([`RuntimeResolver`], [`RuntimeLoader`]), which
//!   answers with a file of THIS package or one of the core modules
//!   ([`core_modules::CORE_MODULES`]) and with nothing else, so neither `require` nor
//!   `import` resolves a path of the host;
//! * the environment the guest reads is the invocation's own variables, held in memory. No
//!   host environment variable, host credential or other function's state is reachable
//!   from guest code.
//!
//! # Bounds
//!
//! Every bound lives in host code the guest cannot switch off:
//!
//! * the DEADLINE and the STEP ceiling are checked by [`Bounds::step`], called from the
//!   engine's own interrupt handler, which is installed before any guest code is compiled
//!   and which no guest call can read, replace or clear. The stop is LATCHED: once a bound
//!   is breached the run's answer is that stop, whatever the guest goes on to return or
//!   catch. Every deadline of a run is read against the CLOCK the host hands the run
//!   ([`run_against`]), which is this host's own for every invocation this emulator serves —
//!   so a run can be judged against a clock whose span the host's own speed cannot spend,
//!   which is what lets a run asked about one of the bounds below be answered by THAT bound
//!   rather than by its deadline on a host slow enough to spend it.
//! * MEMORY is the engine's own allocation ceiling, set from the function's `MemorySize`
//!   before anything is evaluated: an allocation past it fails inside the engine rather
//!   than being noticed afterwards, so a run cannot grow this process past the ceiling at
//!   all.
//! * The LOG and the RESPONSE are each capped, so a small request cannot make an unbounded
//!   answer.
//! * BLOCKING is not the guest's to do: the engine has no sleep, and the timer queue a
//!   handler schedules work on is driven by the HOST ([`drive`]), which never waits past
//!   what the run has left.
//! * A long stretch of engine-internal work emits no interrupt check, so the deadline
//!   cannot always land inside one. That is what the caller's own host watch and
//!   abandoned-run accounting ([`super::run_invocation`]) exist for: the CALLER is always
//!   answered inside its ceiling, and a run still going after its budget was spent is
//!   given up on.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rquickjs::function::Func;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::promise::PromiseHookType;
use rquickjs::{CatchResultExt, Context, Ctx, Function, Module, Object, Runtime, Value};
use ::service_common::posix_shell_session::EnvironmentPrograms;

use super::aws_api::{Answer, AwsAccess, CallerIdentity, Refusal, MAX_CALLS_PER_RUN};
use super::outcome::{captured, Capture};
use super::package::PackageModule;
use super::run_memory::Held;
use super::run_processor::{Processor, SAMPLE_EVENTS as PROCESSOR_SAMPLE_EVENTS};

// What one run may spend and what it came to are the same for every engine, so they are
// the shared ones ([`super::outcome`]) rather than this engine's own.
pub use super::outcome::{Budget, Completion, Finished, Stop, StreamFailure};

// So is the clock a run's time-based bounds are read against ([`super::run_clock`]): WHICH
// clock a run is judged by is a property of the run ([`run_against`]) rather than a call to
// the host buried inside each check.
pub use super::run_clock::Clock;

/// The core modules this emulator supplies to a run.
mod core_modules;

/// The digests and random bytes the `crypto` core module is served by.
mod digest;

/// The deflate streams the `zlib` core module is served by.
mod compress;

/// The WHATWG globals a managed runtime defines beside the language's own, from the source
/// this emulator keeps once for every service that runs Node.js code.
mod web_globals;

/// The WebAssembly engine the `WebAssembly` global stands on.
mod wasm;

/// The `WebAssembly` namespace a managed runtime defines, over that engine.
mod wasm_global;

/// The symmetric ciphers that same core module is served by.
mod cipher;

/// The asymmetric key pairs and signatures that same core module is served by.
mod asymmetric;

/// `Intl` and the local time zone a run reads its clock in.
mod intl;

/// The locale data that `Intl` formats with.
mod locale_data;

/// The `Temporal` global the release lines that define it carry.
mod temporal;

/// What a managed runtime reports about the components its own Node build is made of.
mod release_components;

/// The runtime source a handler runs under.
mod runtime;

/// The async context a run propagates through its asynchronous work.
mod async_context;

use core_modules::core_module_source;

/// The C stack one run's engine may use.
///
/// Well under the stack the run's thread is given ([`super::RUN_STACK_BYTES`]), so deep
/// guest recursion ends that run with the engine's own stack-overflow error rather than
/// touching the thread's guard page.
const ENGINE_STACK_BYTES: usize = 2 * 1024 * 1024;

/// How many times the engine may ask whether this run should stop before it is stopped
/// anyway.
///
/// The engine asks this question periodically as it executes guest code, so this is a
/// ceiling on the WORK one run may do at all, standing BEHIND the deadline: it is set high
/// enough that a handler doing real work reaches its configured `Timeout` first, and is
/// there for a run the deadline cannot end on its own.
const MAX_ENGINE_CHECKS: u64 = 1_000_000_000;

/// How close to the engine's allocation limit the host reads as having reached it
/// ([`memory_exhausted`]): the engine refuses the allocation that would cross the limit, so
/// a run sitting this near it has no room left to run in.
const MEMORY_CEILING_SLACK_BYTES: i64 = 1024 * 1024;

/// The longest the host waits in one go for a timer to come due, so that the deadline is
/// re-read while a run is waiting rather than only when it next wakes.
const TIMER_WAIT_SLICE: Duration = Duration::from_millis(250);

/// What an unsettled invocation is waiting for when only an empty event loop can answer it
/// — the non-async handler's case ([`runtime`]).
const WAITING_FOR_LOOP: &str = "loop";

/// The engine's own error type for an allocation it could not make, which is how a run
/// that reached the memory ceiling surfaces: the ceiling is enforced inside the engine, so
/// the guest sees an exception rather than the host seeing a sample.
const ENGINE_OUT_OF_MEMORY: &str = "out of memory";

/// The error type the engine itself raises under, as against one of the language's own.
const ENGINE_INTERNAL_ERROR: &str = "InternalError";

/// The variable a node process reads its own runtime options out of, which a function may set
/// ([`crate::state::environment_rules`] reserves it under no name).
const NODE_OPTIONS_VARIABLE: &str = "NODE_OPTIONS";

/// The status a process ENDED BY THE ABORT SIGNAL carries, as the host states a signal rather
/// than an exit code ([`super::SIGNAL_STATUS_BASE`]) with the number POSIX gives an abort.
///
/// It is what a run whose own engine could not grow its heap any further comes to: V8 aborts the
/// process rather than being killed from outside, so the platform states the end of a runtime
/// that is gone rather than the out-of-memory kill the sandbox performs
/// ([`Bounds::engine_ceiling_stop`]).
const ABORT_EXIT_STATUS: i64 = super::SIGNAL_STATUS_BASE + 6;

/// The option a node process is told the size of V8's OLD GENERATION with, in megabytes — the
/// part of the heap a long-lived object lives in, and so the bound on how much a program can
/// hold at once.
///
/// Node accepts it written either way round (`--max-old-space-size`, `--max_old_space_size`),
/// so both spellings are read.
const OLD_SPACE_OPTIONS: &[&str] = &["--max-old-space-size", "--max_old_space_size"];

/// How much memory the ENGINE of one run may allocate: what the function's `MemorySize` allows
/// ([`crate::state::execution::run_heap_bytes`], which is `request.heap_bytes`), further bounded
/// by the old-generation size the invocation's own `NODE_OPTIONS` states.
///
/// Both are real ceilings and the smaller is in force: the sandbox cannot hand a run more memory
/// than the function is configured for, and a run told to size its heap below that holds itself
/// to the smaller figure. This is the figure the engine refuses an allocation against and the
/// figure the run REPORTS as its heap limit ([`runtime_input`]), so what a program reads of its
/// own heap and what it is really stopped at are one number.
fn engine_heap_bytes(request: &Run<'_>) -> usize {
    match old_space_bytes(request.environment) {
        Some(stated) => request.heap_bytes.min(stated),
        None => request.heap_bytes,
    }
}

/// The old-generation size `environment`'s `NODE_OPTIONS` states, in bytes, or `None` when it
/// states none.
///
/// The LAST statement wins, which is how node reads a repeated option. A value that is not a
/// positive number of megabytes states no size: node refuses such an option rather than sizing
/// the heap by it ([`runtime`]'s reading of the same variable refuses the flag itself).
fn old_space_bytes(environment: &::std::collections::BTreeMap<String, String>) -> Option<usize> {
    let options = environment.get(NODE_OPTIONS_VARIABLE)?;
    let mut stated: Option<usize> = None;
    for word in options.split_whitespace() {
        let Some((flag, value)) = word.split_once('=') else {
            continue;
        };
        if !OLD_SPACE_OPTIONS.contains(&flag) {
            continue;
        }
        if let Ok(megabytes) = value.parse::<u64>() {
            if megabytes > 0 {
                stated = usize::try_from(megabytes.saturating_mul(super::BYTES_PER_MB)).ok();
            }
        }
    }
    stated
}

/// What the runtime reports for a raised value that is NO ERROR AT ALL: the `typeof` word for
/// it, and the value as text ([`runtime`]'s `raised`). The pair below is the NULL VALUE, which
/// is what the engine raises for an allocation it could not even build its own error for.
const RAISED_OBJECT: &str = "object";
const RAISED_NULL: &str = "null";

/// The unit the RUNTIME's own entry source is compiled as, which is the name every stack
/// frame taken inside it carries.
///
/// A managed node runtime's entry point is a module of its own runtime directory, and that
/// is the module which requires the handler's: it is already the outermost entry of every
/// require stack the runtime reports ([`runtime`]'s `RUNTIME_ENTRY`), and an ES module's
/// frames name it by its file URL, the same form a package module of that kind is named by
/// ([`super::node::RuntimeLoader`]).
const RUNTIME_ENTRY_UNIT: &str = "file:///var/runtime/index.mjs";

/// The unit the source completing the runtime's INTERNAL surface is compiled as
/// ([`intl`]): the language facilities a managed runtime answers from its own internals
/// rather than from any file of the deployment package, which node names under its internal
/// module namespace.
const RUNTIME_INTL_UNIT: &str = "node:internal/intl";

/// The unit the source completing the runtime's own GLOBAL surface is compiled as
/// ([`web_globals`]): the WHATWG globals a managed runtime defines beside the language's own,
/// which node likewise holds under its internal module namespace rather than in any file of the
/// deployment package.
const RUNTIME_WEB_UNIT: &str = "node:internal/webglobals";

/// The unit the source of the `WebAssembly` namespace is compiled as ([`wasm_global`]), held
/// under the same internal module namespace for the same reason.
const RUNTIME_WASM_UNIT: &str = "node:internal/wasm";

/// The unit the source of the `Temporal` global is compiled as ([`temporal`]), held under the
/// same internal module namespace for the same reason.
const RUNTIME_TEMPORAL_UNIT: &str = "node:internal/temporal";

/// The unit the source of the ASYNC CONTEXT manager is compiled as ([`async_context`]),
/// held under that same internal namespace: the store a call is made under is a facility of
/// the runtime's own internals, and a frame taken inside it names one.
const RUNTIME_ASYNC_CONTEXT_UNIT: &str = "node:internal/async_context";

/// One invocation to run: the package, the handler, and everything the runtime reports to
/// it.
#[derive(Debug)]
pub struct Run<'a> {
    /// The deployment package's modules.
    pub modules: &'a [PackageModule],
    /// The `Handler` configured for the function (`module.export`).
    pub handler: &'a str,
    /// The `Runtime` configured for the function, which names the Node release line the
    /// run reports as its own.
    pub runtime: &'a str,
    /// The `Architectures` entry the function is configured for, which the run reports as
    /// its own `process.arch`.
    pub architecture: &'a str,
    /// The environment the invocation runs with: the function's own variables plus the
    /// ones the runtime sets.
    pub environment: &'a BTreeMap<String, String>,
    /// The event payload, as the caller sent it.
    pub event: Option<&'a str>,
    /// The invocation's request id.
    pub request_id: &'a str,
    /// The ARN the invocation addressed, as `context.invokedFunctionArn`.
    pub invoked_function_arn: &'a str,
    /// The `ClientContext` the caller passed, already decoded to its JSON text.
    pub client_context: Option<&'a str>,
    /// The `TenantId` the caller passed.
    pub tenant_id: Option<&'a str>,
    /// The Amazon Cognito identity the invocation was made BY
    /// ([`super::super::caller_cognito_identity`]), and `None` for one made by a credential no
    /// identity pool vended — whose handler reads no identity off its context.
    pub cognito_identity: Option<&'a crate::state::InvocationIdentity>,
    /// What this run may spend.
    pub budget: Budget,
    /// The engine's allocation ceiling: the function's `MemorySize`, in bytes.
    pub heap_bytes: usize,
    /// How the handler reaches the rest of this emulator through the AWS SDK this runtime
    /// supplies it ([`super::aws_api`]), or `None` where there is no seam to dispatch a
    /// call on.
    pub aws: Option<&'a AwsAccess>,
    /// Where each write of a RESPONSE-STREAMING handler is handed over AS IT HAPPENS
    /// ([`crate::state::live_answer`]), and `None` for a run whose answer is read whole once it
    /// has ended.
    pub live: Option<&'a Arc<dyn crate::state::live_answer::WrittenLive>>,
    /// What the OTHER programs of this run's execution environment have left in its `/tmp`
    /// ([`super::environment_ephemeral`]): the program the runtime was started through
    /// ([`super::exec_wrapper`]) and each external extension the function's layers ship
    /// ([`super::external_extensions`]). That directory belongs to the environment, so those
    /// files are in the tree this run's filesystem module reads.
    pub ephemeral_entries: &'a ::std::collections::BTreeMap<String, String>,
}

/// Run `request`'s handler to completion.
///
/// Called on a thread of its own with no state guard of this service held, because the
/// engine is synchronous and CPU-bound.
#[must_use]
pub fn run(request: &Run<'_>) -> Finished {
    run_against(request, &Clock::host())
}

/// [`run`], against the CLOCK this run's time-based bounds are read from.
///
/// Which bound stops a run is the host's own reading, so which clock the host reads is a
/// property of the run: every invocation this emulator serves is bounded against this host's
/// own clock ([`Clock::host`], which is what [`run`] passes), and a run driven to establish
/// that ONE named bound is what stops it is bounded against a clock whose span this host's
/// speed cannot spend ([`super::run_clock`]) — so a run asked about its memory ceiling, its
/// step budget or its response cap is not answered by its deadline instead because the host
/// was slow.
#[must_use]
pub fn run_against(request: &Run<'_>, clock: &Clock) -> Finished {
    // The run's own DURATION is this host's own elapsed time whatever clock bounds the run:
    // what it reports is how long the caller waited, which is not a bound.
    let started = Instant::now();
    let mut finished = match Standing::stand_up(request, clock) {
        Ok(standing) => {
            let finished = standing.serve(request, clock);
            standing.discard();
            finished
        }
        Err(finished) => *finished,
    };
    // The environment was built for this one invocation and torn down after it, so what the
    // caller waited for is both.
    finished.elapsed = started.elapsed();
    finished
}

/// What one invocation writes its log into and what it spends, which [`Session`] binds onto
/// the environment serving it.
type Spending = (Arc<Mutex<Capture>>, Arc<Bounds>);

/// An execution ENVIRONMENT of one function version: the engine standing with this emulator's
/// own runtime on it, ready to serve an invocation.
///
/// Building one is what no invocation served in it has to pay for again — "after a Lambda
/// function is invoked, Lambda maintains the execution environment for some time in
/// anticipation of another invocation", and an invocation an initialized environment serves
/// "skips the initialization phase" — so one environment serves invocation after invocation
/// ([`super::warm_pool`]). That reuse is also what makes the state a handler leaves behind be
/// there for the next invocation: the modules it loaded, the globals it set, and the TIMERS it
/// scheduled and did not wait for, which the event loop of this environment still holds and
/// which the next invocation served here therefore runs.
///
/// It is NOT `Send`: the engine and every object in it belong to the thread they were built
/// on, so an environment is reached by handing an invocation to that thread.
pub(super) struct Standing {
    /// The engine itself, carrying the memory ceiling, the stack bound, the module loader and
    /// the rejection tracker of this environment.
    engine: Runtime,
    /// The context this emulator's runtime stands in, and the handler's own modules are loaded
    /// and cached in.
    context: Context,
    /// What the invocation being served brings ([`Session`]).
    session: Arc<Session>,
    /// The log and the bounds the BUILD was spent against, until the invocation it was built
    /// for has been served.
    ///
    /// That invocation keeps them: the module-level code of its own deployment package runs in
    /// its initialization, so what that code wrote belongs in its log and what it allocated is
    /// measured from the baseline the host took before it. Every later invocation brings its
    /// own, because nothing of the environment it is served in is its doing.
    initializing: ::std::cell::RefCell<Option<Spending>>,
}

impl ::std::fmt::Debug for Standing {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.debug_struct("Standing").finish_non_exhaustive()
    }
}

impl Standing {
    /// Build the environment for `request`, the first invocation it will serve: the engine,
    /// every bound on it, the host surface and this emulator's own runtime source.
    ///
    /// Nothing of the function's own code is read here — the handler's module is loaded by the
    /// INIT phase of the invocation served in it ([`Self::serve`]) — so this span is this
    /// process's own work and is bounded as such ([`Bounds::begin_provisioning`]).
    ///
    /// `Err` carries what an invocation whose environment could not be stood up is answered
    /// with; no environment is kept in that case.
    pub(super) fn stand_up(request: &Run<'_>, clock: &Clock) -> Result<Self, Box<Finished>> {
        let capture = Arc::new(Mutex::new(Capture::new(request.budget.log_bytes)));
        let bounds = Arc::new(Bounds::new(
            &request.budget,
            clock.clone(),
            u64::try_from(engine_heap_bytes(request)).unwrap_or(u64::MAX),
        ));
        let session = Arc::new(Session::default());
        session.bind(&capture, &bounds, request);
        // From here until the engine stands with this emulator's own runtime on it, what is in
        // flight is this process's work and none of the function's, so it is bounded by the span
        // that work is allowed rather than by either of the run's own spans.
        bounds.begin_provisioning();
        let failed = |why: String| {
            Box::new(finished_run(
                Completion::Internal(why),
                &bounds,
                &capture,
                Duration::ZERO,
                true,
            ))
        };
        let engine = match Runtime::new() {
            Ok(engine) => engine,
            Err(error) => return Err(failed(format!("the engine did not start: {error}"))),
        };
        // Every bound is on the engine BEFORE a line of the package is compiled.
        engine.set_memory_limit(engine_heap_bytes(request));
        engine.set_max_stack_size(ENGINE_STACK_BYTES);
        // A promise REJECTED with nothing to handle it ends a node process, so the runtime is
        // told of every such rejection and of every one that is handled after the fact: the
        // engine reports both, and which of the two it is decides whether the invocation fails
        // ([`runtime`]'s `rejectionTracked`).
        engine.set_host_promise_rejection_tracker(Some(Box::new(
            |ctx: Ctx<'_>, promise: Value<'_>, reason: Value<'_>, handled: bool| {
                // Before the runtime has installed its protocol there is no invocation to fail,
                // so a rejection then is nothing to report.
                let _: Result<(), String> =
                    runtime_call(&ctx, "rejectionTracked", (promise, reason, handled));
            },
        )));
        // The only module resolution there is: this package's files and the core modules.
        engine.set_loader(RuntimeResolver, RuntimeLoader);
        // The promise events the runtime's ASYNC CONTEXT is kept by ([`async_context`]): a
        // promise is created under the context in flight and its reactions — the resumption
        // of an `await` among them — run under the context it carries, and neither event is
        // one any JavaScript of this runtime takes part in, so the engine reports both.
        //
        // Nothing is reported until a program has entered a store: the switch is off until
        // the storage turns it on ([`install_host`]'s tracking function), so a run that holds
        // no context pays no call per promise.
        let tracked = Arc::clone(&session);
        engine.set_promise_hook(Some(Box::new(
            move |ctx: Ctx<'_>, kind: PromiseHookType, promise: Value<'_>, parent: Value<'_>| {
                if !tracked.tracks_async_context() {
                    return;
                }
                let event = match kind {
                    PromiseHookType::Init => "init",
                    PromiseHookType::Before => "before",
                    PromiseHookType::After => "after",
                    // Settling a promise is what QUEUES the work that continues it, which is
                    // where the context that work runs under is handed over
                    // ([`async_context`]).
                    PromiseHookType::Resolve => "resolve",
                };
                let _: Result<(), String> =
                    runtime_call(&ctx, "promiseEvent", (event, promise, parent));
            },
        )));
        let context = match Context::full(&engine) {
            Ok(context) => context,
            Err(error) => return Err(failed(format!("the engine did not start: {error}"))),
        };
        let sources: Arc<BTreeMap<String, String>> = Arc::new(
            request
                .modules
                .iter()
                .map(|module| (module.path.clone(), module.source.clone()))
                .collect(),
        );
        let prepared = context.with(|ctx| -> Result<(), String> {
            install_host(&ctx, &session, &sources)?;
            // The async-context manager is evaluated BEFORE the runtime, because the runtime
            // takes it off the global object as it stands up and publishes it on its own
            // protocol object ([`async_context`]).
            evaluate_runtime_unit(
                &ctx,
                RUNTIME_ASYNC_CONTEXT_UNIT,
                async_context::ASYNC_CONTEXT_SOURCE,
            )?;
            evaluate_runtime_unit(&ctx, RUNTIME_ENTRY_UNIT, runtime::RUNTIME_SOURCE)?;
            // `Intl` and the local-zone reading of `Date`, which stand on the zone database the
            // host looks a zone's offset up in ([`intl`]).
            evaluate_runtime_unit(&ctx, RUNTIME_INTL_UNIT, &intl::intl_source())?;
            // The WHATWG globals the runtime defines beside the language's own
            // ([`web_globals`]), installed before a line of the package is loaded — which is
            // where a managed runtime has them, so a module BODY that reads one reads it.
            evaluate_runtime_unit(&ctx, RUNTIME_WEB_UNIT, web_globals::WEB_GLOBALS_SOURCE)?;
            // The `WebAssembly` namespace ([`wasm_global`]), over the engine installed above:
            // a managed runtime holds that name on the global object too, so a module BODY
            // that compiles a WebAssembly module compiles it.
            evaluate_runtime_unit(&ctx, RUNTIME_WASM_UNIT, wasm_global::WASM_GLOBAL_SOURCE)?;
            // `Temporal`, for the release lines whose own Node build defines it as a global
            // ([`temporal`]): a line that defines it has the name on the global object before
            // a line of the package is loaded, and a line that does not has no such name at
            // all.
            if temporal::carried_by(&node_major(request.runtime)) {
                evaluate_runtime_unit(
                    &ctx,
                    RUNTIME_TEMPORAL_UNIT,
                    temporal::TEMPORAL_SOURCE,
                )?;
            }
            Ok(())
        });
        if let Err(error) = prepared {
            return Err(failed(error));
        }
        Ok(Self {
            engine,
            context,
            session,
            initializing: ::std::cell::RefCell::new(Some((capture, bounds))),
        })
    }

    /// Serve ONE invocation in this environment: bind what the invocation brings, let the
    /// runtime load the handler and call it, and drive the event loop until it answers.
    ///
    /// The invocation that BUILT the environment is spent against the log and the bounds the
    /// build was ([`Self::stand_up`]); every later one brings its own and reports no
    /// initialization, because it paid none.
    pub(super) fn serve(&self, request: &Run<'_>, clock: &Clock) -> Finished {
        let started = Instant::now();
        let initializing = self.initializing.borrow_mut().take();
        let initialized = initializing.is_some();
        let (capture, bounds) = initializing.unwrap_or_else(|| {
            (
                Arc::new(Mutex::new(Capture::new(request.budget.log_bytes))),
                Arc::new(Bounds::new(
                    &request.budget,
                    clock.clone(),
                    u64::try_from(engine_heap_bytes(request)).unwrap_or(u64::MAX),
                )),
            )
        });
        let input = match runtime_input(request) {
            Ok(input) => input,
            Err(error) => {
                return finished_run(
                    Completion::Internal(error),
                    &bounds,
                    &capture,
                    started.elapsed(),
                    initialized,
                )
            }
        };
        self.session.bind(&capture, &bounds, request);
        // The DEADLINE and the STEP ceiling are checked by the engine's own interrupt handler,
        // which is installed per invocation: the bounds it spends are the ones of the run in
        // flight, and no guest call can read, replace or clear it.
        let interrupt = Arc::clone(&bounds);
        self.engine
            .set_interrupt_handler(Some(Box::new(move || interrupt.step().is_some())));
        let prepared = self.context.with(|ctx| -> Result<(), String> {
            // The runtime is installed; from here it loads the handler's module, which is the
            // INIT phase. The engine is standing and nothing of the RUN's own code has been
            // read yet, so this is where the memory the run itself takes is measured from, and
            // where the span its initialization is allowed starts running. The host takes
            // both, never the guest.
            bounds.measure_memory_from_here();
            bounds.begin_initialization();
            // The runtime itself says when that phase is over, by the
            // one host call that begins the invoke phase ([`install_host`]'s
            // `__hostBeginInvocation`) — so the bounds measure the handler and not the
            // environment it runs in.
            runtime_call::<_, ()>(&ctx, "start", (input,))
        });
        let completion = match prepared {
            Ok(()) => drive(&self.engine, &self.context, &bounds),
            Err(error) => Completion::Internal(error),
        };
        // One last reading of what the run holds, taken before anything of the engine is torn
        // down: it is the handler's own work that is being measured, and the stretch of it
        // after the last reading the driver took is this run's too.
        bounds.sample_memory();
        // The run is over, and nothing the engine does between two invocations is the guest's
        // work: the interrupt handler that stopped it is taken off, so no stop lands outside a
        // run of the handler.
        self.engine.set_interrupt_handler(None);
        // A bound the engine enforced by raising inside the guest leaves that exception
        // pending in the context; it is taken here, so nothing of the stopped run is left held
        // in an environment that may go on to serve another invocation.
        self.context.with(|ctx| drop(ctx.catch()));
        // The invocation is over, so the environment stops holding the seam it reached this
        // emulator through: an environment standing idle holds no caller's credential, and the
        // next invocation served in it brings its own.
        self.session.release();
        finished_run(completion, &bounds, &capture, started.elapsed(), initialized)
    }

    /// What the engine of this environment HOLDS, in bytes, which is what the pool keeps a
    /// standing environment against ([`super::warm_pool`]): the engine's own accounting of
    /// what is allocated in it, which is what a handler leaving state behind grows.
    pub(super) fn grown_bytes(&self) -> u64 {
        u64::try_from(self.engine.memory_usage().malloc_size).unwrap_or_default()
    }

    /// Tear the environment down: the engine and everything in it are dropped here, which
    /// gives that memory back.
    pub(super) fn discard(self) {
        drop(self);
    }
}

/// What one invocation brings to the environment serving it, which the host surface reads it
/// through: the log it writes, the bounds it is spent against, the seam it reaches this
/// emulator through and the count of calls it has made on that seam.
///
/// The host functions are installed ONCE per environment ([`install_host`]) and an environment
/// serves invocation after invocation, so what belongs to ONE invocation is held here rather
/// than captured in those closures: an environment with no invocation bound writes to no log,
/// spends no budget and holds no caller's credential.
#[derive(Debug, Default)]
struct Session {
    /// The log the invocation in flight writes, and the bounds it is spent against.
    spending: Mutex<Option<Spending>>,
    /// How that invocation reaches the rest of this emulator ([`super::aws_api`]), and `None`
    /// for an environment standing idle or an invocation given no seam at all.
    access: Mutex<Option<AwsAccess>>,
    /// Where each write of a RESPONSE-STREAMING handler is handed over AS IT HAPPENS
    /// ([`crate::state::live_answer`]), and `None` for an environment standing idle or an
    /// invocation whose answer is read whole once the run has ended.
    live: Mutex<Option<Arc<dyn crate::state::live_answer::WrittenLive>>>,
    /// How many calls the invocation in flight has made into this emulator, which is the bound
    /// on the RUN's calls ([`MAX_CALLS_PER_RUN`]): it is reset when an invocation is bound, so
    /// each invocation gets its own allowance however many the environment has served.
    calls: AtomicU64,
    /// How many CHILD PROCESSES that invocation has started, which is the bound on the RUN's
    /// children ([`super::guest_child_process::MAX_CHILDREN_PER_RUN`]): it is reset when an
    /// invocation is bound, so each invocation gets its own allowance however many the
    /// environment has served.
    children: AtomicU64,
    /// Whether the engine's promise events are being reported to the runtime's async-context
    /// manager ([`async_context`]).
    ///
    /// Off until a program enters a store, which is what turns it on: the manager asks for
    /// the events the first time an `AsyncLocalStorage` is entered, so a run that holds no
    /// context never pays a call per promise. It belongs to the ENVIRONMENT rather than to
    /// one invocation, because the module that entered the store is loaded once and serves
    /// every invocation after it.
    async_context: AtomicBool,
    /// What a CHILD PROCESS of this environment reports the MACHINE it runs on to be
    /// ([`super::guest_machine`]), written by the host when an invocation is bound.
    machine: Mutex<super::guest_machine::MachineFacts>,
    /// The STREAM SOCKETS the invocation in flight has opened ([`super::guest_socket`]): one
    /// connection per socket, each carried to the protocol handler of a plane this emulator
    /// opened or to this emulator's own endpoint. They belong to the ENVIRONMENT because the
    /// seam holds them, and every one is closed when the invocation that opened it ends
    /// ([`Self::release`]), so no connection outlives its run.
    sockets: super::guest_socket::Sockets,
    /// What the OTHER programs of this execution environment have left in its `/tmp`
    /// ([`super::environment_ephemeral`]): the program its runtime was started through and each
    /// external extension its layers ship. The directory belongs to the environment, so the
    /// filesystem module of the runtime is seeded with them ([`core_modules`]'s `fs`).
    ephemeral: Mutex<::std::collections::BTreeMap<String, String>>,
}

impl Session {
    /// Bind what one invocation brings, and give it its own call allowance.
    fn bind(&self, capture: &Arc<Mutex<Capture>>, bounds: &Arc<Bounds>, request: &Run<'_>) {
        *self
            .spending
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((Arc::clone(capture), Arc::clone(bounds)));
        *self.access.lock().unwrap_or_else(PoisonError::into_inner) = request.aws.cloned();
        *self.live.lock().unwrap_or_else(PoisonError::into_inner) = request.live.cloned();
        // What a CHILD PROCESS this invocation starts reports the MACHINE it runs on to be: this
        // invocation's own function and its own environment ([`super::guest_machine`]).
        *self.machine.lock().unwrap_or_else(PoisonError::into_inner) =
            super::guest_machine::MachineFacts::of(request.architecture, request.environment);
        // And what the environment's other programs have left in its `/tmp` by now, which the
        // runtime's own filesystem is seeded with ([`super::environment_ephemeral`]).
        *self.ephemeral.lock().unwrap_or_else(PoisonError::into_inner) =
            request.ephemeral_entries.clone();
        self.calls.store(0, Ordering::Relaxed);
        self.children.store(0, Ordering::Relaxed);
    }

    /// The programs the environment of this run provides, which a child it starts is resolved
    /// against: the utilities that report the MACHINE the sandbox runs on
    /// ([`super::guest_machine`]), which every execution environment of a managed runtime has.
    fn programs(&self) -> Arc<dyn EnvironmentPrograms> {
        Arc::from(
            self.machine
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .programs(),
        )
    }

    /// Release the seam the invocation just served reached this emulator through, and the
    /// handover its answer was delivered over; see [`Standing::serve`].
    ///
    /// The handover is released with it, so an environment standing idle holds no caller's
    /// connection: a client reading a live answer is told it has ended when the run that wrote
    /// it ended, and never at the next invocation this environment serves.
    fn release(&self) {
        *self.access.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self.live.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // ... and every connection that invocation opened, which gives it back its whole byte
        // and connection budget: nothing it opened stays open between invocations.
        self.sockets.release();
    }

    /// ONE call the invocation in flight made on a SOCKET of its own
    /// ([`super::guest_socket`]): the connections are this environment's, WHERE one may be
    /// opened is decided by the register of the planes this emulator has opened and by the VPC
    /// the function is attached to, and the plane's own handler runs on the async runtime the
    /// invocation's seam holds. An invocation with no seam reaches no plane and no VPC, which
    /// is what a run with no seam is.
    fn socket_call(&self, verb: &str, document: &str) -> String {
        let refused = |detail: &str| {
            ::serde_json::json!({
                // A run with no seam, or one whose budget is spent, has NO network to reach
                // anything over — which the guest reads as the network being down rather than
                // as an address nothing answers at ([`core_modules`]'s `net`).
                "error": { "kind": "unavailable", "errno": ::serde_json::Value::Null,
                    "message": detail }
            })
            .to_string()
        };
        let Some(bounds) = self.bounds() else {
            return refused("no invocation is running, so no connection was opened");
        };
        if bounds.stopped().is_some() {
            return refused("the run's budget is spent");
        }
        let Some(access) = self.access() else {
            return refused(
                "this invocation was given no seam to open a connection on, so none was opened",
            );
        };
        let dialing = access.dialing();
        let served = access.authoritative_dns();
        let inside = access.inside_vpc();
        let api = access.api_endpoint();
        let listening = access.machine_listeners();
        self.sockets.answered(
            super::guest_socket::Reachable {
                dialing: dialing.as_ref(),
                served: served.as_ref(),
                inside: inside.as_ref(),
                api: Some(&api),
                region: Some(access.region()),
                listening: listening.as_ref(),
            },
            &access.runtime(),
            verb,
            document,
            // Never past what the RUN has left: no call on a socket outlasts the invocation
            // that made it.
            bounds.remaining(),
        )
    }

    /// Where the invocation in flight hands each write of its answer over, for one delivered
    /// live.
    fn live(&self) -> Option<Arc<dyn crate::state::live_answer::WrittenLive>> {
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The log the invocation in flight writes.
    fn capture(&self) -> Option<Arc<Mutex<Capture>>> {
        self.spending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(capture, _)| Arc::clone(capture))
    }

    /// The bounds the invocation in flight is spent against.
    fn bounds(&self) -> Option<Arc<Bounds>> {
        self.spending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(_, bounds)| Arc::clone(bounds))
    }

    /// The seam that invocation reaches this emulator through.
    fn access(&self) -> Option<AwsAccess> {
        self.access
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Claim one of this invocation's calls into this emulator, reporting how many it had
    /// already made.
    fn claim_call(&self) -> u64 {
        self.calls.fetch_add(1, Ordering::Relaxed)
    }

    /// Claim one of this invocation's children, reporting how many it had already started.
    fn claim_child(&self) -> u64 {
        self.children.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether the engine's promise events are to be reported to the async-context manager
    /// ([`Self::async_context`]).
    fn tracks_async_context(&self) -> bool {
        self.async_context.load(Ordering::Relaxed)
    }

    /// Report the engine's promise events from here on, which is what the manager asks for
    /// the first time a store is entered.
    fn track_async_context(&self, tracking: bool) {
        self.async_context.store(tracking, Ordering::Relaxed);
    }
}

/// One finished run, from what it came to and what it spent.
fn finished_run(
    completion: Completion,
    bounds: &Arc<Bounds>,
    capture: &Arc<Mutex<Capture>>,
    elapsed: Duration,
    initialized: bool,
) -> Finished {
    // The stop LATCH wins over whatever the guest answered: a run whose budget was spent is a
    // stopped run even if the guest caught the exception the engine raised in it.
    let completion = match bounds.stopped() {
        Some(stop) => Completion::Stopped(stop),
        None => completion,
    };
    let written = captured(capture);
    let (log, log_records) = (written.text.clone(), written.invocation_records());
    let init_records = written.init_records();
    drop(written);
    Finished {
        completion,
        log,
        log_records,
        init_records,
        // Whether this run paid the INITIALIZATION phase: the invocation an environment was
        // BUILT for pays it, and every later invocation that environment serves pays none of
        // it ([`Standing::serve`]).
        initialized,
        init_duration: if initialized {
            bounds.init_duration()
        } else {
            None
        },
        log_stream: None,
        elapsed,
        // SnapStart applies to no runtime this engine serves ([`crate::state::snap_start`]),
        // so an environment of it restores nothing: it has no restore phase to report a span
        // for and none to fail.
        restore_duration: None,
        restore_failure: None,
        // This engine WAITS OUT every wait its run asks for — a timer is waited for on the
        // run's own thread until it comes due ([`drive`]) — so none of the run's execution
        // span is still to pass once it has answered.
        unwaited: Duration::ZERO,
        max_memory_bytes: Some(bounds.max_memory_bytes()),
    }
}

/// What draining the engine's job queue came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobDrain {
    /// Every queued job ran.
    Settled,
    /// A job ended on an exception nothing in the guest handled.
    Raised,
    /// A job ended because the ENGINE refused an allocation against the ceiling installed on
    /// it, which is the run's memory bound doing its job rather than a failure of the guest's.
    RefusedAllocation,
}

/// Whether the exception a job ended on is the ENGINE's own refusal of an allocation.
///
/// The engine's own error is the only signal there is for it, the same one a handler's
/// reported failure is read for ([`read_completion`]): the refusal unwinds the guest's
/// allocation before the host is next outside the engine, so the engine's accounting
/// ([`memory_exhausted`]) no longer shows the ceiling by the time the host could read it. A
/// guest can raise an error wearing these same words, which mislabels the failure of its OWN
/// run and nothing else — every bound here is the host's and none is read from what the guest
/// says. Where the engine had not even the memory left to BUILD that error it raises the NULL
/// VALUE instead, which is taken only where the host's own measurement of the run corroborates
/// it ([`Bounds::held_most_of_its_ceiling`]).
fn refused_allocation(ctx: &Ctx<'_>, error: &::rquickjs::JobError, bounds: &Arc<Bounds>) -> bool {
    let Ok(raised) = error.into_value(ctx) else {
        return false;
    };
    if raised.is_null() {
        return bounds.held_most_of_its_ceiling();
    }
    let Some(object) = raised.as_object() else {
        return false;
    };
    let member = |name: &str| -> String {
        object
            .get::<_, ::rquickjs::Value<'_>>(name)
            .ok()
            .as_ref()
            .and_then(::rquickjs::Value::as_string)
            .and_then(|text| text.to_string().ok())
            .unwrap_or_default()
    };
    member("name") == ENGINE_INTERNAL_ERROR && member("message").contains(ENGINE_OUT_OF_MEMORY)
}

/// Drive the invocation to its answer: the engine's own job queue first, then the timer
/// queue the handler scheduled work on, until the run settles or one of its bounds ends it.
///
/// This is where a run WAITS, and it never waits past what the run has left: the host holds
/// the clock, so a handler that schedules work far in the future cannot hold the caller
/// open with it.
fn drive(engine: &Runtime, context: &Context, bounds: &Arc<Bounds>) -> Completion {
    let mut reported_empty_loop = false;
    let mut reported_exhausted = false;
    loop {
        // The engine drains its own queue ([`::rquickjs::Ctx::drain_jobs`]), and the run's
        // bounds hold inside that drain: the interrupt handler is asked while a job runs, so
        // a promise chain with no end is stopped by the step budget. A drain that ends on an
        // error is a job that ended on an exception nothing in the guest handled — which is
        // either the ENGINE refusing an allocation against the ceiling installed on it
        // ([`refused_allocation`], the stop) or the guest's own failure, noted here and
        // reported below only once the invocation's own answer has been read.
        let drained = context.with(|ctx| match ctx.drain_jobs() {
            Ok(()) => JobDrain::Settled,
            Err(error) => match refused_allocation(&ctx, &error, bounds) {
                true => JobDrain::RefusedAllocation,
                false => JobDrain::Raised,
            },
        });
        if matches!(drained, JobDrain::RefusedAllocation) {
            return Completion::Stopped(bounds.breach(bounds.engine_ceiling_stop()));
        }
        let job_failed = matches!(drained, JobDrain::Raised);
        if let Some(stop) = bounds.stopped() {
            return Completion::Stopped(stop);
        }
        // Read from the engine OUTSIDE any context of it: the engine's own accounting is not
        // reachable while a context of it is entered.
        if let Some(stop) = memory_exhausted(engine, bounds) {
            // The host's own reading of the memory bound, which does not depend on what
            // the guest did with the engine's refusal of an allocation.
            return Completion::Stopped(bounds.breach(stop));
        }
        // A promise this run rejected with nothing to handle it ends the invocation the way
        // it ends a node process: reported before the handler's own answer is read, because
        // the process does not survive to deliver one.
        if let Err(error) =
            context.with(|ctx| runtime_call::<_, ()>(&ctx, "reportUnhandledRejection", ()))
        {
            return Completion::Internal(error);
        }
        let polled = context.with(|ctx| -> Result<Option<Completion>, String> {
            let answered: Option<String> = runtime_call(&ctx, "poll", ())?;
            Ok(answered.map(|text| read_completion(&text, bounds)))
        });
        match polled {
            Err(error) => return Completion::Internal(error),
            Ok(Some(completion)) => return completion,
            Ok(None) => {}
        }
        if job_failed {
            return Completion::Internal(
                "a job of the invocation ended on an exception the guest did not handle"
                    .to_string(),
            );
        }
        let pending = context.with(|ctx| -> Result<(Option<Duration>, String), String> {
            let delay: Option<f64> = runtime_call(&ctx, "nextTimerDelayMs", ())?;
            let waiting: String = runtime_call(&ctx, "waiting", ())?;
            Ok((delay.map(milliseconds), waiting))
        });
        let (delay, waiting) = match pending {
            Ok(pending) => pending,
            Err(error) => return Completion::Internal(error),
        };
        if let Some(delay) = delay {
            let remaining = bounds.remaining();
            if remaining.is_zero() {
                return Completion::Stopped(bounds.breach(bounds.deadline_stop()));
            }
            // The wait a timer of this run asked for: the handler's OWN time, so the host
            // counts what it waits out as the handler's rather than as its own speed
            // ([`Bounds::spent_against_the_timeout`]).
            let waiting = delay.min(remaining).min(TIMER_WAIT_SLICE);
            ::std::thread::sleep(waiting);
            bounds.waited(waiting);
            // A handler that has waited out the whole span its `Timeout` allows it is stopped
            // on that span here, where the run is waiting and the engine is asking nothing.
            if bounds.past_the_configured_timeout() {
                return Completion::Stopped(bounds.breach(bounds.deadline_stop()));
            }
            if let Err(error) = context.with(|ctx| runtime_call::<_, ()>(&ctx, "runDueTimers", ()))
            {
                return Completion::Internal(error);
            }
            continue;
        }
        // No job and no timer is left to run. For a non-async handler that is the moment
        // its answer is reported: "the runtime waits for the event loop to be empty" before
        // it answers with what the callback was given.
        if waiting == WAITING_FOR_LOOP && !reported_empty_loop {
            reported_empty_loop = true;
            if let Err(error) = context.with(|ctx| runtime_call::<_, ()>(&ctx, "eventLoopEmpty", ()))
            {
                return Completion::Internal(error);
            }
            continue;
        }
        // The handler's promise is still pending with nothing left that could settle it:
        // no further work of this run can happen. That is the point a node process has
        // nothing left to run and exits, so the invocation is reported as the runtime
        // having exited rather than held open until the function's timeout.
        if !reported_exhausted {
            reported_exhausted = true;
            if let Err(error) =
                context.with(|ctx| runtime_call::<_, ()>(&ctx, "eventLoopExhausted", ()))
            {
                return Completion::Internal(error);
            }
            continue;
        }
        return Completion::Internal(
            "the invocation did not answer and its runtime did not report an exit".to_string(),
        );
    }
}

/// A delay the runtime reported in milliseconds, as a duration. A value that is not a
/// finite non-negative number is no delay at all.
fn milliseconds(delay: f64) -> Duration {
    if !delay.is_finite() || delay <= 0.0 {
        return Duration::ZERO;
    }
    Duration::try_from_secs_f64(delay / 1_000.0).unwrap_or(Duration::ZERO)
}

/// WHICH memory bound the run has reached, and `None` while it has reached neither.
///
/// Two different ends, because they are two different failures. The SANDBOX kills a run that
/// holds more memory than the function was given, which is what the host's own reading of the
/// run reports ([`Bounds::past_run_ceiling`], against the function's `MemorySize`). The
/// RUNTIME aborts on a heap it cannot grow, which is what the engine's refusal of an allocation
/// against its own ceiling reports — and that ceiling is the narrower of the two whenever the
/// function's `NODE_OPTIONS` sized the old generation below its `MemorySize`
/// ([`engine_heap_bytes`]). So an engine refusal under a ceiling the function itself narrowed is
/// the runtime exhausting its own heap, and one under the sandbox's own figure is the kill.
///
/// The host's own half of the memory bound: it is read between the stretches of guest work
/// the host drives, so a run that holds the ceiling across them is stopped by the host
/// whatever the guest did with the engine's own refusal.
///
/// What the run HOLDS is sampled here as well ([`Bounds::sample_memory`]), because this is
/// where the host stands between two stretches of the run's own work: the figure the run is
/// reported to have used is that sampling's greatest reading.
fn memory_exhausted(engine: &Runtime, bounds: &Arc<Bounds>) -> Option<Stop> {
    bounds.sample_memory();
    if bounds.past_run_ceiling() {
        return Some(Stop::Memory);
    }
    let usage = engine.memory_usage();
    // What the ENGINE has accounted for itself, read where the engine itself reads it: the same
    // reading its own ceiling is judged against, so what the run is reported to have used and
    // what it is stopped at are readings of one quantity ([`Bounds::sample_engine_memory`]).
    bounds.sample_engine_memory(u64::try_from(usage.malloc_size).unwrap_or_default());
    let limit = usage.malloc_limit;
    if limit <= 0 {
        return None;
    }
    if usage.malloc_size.saturating_add(MEMORY_CEILING_SLACK_BYTES) < limit {
        return None;
    }
    Some(bounds.engine_ceiling_stop())
}

/// Install the whole host surface of a run: the invocation log, the sources module
/// resolution answers from, and the computations the `crypto` core module is served by.
///
/// These functions are ALL a run can call of this process. None of them opens a host path,
/// reads a host environment variable or reaches another function's state: the log is this
/// invocation's own capture, the sources are the bytes the store holds for this version's
/// package and this emulator's own core modules, and a digest or a draw of random bytes is
/// arithmetic over what it was handed.
fn install_host(
    ctx: &Ctx<'_>,
    session: &Arc<Session>,
    sources: &Arc<BTreeMap<String, String>>,
) -> Result<(), String> {
    let log = Arc::clone(session);
    let globals = ctx.globals();
    globals
        .set(
            "__hostLog",
            Func::from(move |text: String| {
                if let Some(capture) = log.capture() {
                    captured(&capture).write(&text);
                }
            }),
        )
        .map_err(|error| format!("the invocation log could not be installed: {error}"))?;
    // The same log, written a RECORD at a time: what the runtime's own logging interface
    // hands the platform is a whole record, so it is framed as one however many line breaks
    // its formatted message carries ([`super::outcome::Capture::write_record`]).
    let framed = Arc::clone(session);
    globals
        .set(
            "__hostRecord",
            Func::from(move |text: String| {
                if let Some(capture) = framed.capture() {
                    captured(&capture).write_record(&text);
                }
            }),
        )
        .map_err(|error| format!("the invocation log could not be installed: {error}"))?;
    // Where each write of a RESPONSE-STREAMING handler is handed over AS IT HAPPENS: the
    // answer of such a run is the bytes it writes, and "your function streams payload results
    // as they become available" (`InvokeMode`) means they become available to the caller when
    // the handler writes them rather than when the run ends. The run reports the write and
    // knows nothing of where it goes ([`crate::state::live_answer`]); an invocation no caller
    // is delivering live hands nothing over, and its answer is read whole when the run ends.
    let streaming = Arc::clone(session);
    globals
        .set(
            "__hostStreamWrite",
            Func::from(move |text: String| {
                if let Some(live) = streaming.live() {
                    live.wrote(&text);
                }
            }),
        )
        .map_err(|error| format!("the response stream could not be installed: {error}"))?;
    // The switch the async-context manager turns on the first time a program enters a store
    // ([`async_context`]): from then on the engine's promise events are reported to it, which
    // is what keeps a store across the suspension and resumption of asynchronous work. It is
    // the only thing a run can tell the host about its contexts — the contexts themselves are
    // the run's own values and never cross.
    let tracking = Arc::clone(session);
    globals
        .set(
            "__hostAsyncContext",
            Func::from(move |reporting: bool| tracking.track_async_context(reporting)),
        )
        .map_err(|error| format!("the async context could not be installed: {error}"))?;
    let held = Arc::clone(sources);
    globals
        .set(
            "__hostModuleSource",
            Func::from(move |path: String| {
                held.get(&path).cloned().or_else(|| {
                    // The modules the RUNTIME supplies rather than the package: the AWS SDK
                    // a managed node runtime ships, which is one package per service.
                    super::node_sdk_guest::runtime_module_source(&path)
                })
            }),
        )
        .map_err(|error| format!("the package could not be installed: {error}"))?;
    let listed = Arc::clone(sources);
    globals
        .set(
            "__hostModulePaths",
            Func::from(move || listed.keys().cloned().collect::<Vec<String>>()),
        )
        .map_err(|error| format!("the package's entries could not be installed: {error}"))?;
    globals
        .set(
            "__hostCoreSource",
            Func::from(|name: String| core_module_source(&name).map(str::to_string)),
        )
        .map_err(|error| format!("the core modules could not be installed: {error}"))?;
    // WHICH core modules this runtime supplies, which is the list `module.builtinModules`
    // reports ([`core_modules`]'s `module`): the names of the modules above and no others, so
    // a program reading that list is told exactly what it can import.
    globals
        .set(
            "__hostCoreNames",
            Func::from(|| {
                core_modules::CORE_MODULES
                    .iter()
                    .map(|(name, _)| (*name).to_string())
                    .collect::<Vec<String>>()
            }),
        )
        .map_err(|error| format!("the core modules could not be installed: {error}"))?;
    // The WebAssembly engine the `WebAssembly` global stands on ([`wasm`]): BUILT here, so
    // it is this execution environment's own — one engine per environment, holding the
    // modules this run compiled and the instances it stood up, and reachable from nowhere
    // else (there is no engine to be had any other way, and the handles the guest holds are
    // indices into this workshop's own lists, so guest code can name nothing another
    // environment made). Bytes and values cross as text, exactly as the digest and
    // compression computations above do, and the engine reaches nothing of the host.
    let workshop = wasm::for_one_environment();
    let validating = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmValidate",
            Func::from(move |hex: String| wasm::validate(&validating, &hex)),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    let compiling = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmCompile",
            Func::from(move |entry: String, hex: String| {
                wasm::compile(&compiling, &entry, &hex)
            }),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    let standing = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmInstantiate",
            Func::from(move |handle: f64| wasm::instantiate(&standing, handle_of(handle))),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    let calling = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmCall",
            Func::from(move |handle: f64, name: String, args: Vec<String>| {
                wasm::call(&calling, handle_of(handle), &name, args)
            }),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    let reading = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmGlobal",
            Func::from(move |handle: f64, name: String| {
                wasm::global(&reading, handle_of(handle), &name)
            }),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    let writing = Arc::clone(&workshop);
    globals
        .set(
            "__hostWasmSetGlobal",
            Func::from(move |handle: f64, name: String, written: String| {
                wasm::set_global(&writing, handle_of(handle), &name, &written)
            }),
        )
        .map_err(|error| format!("the WebAssembly engine could not be installed: {error}"))?;
    // How large the `/tmp` of this execution environment is: the function's own
    // `EphemeralStorage.Size` ("the size of the function's /tmp directory in MB"), which is
    // what the filesystem module writes into and reports ([`core_modules`]'s `fs`). The figure
    // is the HOST's: the run reads it and never sets it.
    let storage = Arc::clone(session);
    globals
        .set(
            "__hostEphemeralBytes",
            Func::from(move || {
                storage
                    .bounds()
                    .map_or(0.0, |bounds| bounds.ephemeral_bytes as f64)
            }),
        )
        .map_err(|error| format!("the ephemeral storage could not be installed: {error}"))?;
    // And what the OTHER programs of this execution environment left in that `/tmp`: the
    // program its runtime was started through and each external extension its layers ship
    // ([`super::environment_ephemeral`]). The directory belongs to the environment, so the
    // filesystem module seeds itself with them — as the JSON text of `{path: contents}`, which
    // is how every other table the host answers with travels.
    let left = Arc::clone(session);
    globals
        .set(
            "__hostEphemeralEntries",
            Func::from(move || {
                ::serde_json::to_string(
                    &*left.ephemeral.lock().unwrap_or_else(PoisonError::into_inner),
                )
                .unwrap_or_else(|_| "{}".to_string())
            }),
        )
        .map_err(|error| format!("the ephemeral storage could not be installed: {error}"))?;
    // How much memory this run is measured HOLDING, in bytes: the host's own reading of the
    // run, taken the way every other reading of it is ([`Bounds::sample_memory`]) and from
    // outside the guest. It is what a program reads as the memory its own process occupies —
    // the heap figures `process.memoryUsage` and `v8.getHeapStatistics` report
    // ([`runtime`]'s `installProcess`) — and it is a measurement rather than anything the
    // guest said, which is why it is answered by the host and not computed in the runtime.
    let holding = Arc::clone(session);
    globals
        .set(
            "__hostHeldBytes",
            Func::from(move || {
                holding.bounds().map_or(0.0, |bounds| {
                    bounds.sample_memory();
                    bounds.max_memory_bytes() as f64
                })
            }),
        )
        .map_err(|error| format!("the memory reading could not be installed: {error}"))?;
    // How much PROCESSOR time this run's own code has taken, in microseconds: the reading the
    // run's own thread publishes ([`Bounds::processor`]), which is what a program reads as the
    // CPU time its own process has spent (`process.cpuUsage`, `process.resourceUsage`). Like
    // the memory reading above it is a MEASUREMENT taken outside the guest, which is why the
    // host answers it rather than the runtime computing one.
    let working = Arc::clone(session);
    globals
        .set(
            "__hostProcessorMicros",
            Func::from(move || {
                working.bounds().map_or(0.0, |bounds| {
                    bounds.sample_processor();
                    bounds.processor_micros() as f64
                })
            }),
        )
        .map_err(|error| format!("the processor reading could not be installed: {error}"))?;
    // How a module of the package is COMPILED: as a compilation unit named by the module's
    // own path, so a stack frame of it names the file the caller wrote rather than the
    // engine's anonymous input. The source is the runtime's own wrapper around the module's
    // text ([`runtime`]); nothing of the host is read for it.
    globals
        .set("__hostCompileScript", Func::from(compile_script))
        .map_err(|error| format!("the compiler could not be installed: {error}"))?;
    // Where the INIT phase ends and the handler's own run begins. The runtime calls this
    // once it has loaded the handler's module and resolved its entry point — which is
    // everything the function's `Timeout` does not bound — and the deadline it answers is
    // the instant that `Timeout` is up at, which is what the handler is told it has left.
    // It is ONE-SHOT ([`Bounds::start`]), and the runtime takes it off the globals with the
    // rest of this surface before a line of the package is loaded.
    let phase = Arc::clone(session);
    globals
        .set(
            "__hostBeginInvocation",
            Func::from(move || {
                // Everything written up to here was written by the INITIALIZATION, which is
                // what makes the module-level output of the package precede the invocation's
                // own opening frame in the function's log ([`Capture::begin_invocation`]).
                if let Some(capture) = phase.capture() {
                    captured(&capture).begin_invocation();
                }
                // Milliseconds since the epoch as a NUMBER, which is how JavaScript states
                // an instant: the value is far inside the integers a double holds exactly.
                #[allow(clippy::cast_precision_loss)]
                {
                    phase.bounds().map_or(0.0, |bounds| bounds.start() as f64)
                }
            }),
        )
        .map_err(|error| format!("the invoke phase could not be installed: {error}"))?;
    // The three pure computations the `crypto` core module is served by. They reach no
    // host path, socket or environment: an algorithm name and hex bytes go in, hex bytes
    // come out ([`digest`]).
    globals
        .set(
            "__hostDigest",
            Func::from(|algorithm: String, data: String| digest::digest(&algorithm, &data)),
        )
        .map_err(|error| format!("the digests could not be installed: {error}"))?;
    globals
        .set(
            "__hostHmac",
            Func::from(|algorithm: String, key: String, data: String| {
                digest::hmac(&algorithm, &key, &data)
            }),
        )
        .map_err(|error| format!("the keyed digests could not be installed: {error}"))?;
    // The SYMMETRIC CIPHERS that same module is served by, the same way: an algorithm name
    // and hex bytes go in, hex bytes come out ([`cipher`]). The parts travel as ONE list
    // because a cipher call carries the key, the IV, the additional data, the message and
    // the tag together.
    globals
        .set(
            "__hostCipher",
            Func::from(|parts: Vec<String>, decrypting: bool| {
                let part = |at: usize| parts.get(at).map_or("", String::as_str);
                cipher::cipher(
                    part(0),
                    part(1),
                    part(2),
                    part(3),
                    part(4),
                    part(5),
                    decrypting,
                )
            }),
        )
        .map_err(|error| format!("the ciphers could not be installed: {error}"))?;
    globals
        .set(
            "__hostCiphers",
            Func::from(|| {
                cipher::CIPHERS
                    .iter()
                    .map(|named| (*named).to_string())
                    .collect::<Vec<String>>()
            }),
        )
        .map_err(|error| format!("the cipher names could not be installed: {error}"))?;
    // The ASYMMETRIC key pairs and the signatures that same module produces and checks with
    // them ([`asymmetric`]): a key crosses as the PEM text the node interface hands a caller,
    // and a message and a signature as hex. Drawing a pair and signing with one are the
    // library's work, bounded in host memory as every other computation of this surface is.
    globals
        .set(
            "__hostGenerateKeyPair",
            Func::from(|kind: String, parameters: String| {
                asymmetric::generate_key_pair(&kind, &parameters)
            }),
        )
        .map_err(|error| format!("the key generator could not be installed: {error}"))?;
    globals
        .set(
            "__hostPrivateKeyDetails",
            Func::from(|key: String| asymmetric::private_key_details(&key)),
        )
        .map_err(|error| format!("the key reader could not be installed: {error}"))?;
    globals
        .set(
            "__hostSign",
            Func::from(
                |key: String, digest: String, message: String, probabilistic: bool| {
                    asymmetric::sign(&key, &digest, &message, probabilistic)
                },
            ),
        )
        .map_err(|error| format!("the signer could not be installed: {error}"))?;
    globals
        .set(
            "__hostVerify",
            Func::from(
                |key: String,
                 digest: String,
                 message: String,
                 signature: String,
                 probabilistic: bool| {
                    asymmetric::verify(&key, &digest, &message, &signature, probabilistic)
                },
            ),
        )
        .map_err(|error| format!("the verifier could not be installed: {error}"))?;
    // The KEY DERIVATION the same module computes, the same way: the parts travel as one
    // list and the length beside them ([`digest::hkdf`]).
    globals
        .set(
            "__hostHkdf",
            Func::from(|parts: Vec<String>, length: f64| {
                let part = |at: usize| parts.get(at).map_or("", String::as_str);
                // The derivation happens in HOST memory, so the length is checked before it
                // becomes one: a value that is not a whole number inside the ceiling is
                // refused rather than cast (an `as` cast of a large float saturates).
                #[allow(clippy::cast_precision_loss)]
                if !length.is_finite()
                    || length < 0.0
                    || length.fract() != 0.0
                    || length > digest::MAX_DERIVED_BYTES as f64
                {
                    return None;
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                digest::hkdf(part(0), part(1), part(2), part(3), length as usize)
            }),
        )
        .map_err(|error| format!("the key derivation could not be installed: {error}"))?;
    // The PASSWORD-BASED derivation the same module computes, the same way: the parts travel
    // as one list, with the iteration count and the length beside them ([`digest::pbkdf2`]).
    globals
        .set(
            "__hostPbkdf2",
            Func::from(|parts: Vec<String>, iterations: f64, length: f64| {
                let part = |at: usize| parts.get(at).map_or("", String::as_str);
                // Both numbers are spent in HOST memory and host time, outside the engine's own
                // bounds, so each is checked before it becomes one: a value that is not a whole
                // number inside the ceiling is refused rather than cast (an `as` cast of a
                // large float saturates).
                #[allow(clippy::cast_precision_loss)]
                let whole = |value: f64, ceiling: usize| -> bool {
                    value.is_finite()
                        && value >= 0.0
                        && value.fract() == 0.0
                        && value <= ceiling as f64
                };
                if !whole(iterations, digest::MAX_PBKDF2_ITERATIONS as usize)
                    || !whole(length, digest::MAX_DERIVED_BYTES)
                {
                    return None;
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                digest::pbkdf2(
                    part(0),
                    part(1),
                    part(2),
                    iterations as u32,
                    length as usize,
                )
            }),
        )
        .map_err(|error| format!("the password derivation could not be installed: {error}"))?;
    // The two directions of the DEFLATE stream the `zlib` core module computes: a wrapper name
    // and hex bytes go in, hex bytes come out, and both are bounded in host memory
    // ([`compress`]).
    globals
        .set(
            "__hostDeflate",
            Func::from(|format: String, level: f64, data: String| {
                compress::deflate(&format, level, &data)
            }),
        )
        .map_err(|error| format!("the compressor could not be installed: {error}"))?;
    globals
        .set(
            "__hostInflate",
            Func::from(|format: String, data: String| compress::inflate(&format, &data)),
        )
        .map_err(|error| format!("the decompressor could not be installed: {error}"))?;
    globals
        .set(
            "__hostCrc32",
            Func::from(|data: String, seed: f64| {
                // The seed is the checksum state the guest held, which is one 32-bit value: a
                // number that is not one is read as no state at all rather than cast (an `as`
                // cast of a large float saturates).
                #[allow(clippy::cast_precision_loss)]
                let held = if seed.is_finite()
                    && seed >= 0.0
                    && seed.fract() == 0.0
                    && seed <= f64::from(u32::MAX)
                {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        seed as u32
                    }
                } else {
                    0
                };
                compress::crc32(&data, held).map(f64::from)
            }),
        )
        .map_err(|error| format!("the checksum could not be installed: {error}"))?;
    // The NAME SERVICE of the execution environment, which is what the `dns` core module
    // answers from: ONE reading of a name for the whole run ([`super::guest_resolver`]), out of
    // the zones this emulator can name an address in and out of nothing else — this machine's
    // own loopback, the private zone of the VPC the function is attached to, and the names a
    // DNS standard itself fixes. No lookup leaves this process, and a name no such zone holds
    // resolves to nothing.
    let resolving = Arc::clone(session);
    globals
        .set(
            "__hostResolve",
            Func::from(move |host: String| {
                let access = resolving.access();
                let inside = access.as_ref().and_then(AwsAccess::inside_vpc);
                let served = access.as_ref().and_then(AwsAccess::authoritative_dns);
                super::guest_resolver::addresses_of(inside.as_ref(), served.as_ref(), &host)
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>()
            }),
        )
        .map_err(|error| format!("the name service could not be installed: {error}"))?;
    // The CHILD a handler starts: one program of this execution environment, performed over
    // that environment's own files by the ONE seam this crate performs a guest's children with
    // ([`super::guest_child_process`], which the Python half of the same capability drives the
    // same way). The program, the files and the variables go over as a document and the status,
    // the two streams and the writable files the program left behind come back; nothing of the
    // host is reached for it — the program is read by that module's own shell grammar and
    // performed over a tree held in this process's memory.
    //
    // The bound that is this RUN's — how many children one invocation may start — is held in
    // the invocation's own session, where no guest code can reach it, because a handler decides
    // how many it asks for. A run past it, and a run whose budget is already spent, starts
    // nothing: no child is reported, and the number answered is the one a system answers a fork
    // it will not make.
    let starting = Arc::clone(session);
    globals
        .set(
            "__hostChild",
            Func::from(move |document: String| {
                let Some(child_bounds) = starting.bounds() else {
                    return super::guest_child_process::unavailable(
                        "no invocation is running, so no child was started",
                    );
                };
                if child_bounds.stopped().is_some() {
                    return super::guest_child_process::unavailable(
                        "the run's budget is spent",
                    );
                }
                if starting.claim_child()
                    >= super::guest_child_process::MAX_CHILDREN_PER_RUN as u64
                {
                    return super::guest_child_process::unavailable(&format!(
                        "one invocation may start at most {} child processes",
                        super::guest_child_process::MAX_CHILDREN_PER_RUN
                    ));
                }
                // The FILES of this environment's mounts are not seeded from the host here: a
                // node environment holds its mount entries in the engine itself and its own
                // child-process module hands them over with the call
                // ([`super::guest_child_process::EnvironmentTree`] is the seam the Python
                // runtime, which holds them host-side, seeds that tree through).
                super::guest_child_process::answered_in(
                    &document,
                    Some(&starting.programs()),
                    &[],
                    &super::guest_child_process::EnvironmentTree::default(),
                )
            }),
        )
        .map_err(|error| format!("the child-process seam could not be installed: {error}"))?;
    globals
        .set(
            "__hostEncode",
            Func::from(|coding: String, bytes: Vec<u8>| digest::encode(&coding, bytes)),
        )
        .map_err(|error| format!("the text codings could not be installed: {error}"))?;
    globals
        .set(
            "__hostDecode",
            Func::from(|coding: String, text: String| digest::decode(&coding, &text)),
        )
        .map_err(|error| format!("the text codings could not be installed: {error}"))?;
    globals
        .set(
            "__hostRandomHex",
            Func::from(|count: f64| {
                // The draw is made in HOST memory, outside the engine's own allocation
                // ceiling, so the count is checked against this module's ceiling BEFORE it
                // becomes a length: a value that is not a whole number inside the ceiling
                // is refused rather than converted (an `as` cast of a large float
                // saturates, which would turn a refusal into the largest allocation there
                // is).
                if !count.is_finite() || count < 0.0 {
                    return None;
                }
                let ceiling = digest::MAX_RANDOM_BYTES;
                #[allow(clippy::cast_precision_loss)]
                if count.fract() != 0.0 || count > ceiling as f64 {
                    return None;
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                digest::random_hex(count as usize)
            }),
        )
        .map_err(|error| format!("the random source could not be installed: {error}"))?;
    // The OFFSET of a named time zone, which is the IANA database's answer for that zone at
    // that instant: the one fact `Intl` and the local reading of `Date` stand on.
    globals
        .set(
            "__hostZoneOffsetMs",
            Func::from(|zone: String, epoch_ms: f64| zone_offset_ms(&zone, epoch_ms)),
        )
        .map_err(|error| format!("the zone database could not be installed: {error}"))?;
    // The ONE call a handler reaches another service of this emulator by. The service
    // table, the signature and the destination are all [`super::aws_api`]'s, so what the
    // guest decides is only which operation of which reachable service it asks for and
    // what it sends; the two bounds that are this run's — how many calls it may make and
    // how long one may take — are held in the invocation's own session, where no guest code
    // can reach them.
    let calling = Arc::clone(session);
    globals
        .set(
            "__hostAwsCall",
            Func::from(
                move |service: String,
                      operation: String,
                      region: String,
                      body: String,
                      credentials: String,
                      endpoint: String| {
                    let Some(call_bounds) = calling.bounds() else {
                        return refusal_answer(
                            "not_made",
                            "no invocation is running, so no call was made",
                        );
                    };
                    // A run whose budget is already spent makes no further call: the
                    // latched stop is its answer, so work it starts afterwards is work
                    // nothing will report.
                    if call_bounds.stopped().is_some() {
                        return refusal_answer("not_made", "the run's budget is spent");
                    }
                    if calling.claim_call() >= MAX_CALLS_PER_RUN as u64 {
                        return refusal_answer(
                            "not_made",
                            &format!(
                                "one invocation may make at most {MAX_CALLS_PER_RUN} AWS SDK \
                                 calls"
                            ),
                        );
                    }
                    let Some(access) = calling.access() else {
                        return refusal_answer(
                            "not_made",
                            "this invocation was given no AWS SDK seam, so no call was made",
                        );
                    };
                    // An INVOCATION of a function this emulator then runs is held for what this
                    // function's own `Timeout` has left and costs this run's own ceiling on
                    // host time nothing, because the invoked run spends that time under its own
                    // ([`super::nested_invocation`]).
                    let nested =
                        super::nested_invocation::is_a_nested_invocation(&service, &operation);
                    let remaining = if nested {
                        call_bounds.remaining_for_a_nested_invocation()
                    } else {
                        call_bounds.remaining()
                    };
                    if remaining.is_zero() {
                        return refusal_answer("timed_out", "");
                    }
                    // Signed as the credentials the SDK client this call was made through was
                    // built with, where it was built with any, and otherwise as the identity
                    // the invocation was given.
                    let signing = match CallerIdentity::supplied(&credentials) {
                        Ok(supplied) => supplied,
                        Err(detail) => return refusal_answer("not_made", &detail),
                    };
                    let access = match signing {
                        Some(identity) => access.signing_as(Some(identity)),
                        None => access,
                    };
                    // Addressed at the endpoint the client this call was made through was
                    // built with, where it was built with one: an API whose resource is named
                    // only by its endpoint is addressed nowhere else
                    // ([`super::aws_api::ClientEndpoint`]).
                    let access = access.addressed_by_client(
                        super::aws_api::ClientEndpoint::configured(&endpoint),
                    );
                    call_answer(&{
                        if nested {
                            call_bounds.opening_a_nested_invocation(remaining);
                        }
                        let made_at = Instant::now();
                        let answered =
                            access.call(&service, &operation, &region, &body, remaining);
                        if nested {
                            call_bounds.closing_a_nested_invocation(remaining, made_at.elapsed());
                        }
                        answered
                    })
                },
            ),
        )
        .map_err(|error| format!("the AWS SDK seam could not be installed: {error}"))?;
    // The two halves of ONE call the handler addressed AT ITS OWN EXECUTION ENVIRONMENT: an
    // SDK client the handler built with an endpoint of the sandbox's own loopback interface,
    // where a server the run itself started holds the port. Such a request is carried to THAT
    // server, inside the sandbox, so the host builds the request the called service's protocol
    // binds and reads the answer that server wrote; nothing of it is addressed anywhere else
    // and nothing of it is dispatched. The bounds are the same ONE call's: a request built here
    // is counted and bounded exactly as a dispatched call is.
    let building = Arc::clone(session);
    globals
        .set(
            "__hostAwsSandboxRequest",
            Func::from(
                move |service: String,
                      operation: String,
                      region: String,
                      body: String,
                      credentials: String,
                      endpoint: String| {
                    let Some(call_bounds) = building.bounds() else {
                        return refusal_answer(
                            "not_made",
                            "no invocation is running, so no call was made",
                        );
                    };
                    if call_bounds.stopped().is_some() {
                        return refusal_answer("not_made", "the run's budget is spent");
                    }
                    if building.claim_call() >= MAX_CALLS_PER_RUN as u64 {
                        return refusal_answer(
                            "not_made",
                            &format!(
                                "one invocation may make at most {MAX_CALLS_PER_RUN} AWS SDK \
                                 calls"
                            ),
                        );
                    }
                    let Some(access) = building.access() else {
                        return refusal_answer(
                            "not_made",
                            "this invocation was given no AWS SDK seam, so no call was made",
                        );
                    };
                    let signing = match CallerIdentity::supplied(&credentials) {
                        Ok(supplied) => supplied,
                        Err(detail) => return refusal_answer("not_made", &detail),
                    };
                    let access = match signing {
                        Some(identity) => access.signing_as(Some(identity)),
                        None => access,
                    };
                    let access = access.addressed_by_client(
                        super::aws_api::ClientEndpoint::configured(&endpoint),
                    );
                    sandbox_request_answer(
                        &access.sandbox_request(&service, &operation, &region, &body),
                    )
                },
            ),
        )
        .map_err(|error| {
            format!("the in-sandbox request seam could not be installed: {error}")
        })?;
    let reading = Arc::clone(session);
    globals
        .set(
            "__hostAwsSandboxAnswer",
            Func::from(
                move |service: String,
                      operation: String,
                      status: f64,
                      headers: String,
                      body: String| {
                    use ::base64::Engine as _;

                    let Some(access) = reading.access() else {
                        return refusal_answer(
                            "not_made",
                            "this invocation was given no AWS SDK seam, so no answer was read",
                        );
                    };
                    let Some(status) = served_status(status) else {
                        return refusal_answer(
                            "not_made",
                            "the server of this execution environment answered no HTTP status",
                        );
                    };
                    let Ok(headers) = ::serde_json::from_str::<Vec<(String, String)>>(&headers)
                    else {
                        return refusal_answer(
                            "not_made",
                            "the answer's headers are not a list of name and value pairs",
                        );
                    };
                    let Ok(payload) = ::base64::engine::general_purpose::STANDARD.decode(&body)
                    else {
                        return refusal_answer("not_made", "the answer's body is not base64");
                    };
                    call_answer(&access.sandbox_answer(
                        &service,
                        &operation,
                        status,
                        headers,
                        &payload,
                    ))
                },
            ),
        )
        .map_err(|error| format!("the in-sandbox answer seam could not be installed: {error}"))?;
    // The ONE request a handler SENDS ITSELF, which is what the `http` and `https` core
    // modules are served by: a handler answering a callback URL or reaching a resource's own
    // endpoint builds the request with them. The addresses a URL may name, the signature and
    // the destination are all [`super::guest_http`]'s; the two bounds that are this run's —
    // the call count it shares with the SDK seam above and how long one request may take —
    // are held in the invocation's own session, where no guest code can reach them.
    let sending = Arc::clone(session);
    globals
        .set(
            "__hostHttpSend",
            Func::from(
                move |method: String, url: String, headers: String, body: String| {
                    // Every answer this seam gives is the ONE document a runtime's HTTP
                    // client reads ([`super::guest_http::answer_document`]), including the
                    // reason a request was not made at all.
                    let not_made =
                        |detail: String| super::guest_http::answer_document(&Err(Refusal::NotMade(detail)));
                    let Some(send_bounds) = sending.bounds() else {
                        return not_made(
                            "no invocation is running, so no request was sent".to_string(),
                        );
                    };
                    if send_bounds.stopped().is_some() {
                        return not_made("the run's budget is spent".to_string());
                    }
                    if sending.claim_call() >= MAX_CALLS_PER_RUN as u64 {
                        return not_made(format!(
                            "one invocation may make at most {MAX_CALLS_PER_RUN} calls into this \
                             emulator"
                        ));
                    }
                    let Some(access) = sending.access() else {
                        return not_made(
                            "this invocation was given no seam to send a request on, so none was \
                             sent"
                                .to_string(),
                        );
                    };
                    let remaining = send_bounds.remaining();
                    if remaining.is_zero() {
                        return super::guest_http::answer_document(&Err(Refusal::TimedOut));
                    }
                    super::guest_http::answer_document(&access.send(
                        &method,
                        &url,
                        &headers,
                        &body,
                        remaining,
                    ))
                },
            ),
        )
        .map_err(|error| format!("the HTTP seam could not be installed: {error}"))?;
    // The STREAM SOCKETS a handler opens ITSELF, which is what the `net` and `tls` core
    // modules are served by ([`super::guest_socket`]): a handler reaching a database, a cache,
    // a broker or an endpoint of this emulator opens one with them. WHERE a connection may go,
    // how many one invocation may hold and how many bytes it may carry are all that seam's;
    // the bounds that are this run's — the span one call may wait, clamped to what the run has
    // left — are read from the invocation's own session, where no guest code reaches them.
    let dialing = Arc::clone(session);
    globals
        .set(
            "__hostSocket",
            Func::from(move |verb: String, document: String| {
                dialing.socket_call(&verb, &document)
            }),
        )
        .map_err(|error| format!("the socket seam could not be installed: {error}"))?;
    Ok(())
}

/// The MODULE or INSTANCE a guest handle names, as the engine keys one.
///
/// A handle is an index the engine itself handed out ([`wasm`]), so a value that is no such
/// index — a number the guest made up, one that is not whole, one outside the range — names
/// nothing the engine holds and is answered for as a handle it does not hold.
fn handle_of(handle: f64) -> usize {
    if !handle.is_finite() || handle < 0.0 {
        return usize::MAX;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let held = handle.trunc() as u64;
    usize::try_from(held).unwrap_or(usize::MAX)
}

/// What the guest reads back from one AWS SDK call: the service's own answer, or the reason
/// no call was made.
///
/// A document rather than an object, for the reason the runtime's own protocol is one: the
/// host's engine surface stays a string in and a string out.
fn call_answer(answered: &Result<Answer, Refusal>) -> String {
    let answer = match answered {
        Ok(answer) => answer,
        Err(refused) => return refusal_document(refused),
    };
    ::serde_json::json!({
        "outcome": "answered",
        "status": answer.status,
        "body": answer.body,
        "errorType": answer.error_type,
        // The LEGACY error code a query-compatible service names beside the modelled shape,
        // which is the code a client of such a service reports for a refusal its own model
        // declares no shape for ([`super::aws_api::Answer::query_error_code`]).
        "queryErrorCode": answer.query_error_code,
        "requestId": answer.request_id,
        "errorMembers": answer.error_members,
        "streams": answer.streams,
        "blobs": answer.blobs,
        "instants": answer.instants,
        "payloadBlobs": answer.payload_blobs,
    })
    .to_string()
}

/// The document a call that was NOT made is reported to the guest with.
fn refusal_answer(outcome: &str, detail: &str) -> String {
    ::serde_json::json!({ "outcome": outcome, "detail": detail }).to_string()
}

/// The document ONE refusal of the AWS SDK seam is reported with, whichever half of a call it
/// was refused by.
fn refusal_document(refused: &Refusal) -> String {
    match refused {
        Refusal::UnknownService => refusal_answer(
            "unknown_service",
            &super::aws_api::reachable_services().join(", "),
        ),
        Refusal::UnknownOperation => refusal_answer("unknown_operation", ""),
        Refusal::TimedOut => refusal_answer("timed_out", ""),
        Refusal::RequestTooLarge => refusal_answer(
            "not_made",
            &format!(
                "the request document is larger than the {} bytes one AWS SDK call may carry",
                super::aws_api::MAX_REQUEST_BYTES
            ),
        ),
        Refusal::ResponseTooLarge => refusal_answer(
            "not_made",
            &format!(
                "the answer is larger than the {} bytes one AWS SDK call may read back",
                super::aws_api::MAX_RESPONSE_BYTES
            ),
        ),
        Refusal::NotMade(detail) => refusal_answer("not_made", detail),
    }
}

/// What the guest reads back from the request half of a call it addressed at its OWN execution
/// environment: the request the called service's protocol binds, for the runtime to hand to the
/// server the run is listening with — or the reason no such request was built.
fn sandbox_request_answer(built: &Result<super::aws_api::SandboxRequest, Refusal>) -> String {
    use ::base64::Engine as _;

    let request = match built {
        Ok(request) => request,
        Err(refused) => return refusal_document(refused),
    };
    ::serde_json::json!({
        "outcome": "built",
        "method": request.method,
        "target": request.target,
        "headers": request.headers,
        // The bytes as base64, because the runtime's own protocol is text in and text out and
        // a body is bytes: a JSON document's own bytes decode as text, and a body carrying a
        // blob member's bytes does not.
        "body": ::base64::engine::general_purpose::STANDARD.encode(&request.body),
    })
    .to_string()
}

/// The HTTP STATUS the guest reports its own server answered with, or `None` for a value that
/// is no status at all — the guest states it, so it is read here rather than taken as given.
fn served_status(status: f64) -> Option<u16> {
    if !status.is_finite() || status.fract() != 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let held = status as i64;
    u16::try_from(held)
        .ok()
        .filter(|status| (100..=599).contains(status))
}

/// The offset of the IANA time zone `zone` at `epoch_ms`, in milliseconds, or `None` when
/// the database holds no zone of that name.
///
/// The database is `chrono-tz`'s compiled-in copy of the IANA one, so a zone's offset — and
/// its daylight-saving transitions — are that database's and not this emulator's.
fn zone_offset_ms(zone: &str, epoch_ms: f64) -> Option<i64> {
    use ::chrono::Offset;
    use ::chrono::TimeZone;
    let named: ::chrono_tz::Tz = zone.parse().ok()?;
    if !epoch_ms.is_finite() {
        return None;
    }
    let instant = ::chrono::DateTime::from_timestamp_millis(epoch_ms as i64)?;
    let offset = named.offset_from_utc_datetime(&instant.naive_utc());
    Some(i64::from(offset.fix().local_minus_utc()) * 1_000)
}

/// Compile `source` as a unit named `name`, and answer with what it exports as its default.
///
/// This is how a CommonJS module of the package is compiled: the runtime wraps the module's
/// own text in a function that takes the module scope's five names, and the unit is named by
/// the module's own path, so every frame of a stack taken inside it names that path and that
/// line. The engine's own `Function` constructor cannot be told a name, which is why this
/// one step is the host's.
fn compile_script<'js>(
    ctx: Ctx<'js>,
    name: String,
    source: String,
) -> rquickjs::Result<Value<'js>> {
    let declared = Module::declare(ctx.clone(), name, source)?;
    let (evaluated, _) = declared.eval()?;
    evaluated.get::<_, Value<'js>>("default")
}

/// Evaluate one source of the RUNTIME ITSELF in `ctx`, as a unit named `name`.
///
/// It is compiled the way a module of the package is ([`compile_script`]) rather than
/// evaluated as a bare script, because the name a unit is compiled under is the name every
/// stack frame taken inside it carries: a run's error document reports that stack, so a
/// frame of the runtime has to name the runtime's own module — the file a managed runtime's
/// entry point is ([`RUNTIME_ENTRY_UNIT`]) and the internal surface it completes
/// ([`RUNTIME_INTL_UNIT`]) — and never the name the host's own evaluator would give an
/// anonymous script.
fn evaluate_runtime_unit(ctx: &Ctx<'_>, name: &str, source: &str) -> Result<(), String> {
    let declared = Module::declare(ctx.clone(), name, source)
        .catch(ctx)
        .map_err(|caught| format!("the Lambda runtime source does not compile: {caught}"))?;
    let (_, evaluation) = declared
        .eval()
        .catch(ctx)
        .map_err(|caught| format!("the Lambda runtime source does not run: {caught}"))?;
    // A module's evaluation answers a PROMISE, so an exception its body threw is that
    // promise's rejection rather than this call's error. It is read here, while the host is
    // still the one holding the answer, so a runtime source that does not run is reported as
    // this host's own fault — rather than reaching the caller later as a failure of the
    // function being invoked.
    let finished: ::rquickjs::Result<()> = evaluation.finish();
    if matches!(finished, Err(::rquickjs::Error::WouldBlock)) {
        // Neither source awaits at its top level, and both are evaluated before a job of the
        // run is driven, so a pending evaluation says only that this engine settles it on its
        // own job queue.
        return Ok(());
    }
    finished
        .catch(ctx)
        .map_err(|caught| format!("the Lambda runtime source does not run: {caught}"))
}

/// Call one function of the runtime's own protocol object.
fn runtime_call<'js, A, R>(ctx: &Ctx<'js>, name: &str, args: A) -> Result<R, String>
where
    A: rquickjs::function::IntoArgs<'js>,
    R: rquickjs::FromJs<'js>,
{
    let runtime: Object<'js> = ctx
        .globals()
        .get("__lambdaRuntime")
        .map_err(|error| format!("the Lambda runtime did not install itself: {error}"))?;
    let function: Function<'js> = runtime
        .get(name)
        .map_err(|error| format!("the Lambda runtime has no {name}: {error}"))?;
    function
        .call(args)
        .catch(ctx)
        .map_err(|caught| format!("the Lambda runtime's {name} failed: {caught}"))
}

/// The runtime's answer, as this module reports it.
fn read_completion(answered: &str, bounds: &Arc<Bounds>) -> Completion {
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(answered) else {
        return Completion::Internal("the runtime answered with a document that is not JSON".into());
    };
    let member = |name: &str| {
        document
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    match document.get("outcome").and_then(::serde_json::Value::as_str) {
        Some("returned") => {
            let payload = member("payload");
            if payload.len() > bounds.response_bytes {
                return Completion::Stopped(bounds.breach(Stop::Response));
            }
            Completion::Returned(payload)
        }
        Some("streamed") => {
            let chunks: Vec<String> = document
                .get("chunks")
                .and_then(::serde_json::Value::as_array)
                .map(|written| {
                    written
                        .iter()
                        .filter_map(::serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            // What a handler that WROTE its answer may answer is the quota of the delivery it
            // used, which is the streaming one however the invocation that reached it was
            // made: `InvokeMode` states the two by delivery — "BUFFERED … The maximum payload
            // size is 6 MB" against "RESPONSE_STREAM … The maximum response payload size is
            // 200 MB" — and a handler wrapped for a response stream streams its answer to
            // every caller, so what it wrote is held to that quota and not to what one
            // buffered payload carries.
            let quota = super::MAX_STREAMED_RESPONSE_BYTES;
            if chunks.iter().map(String::len).sum::<usize>() > quota {
                return Completion::Stopped(bounds.breach(Stop::Response));
            }
            // A streaming handler that failed once its stream had already carried bytes
            // reports that failure beside the writes, and the runtime reports it only then
            // ([`runtime`]'s `callStreamingHandler`): the bytes stay the answer, and the
            // failure is what the stream's trailer names.
            let failure = document
                .get("errorType")
                .and_then(::serde_json::Value::as_str)
                .map(|error_type| StreamFailure {
                    error_type: error_type.to_string(),
                    error_message: member("errorMessage"),
                    stack_trace: traced(&document),
                });
            Completion::Streamed { chunks, failure }
        }
        Some("raised") => {
            let error_type = member("errorType");
            let error_message = member("errorMessage");
            // An allocation the engine REFUSED because this run reached the ceiling
            // installed on it is that bound doing its job, not an error of the handler's
            // own making, so it is reported as the stop. The engine's own error is the
            // only signal there is for it: the refusal unwinds the guest's allocation
            // before the host is next outside the engine, so the engine's accounting
            // ([`memory_exhausted`]) no longer shows the ceiling by the time the host
            // could read it. A guest can raise an error wearing these same words, which
            // mislabels the failure of its OWN run and nothing else — every bound here is
            // the host's and none of them is read from what the guest says.
            if error_type == ENGINE_INTERNAL_ERROR && error_message.contains(ENGINE_OUT_OF_MEMORY)
            {
                return Completion::Stopped(bounds.breach(bounds.engine_ceiling_stop()));
            }
            // The same refusal, where the engine had not even the memory left to BUILD that
            // error: it then raises the NULL VALUE instead, which it does for no other reason
            // ("out of memory: throw JS_NULL to avoid recursing", the engine's own error
            // construction). A guest can raise that value itself, so the signal is taken only
            // where the HOST's own measurement of the run corroborates it — a run the engine
            // refused memory to had the ceiling allocated an instant earlier
            // ([`Bounds::held_most_of_its_ceiling`]) — and a handler that raised it holding
            // little is reported as having raised what it raised.
            if error_type == RAISED_OBJECT
                && error_message == RAISED_NULL
                && bounds.held_most_of_its_ceiling()
            {
                return Completion::Stopped(bounds.breach(bounds.engine_ceiling_stop()));
            }
            Completion::Raised {
                error_type,
                error_message,
                stack_trace: traced(&document),
                // A node runtime reports its failures through this one answer channel
                // whichever phase it was in, so the phase is not known here; the classes
                // its initialization fails under are recognized by name instead
                // ([`super::super::execution`]).
                initialization: false,
            }
        }
        // The node process ENDED instead of answering: the handler reached `process.exit`
        // ([`runtime`]), which on a managed runtime takes the runtime with it. No handler
        // failed and no bound of the run was passed, so the run is reported as the platform
        // reports a runtime that is gone ([`super::super::execution`]), with the status that
        // exit would have ended the process with.
        Some("exited") => Completion::Stopped(Stop::RuntimeExit {
            // Normalised to a process status HERE, where the guest named it: what the operating
            // system carries for a process that ended is the low bits of what the exit asked
            // for, and nothing a guest names may reach the range the host states a SIGNAL in
            // ([`super::SIGNAL_STATUS_BASE`]).
            status: document
                .get("status")
                .and_then(::serde_json::Value::as_i64)
                .unwrap_or_default()
                .rem_euclid(super::PROCESS_STATUS_VALUES),
        }),
        _ => Completion::Internal("the runtime answered with no outcome".into()),
    }
}

/// The formatted frames of the stack the runtime reported on `document`, one per entry.
fn traced(document: &::serde_json::Value) -> Vec<String> {
    document
        .get("trace")
        .and_then(::serde_json::Value::as_array)
        .map(|frames| {
            frames
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The JSON document the runtime source is handed.
fn runtime_input(request: &Run<'_>) -> Result<String, String> {
    let environment: ::serde_json::Map<String, ::serde_json::Value> = request
        .environment
        .iter()
        .map(|(name, value)| (name.clone(), ::serde_json::Value::String(value.clone())))
        .collect();
    let client_context = match request.client_context {
        Some(text) => {
            ::serde_json::from_str::<::serde_json::Value>(text).unwrap_or(::serde_json::Value::Null)
        }
        None => ::serde_json::Value::Null,
    };
    let document = ::serde_json::json!({
        "handler": request.handler,
        "environment": environment,
        "event": request.event,
        "requestId": request.request_id,
        "invokedFunctionArn": request.invoked_function_arn,
        "clientContext": client_context,
        "tenantId": request.tenant_id,
        // The IDENTITY the invocation was made by, under the member names the runtime
        // interface carries it in ([`crate::state::InvocationIdentity`]), and `null` for an
        // invocation made by no Amazon Cognito identity.
        "cognitoIdentity": crate::state::InvocationIdentity::runtime_member(
            request.cognito_identity,
        ),
        "nodeMajor": node_major(request.runtime),
        "nodeVersion": node_version(request.runtime),
        // The components the Node build of that release line is made of, which is what
        // `process.versions` carries beside the release itself ([`release_components`]).
        "components": release_components::components_document(&node_major(request.runtime)),
        // How much memory the ENGINE of this run may allocate ([`engine_heap_bytes`]), which is
        // the figure a program reads as the limit on its own heap and the figure an allocation
        // it cannot make was refused against.
        "heapBytes": engine_heap_bytes(request),
        // The platform this process really runs on, and the architecture the FUNCTION is
        // configured for — which is the architecture its execution environment has.
        "platform": platform(),
        "arch": node_architecture(request.architecture),
        // The id of the one process the execution environment runs the function's own code as,
        // which is what a program reads its own `pid` off
        // ([`super::guest_child_process::ENVIRONMENT_PROCESS_ID`]).
        "processId": super::guest_child_process::ENVIRONMENT_PROCESS_ID,
        // And the name a KERNEL gives that same instruction set, which is what `os.machine()`
        // reports — the one reading this emulator already derives for every program of the
        // execution environment that answers `uname -m`.
        "machine": super::host_posix::machine_of(request.architecture),
    });
    ::serde_json::to_string(&document).map_err(|error| error.to_string())
}

/// The `process.platform` of this process: the name Node gives the operating system this
/// build runs on.
fn platform() -> &'static str {
    match ::std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// The `process.arch` an `Architectures` entry names: the name Node gives the instruction
/// set the function is configured for.
///
/// The model's value set is `x86_64` and `arm64` (`smithy_query(query="shape",
/// shape="Architecture")`); Node names the first of them `x64` and the second by the same
/// name.
fn node_architecture(architecture: &str) -> &str {
    match architecture {
        "x86_64" => "x64",
        other => other,
    }
}

/// The id prefix the entries of a LAYER are keyed under, which is what the runtime mounts
/// at the layer root.
pub const LAYER_ID_PREFIX: &str = "layer:";

/// The id prefix an entry whose bytes are NOT TEXT is keyed under
/// ([`super::package::javascript_binaries_within`]), carrying the base64 of those bytes.
///
/// Such an entry is a FILE of the environment's filesystem exactly as a text one is — the
/// filesystem module reads it back as the bytes it is and a `stat` of it reports its size — and
/// nothing LOADS one: no module specifier resolves to a key carrying this prefix, which is why
/// the base64 of a packed asset is never handed to the engine as a module's source.
pub const BINARY_ID_PREFIX: &str = "binary:";

/// The id prefix an entry that is a SYMBOLIC LINK is keyed under
/// ([`super::package::MountedEntries::links`]), carrying the path it points to.
///
/// A link is not a file: what a .zip archive stores for it is the TARGET, so holding one as a
/// file would present the path it points to as that file's content. This runtime's filesystem
/// resolves no link of a mount yet, so one is keyed where nothing resolves it — no module
/// specifier and no path of the filesystem reaches a key carrying this prefix — rather than
/// being mounted as the file it is not.
pub const LINK_ID_PREFIX: &str = "link:";

/// The id prefix the modules the RUNTIME itself supplies are keyed under.
pub const RUNTIME_ID_PREFIX: &str = "runtime:";

/// The MAJOR version of the Node release a `Runtime` identifier names — the digits before
/// the first `.` of what follows `nodejs` — or the empty string for the unversioned
/// identifier.
///
/// This is what the layer search path's own `node<major>` directory is keyed by, so a layer
/// built for another major version of the runtime is not on the path at all.
pub(super) fn node_major(runtime: &str) -> String {    runtime
        .strip_prefix(super::NODE_RUNTIME_PREFIX)
        .unwrap_or_default()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect()
}

/// The release the run reports as `process.version` and `process.versions.node`: the
/// version the `Runtime` identifier names, as a three-part version.
///
/// Only what the identifier states is reported — `nodejs22.x` is the 22 line and `nodejs8.10`
/// the 8.10 one — because the identifier is the only statement of a version there is.
fn node_version(runtime: &str) -> String {
    let named = runtime
        .strip_prefix(super::NODE_RUNTIME_PREFIX)
        .unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    for part in named.split('.') {
        // The leading digits of the part, so a suffix the identifier carries beside the
        // number (`4.3-edge`) names the same release as the number alone.
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            break;
        }
        parts.push(digits);
    }
    match parts.len() {
        0 => "0.0.0".to_string(),
        1 => format!("{}.0.0", parts[0]),
        _ => format!("{}.{}.0", parts[0], parts[1]),
    }
}

/// How an `import` specifier is resolved: by the runtime's own resolution, which answers
/// with a file of this package or a core module and with nothing else.
#[derive(Debug, Clone, Copy)]
struct RuntimeResolver;

impl Resolver for RuntimeResolver {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let resolved: Option<String> =
            runtime_call(ctx, "resolveModule", (base.to_string(), name.to_string()))
                .map_err(|_| import_not_found(ctx, base, name))?;
        resolved.ok_or_else(|| import_not_found(ctx, base, name))
    }
}

/// The failure an `import` of a specifier that resolves to nothing is reported as: the error
/// the node runtime's own ES module resolver raises for it, raised as the exception the
/// resolution fails with.
///
/// This resolver serves `import` alone — a `require` is resolved inside the runtime itself,
/// where the chain of requiring files it names lives ([`runtime`]'s `requireNotFound`) — and
/// the two failures are NOT the same error. Node's module resolver reports a specifier it
/// could not resolve as `ERR_MODULE_NOT_FOUND`, naming the package or the file it looked for
/// and the module the import was written in, which is not the `MODULE_NOT_FOUND` a require
/// throws: so a failed import is reported as the error it is rather than under the class the
/// runtime reports a module it could not require under.
fn import_not_found<'js>(ctx: &Ctx<'js>, base: &str, name: &str) -> rquickjs::Error {
    match runtime_call::<_, Value<'js>>(ctx, "importNotFound", (base.to_string(), name.to_string()))
    {
        Ok(error) => ctx.throw(error),
        Err(_) => rquickjs::Error::new_resolving(base.to_string(), name.to_string()),
    }
}

/// How a resolved module is loaded: from the source the runtime hands back for it. No host
/// path is opened for a module, because there is no module outside this package and this
/// emulator's own core modules.
#[derive(Debug, Clone, Copy)]
struct RuntimeLoader;

impl Loader for RuntimeLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        path: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js>> {
        // A module whose named imports the runtime can see will not bind is refused with the
        // error the node runtime words for that failure, raised as the exception the load
        // fails with — the same way a specifier that resolves to nothing is
        // ([`import_not_found`]). Raising it HERE is what puts that wording on the error
        // itself, which is what code that CAUGHT the failed import reads.
        if let Some(refusal) = module_refusal(ctx, path) {
            return Err(ctx.throw(refusal));
        }
        let source: Option<String> = runtime_call(ctx, "moduleSource", (path.to_string(),))
            .map_err(|_| rquickjs::Error::new_loading(path.to_string()))?;
        let Some(source) = source else {
            return Err(rquickjs::Error::new_loading(path.to_string()));
        };
        Module::declare(ctx.clone(), path.to_string(), source)
    }
}

/// The error the runtime refuses to declare the module at `path` with, or `None` where it has
/// no such refusal — which is every module but one whose own named imports it can read and see
/// are not bound ([`runtime`]'s `moduleRefusal`).
fn module_refusal<'js>(ctx: &Ctx<'js>, path: &str) -> Option<Value<'js>> {
    let refusal: Value<'js> = runtime_call(ctx, "moduleRefusal", (path.to_string(),)).ok()?;
    if refusal.is_null() || refusal.is_undefined() {
        return None;
    }
    Some(refusal)
}

/// The run's budget, as the engine's interrupt handler spends it.
#[derive(Debug)]
pub struct Bounds {
    /// When the PHASE the run is in must be over: the initialization of the execution
    /// environment until [`Self::start`], and the handler's own run from there.
    deadline: Mutex<Instant>,
    /// How long the handler may run for.
    wall_clock: Duration,
    /// The clock every deadline of this run is read against, which the HOST hands the run
    /// ([`run_against`]) and no guest code can reach.
    clock: Clock,
    /// When the HANDLER's run must be over, in milliseconds since the epoch, which is what
    /// the handler is told it has left. Set by [`Self::start`].
    deadline_epoch_ms: ::std::sync::atomic::AtomicI64,
    /// Whether the INVOKE phase has begun ([`Self::start`]).
    spending: AtomicBool,
    /// How many engine checks are left.
    checks: AtomicU64,
    /// How large the handler's response may be.
    response_bytes: usize,
    /// How much memory the run may HOLD: the function's own `MemorySize`, which is the bound
    /// [`Self::past_run_ceiling`] judges the host's own reading of the run against.
    memory_bytes: u64,
    /// The ENGINE's own allocation ceiling for this run, which is the bound an allocation it
    /// refuses was refused against ([`Self::held_most_of_its_ceiling`]).
    engine_memory_bytes: u64,
    /// How large the function's EPHEMERAL STORAGE is, in bytes: the size of the `/tmp` the
    /// runtime's own filesystem serves this run ([`core_modules`]'s `fs`).
    ephemeral_bytes: u64,
    /// Which bound was breached, once one was. Latched: the answer to a run that spent its
    /// budget is that stop, whatever the guest does afterwards.
    stopped: Mutex<Option<Stop>>,
    /// Whether a bound was breached at all, read without taking the lock.
    breached: AtomicBool,
    /// What this run holds of the host, measured from the instant the HOST marked as the
    /// run's own ([`Self::measure_memory_from_here`]), which is what the run is reported to
    /// have used ([`Self::max_memory_bytes`]).
    held: Held,
    /// What this run has spent of the PROCESSOR since the host marked the start of the handler's
    /// own phase, as the run's own thread published it ([`Processor`]) — the reading its own span
    /// charges its WORK by, because the wall clock of a run also passes while every other run of
    /// this process is the one being scheduled.
    processor: Processor,
    /// When these bounds were taken, which is the instant the INITIALIZATION of the execution
    /// environment began: the span from here to [`Self::start`] is the init phase, which is
    /// what the run's own report states as its `Init Duration`.
    built: Instant,
    /// How long that phase took, in microseconds, once the invoke phase has begun.
    init_micros: AtomicU64,
    /// How long this run has sat BLOCKED on an invocation of a Lambda function it made and
    /// waited for ([`Self::opening_a_nested_invocation`]), in nanoseconds — a span charged to
    /// the function's `Timeout`, as AWS charges a caller for the invocation it waits on, and
    /// to this host's ceiling on one run NOT AT ALL, because what spends that host time is the
    /// invoked run, under its own ceiling.
    nested_invocations: AtomicU64,
    /// How long this host has really WAITED for a timer of this run to come due, in
    /// nanoseconds ([`Self::waited`]).
    ///
    /// A wait the handler asked for is the handler's OWN time and is charged to the function's
    /// `Timeout` in full, while the rest of the host time the run takes is this emulator
    /// running the handler's code and is charged only past the span that is allowed for it
    /// ([`Self::spent_against_the_timeout`]), so the two are counted apart.
    waiting: AtomicU64,
    /// What the ENGINE had accounted for itself when this run's own measurement began, in
    /// bytes, and `0` until the first reading of it is taken
    /// ([`Self::sample_engine_memory`]).
    engine_memory_baseline: AtomicU64,
    /// The MOST the engine has accounted for beyond that baseline, which is the run's own
    /// allocation as the engine itself counts it.
    engine_memory_peak: AtomicU64,
}

impl Bounds {
    /// The bounds of a run with `budget`, in its INIT phase: the deadline is the one the
    /// initialization of the execution environment has, which is not the function's
    /// `Timeout` — the phase has a limit of its own ([`super::INIT_PHASE_LIMIT`]), and AWS
    /// retries an initialization that outlasts it under the configured function timeout, so
    /// what an initialization is given up on after is the two spans together. The handler's
    /// own deadline is taken by [`Self::start`], when the invoke phase begins.
    ///
    /// Every run of this engine has an environment BUILT for it, which it says so of
    /// ([`Self::begin_provisioning`]) and which has the initialization's own deadline read
    /// from the instant that environment is standing ([`Self::begin_initialization`]): the
    /// span this process spends on its own engine is a span of neither phase of the run.
    /// `engine_memory_bytes` is the allocation ceiling installed on the ENGINE this run's
    /// code is read by, which is the figure an allocation the engine refuses was refused
    /// against.
    fn new(budget: &Budget, clock: Clock, engine_memory_bytes: u64) -> Self {
        Self {
            engine_memory_bytes,
            deadline: Mutex::new(
                clock.now()
                    + super::INIT_PHASE_HOST_SPAN
                        .saturating_add(clock.host_span(budget.wall_clock)),
            ),
            wall_clock: budget.wall_clock,
            clock,
            deadline_epoch_ms: ::std::sync::atomic::AtomicI64::new(0),
            spending: AtomicBool::new(false),
            checks: AtomicU64::new(MAX_ENGINE_CHECKS),
            response_bytes: budget.response_bytes,
            memory_bytes: budget.memory_bytes,
            ephemeral_bytes: budget
                .ephemeral_bytes
                .min(super::MAX_EPHEMERAL_HELD_BYTES),
            stopped: Mutex::new(None),
            breached: AtomicBool::new(false),
            held: Held::new(),
            processor: Processor::new(),
            built: Instant::now(),
            init_micros: AtomicU64::new(0),
            nested_invocations: AtomicU64::new(0),
            waiting: AtomicU64::new(0),
            engine_memory_baseline: AtomicU64::new(0),
            engine_memory_peak: AtomicU64::new(0),
        }
    }

    /// Measure this run's memory from HERE: what its thread has faulted in now, and what this
    /// process is holding now, are the baselines every later reading of the run is taken against
    /// ([`Held`]).
    ///
    /// Called by the HOST only ([`evaluate`]), once the engine is standing and before a line
    /// of the run's own code has been read, so what it measures is the memory the run itself
    /// takes and not the environment this emulator built for it.
    fn measure_memory_from_here(&self) {
        self.held.measure_from_here();
        // And the ENGINE's own accounting from here too: the baseline is taken at the first
        // reading after this, which the engine takes before a line of the run's own code has
        // run ([`Self::sample_engine_memory`]).
        self.engine_memory_baseline.store(0, Ordering::Relaxed);
        self.engine_memory_peak.store(0, Ordering::Relaxed);
    }

    /// Sample what this run holds, keeping the reading if it is the greatest taken so far.
    ///
    /// Taken on the run's own thread, which is where the engine drives the run and where the
    /// host stands between its stretches of work.
    fn sample_memory(&self) {
        self.held.sample();
    }

    /// Sample what the ENGINE has accounted for itself, `allocated` bytes, keeping the growth
    /// beyond this run's own baseline if it is the greatest taken so far.
    ///
    /// It is the engine's OWN accounting of what is allocated in it, which is the reading the
    /// engine refuses an allocation past its ceiling on ([`memory_exhausted`]) — so what a run is
    /// reported to have used and what the sandbox stops it at are readings of one quantity. The
    /// host's own reading of the pages the run's thread faulted in stands beside it ([`Held`]):
    /// a buffer the handler allocated and released is still memory the run HELD, and an
    /// allocation the engine made in one call is accounted for by the engine at the next check
    /// whether or not the pages behind it were ever written.
    ///
    /// The baseline is the first reading taken after the host marked this run's own start
    /// ([`Self::measure_memory_from_here`]), which the engine takes before a line of the run's
    /// own code has run — so what is counted is the run's own allocation and not the modules the
    /// environment was built with.
    fn sample_engine_memory(&self, allocated: u64) {
        if self.engine_memory_baseline.load(Ordering::Relaxed) == 0 {
            // Stored at a floor of one byte, so an engine accounting for nothing at all still
            // counts as a baseline that was taken.
            self.engine_memory_baseline
                .store(allocated.max(1), Ordering::Relaxed);
            return;
        }
        let baseline = self.engine_memory_baseline.load(Ordering::Relaxed);
        self.engine_memory_peak
            .fetch_max(allocated.saturating_sub(baseline), Ordering::Relaxed);
    }

    /// The MOST memory this run was measured holding, in bytes: the greater of the host's own
    /// reading ([`Held::max_bytes`]) and the engine's own accounting
    /// ([`Self::sample_engine_memory`]) — each an evidence-backed reading of what the run
    /// allocated, and neither of them able to see what the other does.
    fn max_memory_bytes(&self) -> u64 {
        self.held
            .max_bytes()
            .max(self.engine_memory_peak.load(Ordering::Relaxed))
    }

    /// Whether the HOST's own measurement of this run shows it holding MOST of the ENGINE's
    /// own allocation ceiling.
    ///
    /// The reading is the greatest taken of the run ([`Self::sample_memory`], taken at the
    /// engine's every check while whatever the run had allocated was still held), so it is
    /// evidence of this process's own and not something the guest said. It is read where the
    /// engine's refusal of an allocation has to be told apart from a guest raising the same
    /// value itself ([`read_completion`]): a run the engine refused memory to had that whole
    /// ceiling allocated an instant earlier, while a run that merely raised something holds
    /// what it happened to hold. HALF of it is this emulator's own margin between the two —
    /// the reading is taken from the pages the run's thread faulted in and what this process
    /// holds ([`Held`]), which is what the engine's allocations OCCUPY rather than the bytes it
    /// accounted for them, so the two figures do not meet exactly.
    fn held_most_of_its_ceiling(&self) -> bool {
        self.engine_memory_bytes > 0
            && self.max_memory_bytes().saturating_mul(2) >= self.engine_memory_bytes
    }

    /// WHICH end a run the ENGINE refused an allocation to has come to.
    ///
    /// The engine's ceiling is the narrower of two real limits ([`engine_heap_bytes`]): the
    /// memory the SANDBOX gives the function, and the old-generation size the function's own
    /// `NODE_OPTIONS` asked for. A refusal under the sandbox's own figure is the run holding
    /// more memory than the function was given, which is the out-of-memory kill; a refusal under
    /// a figure the FUNCTION narrowed is the runtime unable to grow its own heap, which ABORTS
    /// the node process — so it is reported as the runtime that is gone, under the status a
    /// process ended by the abort signal is reported with ([`ABORT_EXIT_STATUS`]), rather than as
    /// a kill the sandbox performed.
    fn engine_ceiling_stop(&self) -> Stop {
        if self.memory_bytes > 0 && self.engine_memory_bytes < self.memory_bytes {
            return Stop::RuntimeExit {
                status: ABORT_EXIT_STATUS,
            };
        }
        Stop::Memory
    }

    /// Whether the run has grown past its own ceiling, sampled from OUTSIDE the guest: the
    /// pages this run's thread has faulted in since the host marked the run's own start
    /// ([`Self::measure_memory_from_here`]), against the memory the function is configured
    /// with.
    ///
    /// The HOST's own reading, taken where the host stands between two stretches of the run's
    /// work: a run holding more than its function may is stopped on evidence of this process's
    /// own, beside the engine's own refusal of the allocation that would exceed its ceiling
    /// ([`memory_exhausted`]). The same reading, taken the same way, is what bounds a run of
    /// the other engine this emulator embeds ([`super::python`]).
    fn past_run_ceiling(&self) -> bool {
        self.memory_bytes > 0 && self.held.sample() > self.memory_bytes
    }

    /// Begin STANDING THE ENVIRONMENT UP: from here the deadline is the span this emulator
    /// may spend on that work ([`super::ENVIRONMENT_BUILD_SPAN`]) and not a span of the run's
    /// own, because none of the function's code has been read yet — building the engine,
    /// bounding it and evaluating this emulator's own runtime is this process's work on
    /// whatever host it is running on, and the function's `Timeout` and the span an
    /// initialization is allowed bound the GUEST's doing instead.
    ///
    /// Called by the HOST, before the engine is built ([`evaluate`]), and reachable from no
    /// guest code.
    fn begin_provisioning(&self) {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + super::ENVIRONMENT_BUILD_SPAN;
    }

    /// Begin the INIT phase: the span an initialization is allowed runs from HERE — the
    /// instant the engine is standing with this emulator's own runtime on it and nothing of
    /// the run's own code has been read — so what the deadline measures is the load of the
    /// handler's module and the module-level code of the package rather than the environment
    /// this emulator built to read them in.
    ///
    /// The same instant the run's memory baseline is taken at
    /// ([`Self::measure_memory_from_here`]), and for the same reason: a span this process
    /// spent on its own engine is no more the run's doing than a page that engine faulted in.
    ///
    /// Called by the HOST, from the one place that knows the engine is standing
    /// ([`evaluate`]), and reachable from no guest code.
    fn begin_initialization(&self) {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + super::INIT_PHASE_HOST_SPAN.saturating_add(self.host_span());
    }

    /// Begin the INVOKE phase: the handler's deadline runs from HERE, so what the bounds
    /// measure is the handler's own work rather than the execution environment this
    /// emulator built to run it in — the engine, the runtime and the load of the handler's
    /// own module, none of which the function's `Timeout` bounds. Answers when that
    /// deadline falls, in milliseconds since the epoch, which is what the handler is told
    /// it has left.
    ///
    /// ONE-SHOT: the invoke phase of a run begins once. A second call answers the same
    /// deadline and moves nothing, so reaching this again cannot extend a deadline that is
    /// already running.
    fn start(&self) -> i64 {
        if self.spending.swap(true, Ordering::SeqCst) {
            return self.deadline_epoch_ms.load(Ordering::Relaxed);
        }
        // The PROCESSOR baseline of the handler's phase, taken HERE — on the run's own thread,
        // at the instant the phase begins — rather than whenever the engine next interrupts the
        // run: every later reading is a span measured against it, so a handler that asks what it
        // has spent is answered with the work it really did, however few times the engine has
        // interrupted it ([`Processor`]).
        self.processor.sample();
        // How long the INITIALIZATION took, measured from the instant these bounds were
        // taken to the instant the handler's own phase begins.
        self.init_micros.store(
            u64::try_from(self.built.elapsed().as_micros()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + self.host_span();
        // What the handler is TOLD it has left is a host wall-clock instant rather than a
        // bound: the bound is the deadline above, which this run's own clock is read for.
        let epoch_ms = super::epoch_millis(SystemTime::now() + self.wall_clock);
        self.deadline_epoch_ms.store(epoch_ms, Ordering::Relaxed);
        epoch_ms
    }

    /// How long the INITIALIZATION of this run's execution environment took, or `None` for a
    /// run whose handler phase never began — an initialization that failed, which is not an
    /// initialization the run reports a span for.
    fn init_duration(&self) -> Option<Duration> {
        self.spending
            .load(Ordering::SeqCst)
            .then(|| Duration::from_micros(self.init_micros.load(Ordering::Relaxed)))
    }

    /// When the run must be over.
    fn deadline(&self) -> Instant {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The span of THIS HOST's own time the run may be held for: the span its function's
    /// `Timeout` allows it, held to the floor this emulator's own running of the handler's code
    /// is allowed and to the most of this host one run may take ([`Clock::host_span`]).
    fn host_span(&self) -> Duration {
        self.clock.host_span(self.wall_clock)
    }

    /// Count `span` as host time this run spent WAITING for a timer of its own to come due
    /// ([`Self::spent_against_the_timeout`]).
    ///
    /// The host states the span it waited; no guest code reaches this, and a wait is bounded
    /// by what the run has left before it is taken ([`run_until_settled`]).
    fn waited(&self, span: Duration) {
        self.waiting.fetch_add(
            u64::try_from(span.as_nanos()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    /// Answer the engine's question of whether this run should stop: `None` to carry on,
    /// `Some(stop)` for the bound that is now breached.
    fn step(&self) -> Option<Stop> {
        if let Some(stop) = self.stopped() {
            return Some(stop);
        }
        let left = self.checks.fetch_sub(1, Ordering::Relaxed);
        if left == 0 {
            return Some(self.breach(Stop::Steps));
        }
        // What the HANDLER's own work has spent of the processor, taken HERE because this is the
        // run's own thread ([`Processor`]) — every so many checks, because the figure is a span
        // and not a count, and every bound judged on it is read from what this publishes.
        // What the HANDLER's own work has spent of the processor, taken HERE because this is the
        // run's own thread ([`Processor`]). Its BASELINE is taken as the handler's own phase
        // begins ([`Self::start`]), so the figure covers the whole of that phase; a reading after
        // it is taken only once the phase could have spent the span its `Timeout` allows
        // ([`Self::work_could_be_spent`]) and then every so many checks, so a handler that
        // answers inside its span costs this host no reading of its own here.
        if self.clock.charges_processor_time()
            && self.spending.load(Ordering::SeqCst)
            && (!self.processor.measured()
                || (left.is_multiple_of(PROCESSOR_SAMPLE_EVENTS) && self.work_could_be_spent()))
        {
            self.processor.sample();
        }
        // The HOST time one run may take, which a clock the host drives states beside its own
        // ([`Clock::within`]) and which is read from this host's own clock whatever this run's
        // deadline is read against.
        if self.clock.past_host_ceiling() {
            return Some(self.breach(Stop::HostCeiling));
        }
        if self.clock.now() >= self.deadline() || self.past_the_configured_timeout() {
            return Some(self.breach(self.deadline_stop()));
        }
        // What the run HOLDS, sampled at the engine's own check: the figure the run is
        // reported to have used is the greatest of these readings.
        self.sample_memory();
        None
    }

    /// Latch `stop` as the run's answer and report it.
    fn breach(&self, stop: Stop) -> Stop {
        let mut latched = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let already = *latched.get_or_insert(stop);
        self.breached.store(true, Ordering::Relaxed);
        already
    }

    /// The bound this run breached, if it breached one.
    #[must_use]
    pub fn stopped(&self) -> Option<Stop> {
        if !self.breached.load(Ordering::Relaxed) {
            return None;
        }
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long the run has left.
    fn remaining(&self) -> Duration {
        self.deadline().saturating_duration_since(self.clock.now())
    }

    /// Take a reading of the PROCESSOR time this run's own thread has been given, so the next
    /// question about it is answered from a current one.
    fn sample_processor(&self) {
        self.processor.sample();
    }

    /// How much processor time this run's own code has taken, in MICROSECONDS, as of the last
    /// reading ([`Self::sample_processor`]) — the figure a program reads as the CPU time its own
    /// process has spent.
    fn processor_micros(&self) -> u128 {
        self.processor.spent().as_micros()
    }

    /// How much of the span its `Timeout` allows the handler this run has spent: the waits its
    /// own timers asked for ([`Self::waited`]), the span the invocations it waited for took
    /// ([`Self::closing_a_nested_invocation`]) — which a caller spends of its own span on AWS
    /// as much as its own work does — and the PROCESSOR time its code has taken past what this
    /// emulator's own running of it is allowed ([`super::INTERPRETATION_HOST_FLOOR`]).
    ///
    /// So the span is the HANDLER's own doing: a handler that waits past it runs out of it
    /// exactly as it does on AWS, while one whose own work is bounded is not reported to have
    /// run past it because this host was slow or loaded — the wall clock of a run also passes
    /// while every other run of this process is the one being scheduled, so the work is read
    /// from the processor time the run's own thread was given ([`Self::processor`]). A run
    /// DRIVEN against a clock of the host's own is charged the span that clock passed instead
    /// ([`Clock::charges_processor_time`]), because such readings are the run's own doings
    /// already.
    fn spent_against_the_timeout(&self) -> Duration {        let waited = Duration::from_nanos(self.waiting.load(Ordering::Relaxed));
        let worked = if self.clock.charges_processor_time() {
            self.processor.spent()
        } else {
            self.host_span()
                .saturating_sub(self.remaining())
                .saturating_sub(waited)
        };
        worked
            .saturating_sub(self.clock.interpretation_allowance(self.wall_clock))
            .saturating_add(waited)
            .saturating_add(Duration::from_nanos(
                self.nested_invocations.load(Ordering::Relaxed),
            ))
    }

    /// Whether the handler has had the whole span its function's `Timeout` allows it, which is
    /// what a run reported to have run past its timeout ran past.
    ///
    /// Read beside the run's own deadline, because the two are not the same instant: the host
    /// holds a run for at least the floor its code may be run inside
    /// ([`super::INTERPRETATION_HOST_FLOOR`]), while the span itself is spent by what the
    /// handler does — so a handler that waits out its whole span is stopped when it has,
    /// rather than when this host's own allowance is also gone.
    fn past_the_configured_timeout(&self) -> bool {
        self.spent_against_the_timeout() >= self.wall_clock
    }

    /// Whether the WORK this phase has done could already have spent the span its `Timeout`
    /// allows it — whether the processor time its thread was given is worth reading at all.
    ///
    /// The processor time a thread is given never exceeds the span it has been running for, and
    /// what a WAIT costs the span it costs whether this host waited it out or not, so a phase
    /// that has lasted less than its own span plus the allowance this emulator's own running of
    /// the handler's code is given cannot have spent that span on work — however fast the host
    /// is. Below that there is nothing a reading could decide, so none is taken
    /// ([`Processor`]); past it the run is read often enough to be stopped on the span it
    /// really outlasted.
    fn work_could_be_spent(&self) -> bool {
        let elapsed = self.host_span().saturating_sub(self.remaining());
        elapsed
            >= self
                .clock
                .interpretation_allowance(self.wall_clock)
                .saturating_add(self.wall_clock)
    }

    /// How long ONE nested INVOCATION the guest is making may be held for: what the function's
    /// own `Timeout` has left, which is what bounds such a call on AWS — and not what this run
    /// has left of this host's ceiling on one run, because the host time the call takes is the
    /// invoked run's and bounded there ([`Self::opening_a_nested_invocation`]).
    fn remaining_for_a_nested_invocation(&self) -> Duration {
        self.wall_clock
            .saturating_sub(self.spent_against_the_timeout())
    }

    /// Hold this run's deadline open for a nested INVOCATION it is about to make and wait for,
    /// which it may be held inside for `granted`.
    ///
    /// A handler that invokes a Lambda function synchronously is BLOCKED while that function
    /// runs, and the host time the wait takes is spent by the INVOKED run, which this emulator
    /// bounds on its own ceiling and in its own concurrency slot: charging it to this run's
    /// ceiling too would spend one span of host time twice, and would give up on a chain of
    /// legitimately bounded invocations before the depth that bounds such a chain is reached
    /// ([`super::nested_invocation`]).
    ///
    /// The deadline moves BEFORE the call is made, so nothing reading this run's bounds while
    /// it waits reads a deadline the wait has not been credited to yet. What the handler is
    /// TOLD it has left does not move — an invocation's own span runs down while it waits for
    /// the one it called, exactly as it does on AWS.
    fn opening_a_nested_invocation(&self, granted: Duration) {
        let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
        *deadline += granted;
    }

    /// Settle the grant [`Self::opening_a_nested_invocation`] held open: the span the call
    /// really took is charged to the function's own `Timeout`, and the rest of the grant is
    /// given back.
    fn closing_a_nested_invocation(&self, granted: Duration, spent: Duration) {
        {
            let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
            *deadline -= granted.saturating_sub(spent.min(granted));
        }
        self.nested_invocations.fetch_add(
            u64::try_from(spent.as_nanos()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    /// WHICH bound ended a run whose deadline has fallen
    /// ([`super::stop_at_a_fallen_deadline`]): the function's own `Timeout` for a run that
    /// really had the whole span its configuration allows it, and the most of this host's time
    /// one run may take ([`Self::host_span`]) for one this emulator gave up on sooner.
    ///
    /// Read the same way in BOTH phases of the run. An initialization is judged against the
    /// span that phase is allowed beside the function's `Timeout` ([`super::INIT_PHASE_LIMIT`]),
    /// with that `Timeout` held to the most of this host one run may take, so a run stopped
    /// while it is still initializing had the two spans its configuration asks for only when
    /// that clamp withheld nothing — and is otherwise one this emulator gave up on for host
    /// time rather than one that outlasted a span it never reached.
    fn deadline_stop(&self) -> Stop {
        super::stop_at_a_fallen_deadline(self.spent_against_the_timeout(), self.wall_clock)
    }
}

#[cfg(test)]
mod tests;
