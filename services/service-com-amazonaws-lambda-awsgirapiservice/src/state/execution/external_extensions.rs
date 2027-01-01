// SPDX-License-Identifier: CC0-1.0

//! The EXTERNAL EXTENSIONS of an execution environment: the programs a layer ships under
//! `extensions/`, started by the initialization of the environment and driven through the
//! Extensions API for as long as the invocation lasts.
//!
//! # The rule
//!
//! "Lambda extracts the layer contents into the `/opt` directory" and an external extension is
//! "an executable in the `/opt/extensions` directory" that the platform STARTS during the
//! initialization of the execution environment, before the handler is reached. Such a program
//! registers itself with the environment ([`super::runtime_api::extensions`]), is handed the
//! `INVOKE` event of each invocation that environment serves, does its own work BESIDE the
//! handler, and takes its next event — which is how the platform learns it is done with the
//! invocation. The span between the handler's response and the last such extension finishing is
//! the POST-RUNTIME phase of the invocation, the one quantity about an environment with an
//! extension that an environment without one has none of
//! ([`Extensions::post_invoke`]).
//!
//! So an environment whose layers ship no such program runs no extension, and nothing of that
//! phase exists for it. Nothing here is reported for a program that was not run.
//!
//! # What runs the program
//!
//! The engine of the language the program is written for, which is what the environment really
//! has:
//!
//! * a program of the environment's own SHELL — the one bounded, in-process POSIX shell session
//!   this workspace performs caller-supplied shell programs with
//!   ([`::service_common::posix_shell_session`], which the program that starts the runtime is
//!   performed by too, [`super::exec_wrapper`]) — over a tree holding the TEXT files the
//!   deployment package and the function's layers ship, at the two directories a managed runtime
//!   mounts them at. The one program that tree does not hold is the HTTP client an extension
//!   addresses the Extensions API with, which is the environment's own ([`client`]);
//! * a program of the environment's own INTERPRETER, for one whose interpreter line names it:
//!   the very interpreter this emulator runs a `python3.x` handler in, running the program as
//!   the MAIN module it is ([`python_program`]).
//!
//! Each program runs on a THREAD of its own, because an extension OUTLIVES the call that
//! started it: it runs beside the handler for the whole invocation. A program written for an
//! interpreter this emulator has no engine for — a native program a layer ships — is one
//! nothing starts, and nothing about a run of it is reported.
//!
//! # The event pump
//!
//! The lifecycle events of the environment, in the order the platform publishes them, and what
//! each extension has taken of them ([`Pump`]). An extension's poll for its next event WAITS
//! until one it has not taken is published, which is what a long poll for an event does, and
//! polling for the event AFTER one is what says the extension is done with that one. So the
//! platform reads "every extension has finished this invocation" off the pump rather than off a
//! span anyone guessed. It is the seam the Extensions API of the environment's own sandbox is
//! answered from ([`super::runtime_api::ExtensionEvents`]), so an extension reaches it whichever
//! engine performs the program.

use ::std::collections::BTreeMap;
use ::std::sync::{Arc, Condvar, Mutex, PoisonError};
use ::std::time::{Duration, Instant};

use ::serde_json::{json, Value};
use ::service_common::posix_shell_session::{command_base_name, script_interpreter};

use super::outcome::Budget;
use super::package::{text_entries_within, PackageModule, ReadBudget, MAX_PACKAGE_ENTRIES};
use super::runtime_api::{ExtensionEvents, Sandbox};
use super::AwsAccess;

mod client;
mod python_program;
mod shell_program;

/// The directory of a LAYER whose entries are external extensions, as the archive holds them:
/// the one mounted at `/opt/extensions`, which is where the platform looks for them.
const EXTENSIONS_DIRECTORY: &str = "extensions";

/// Where those programs are in the execution environment, which is the path each is started
/// under — and therefore what `$0` is worth inside one.
const EXTENSIONS_ROOT: &str = "/opt/extensions";

/// How many extension programs ONE execution environment starts.
///
/// THE EMULATOR's own figure: each program is performed on a thread of its own for the whole
/// invocation, so what an environment costs is bounded here. Far above the one or two
/// extensions a function really ships, and far below what this host keeps threads for.
const MAX_EXTENSIONS: usize = 8;

/// How many bytes of program one extension may be read out of.
const MAX_EXTENSION_PROGRAM_BYTES: usize = 64 * 1024;

/// How long the INITIALIZATION of an execution environment waits for the extensions it started
/// to register.
///
/// An extension registers "during the Init phase", so the phase is not over until each program
/// that was started has registered or ended. THE EMULATOR's own ceiling on that wait: a program
/// of this process registers in milliseconds, so this is patience for a loaded host rather than
/// a span anything counts on, and an extension that never registers holds the initialization no
/// longer than this.
const REGISTRATION_CEILING: Duration = Duration::from_secs(5);

/// How long the POST-RUNTIME phase of one invocation may last: the span the platform waits,
/// after the handler's response, for every extension of the environment to finish the
/// invocation.
///
/// THE EMULATOR's own ceiling, for the reason [`REGISTRATION_CEILING`] is one: what the phase
/// really took is the span this measures ([`Extensions::post_invoke`]), and this is only how
/// long an extension that never comes back holds the invocation. It allows for an extension
/// whose own program is still coming up — the environment of an interpreted extension is built
/// while the handler runs ([`python_program`]) — and is far below the span a handler itself may
/// run for.
const POST_INVOKE_CEILING: Duration = Duration::from_secs(20);

/// How long the environment's SHUTDOWN waits for the extensions it dispatched that event to.
///
/// "Each extension needs to complete and exit before the shutdown ends": the same kind of
/// ceiling as the two above, bounding how long an extension that does not exit holds this
/// process rather than stating a span anything counts on.
const SHUTDOWN_CEILING: Duration = Duration::from_secs(2);

/// How long between two looks while the platform waits for the extensions of an invocation.
const LOOK_AGAIN: Duration = Duration::from_millis(2);

/// How long ONE poll for the environment's next lifecycle event waits before the extension that
/// made it is answered with none.
///
/// An extension's poll is a LONG POLL — it is answered when the environment has an event for it,
/// which for the `INVOKE` event of the invocation in flight is at once — and THE EMULATOR's
/// ceiling on one is this: far above the span an event of this process takes to arrive, and
/// short enough that a program left polling after the environment has gone ends rather than
/// holding a thread of this host.
const EVENT_POLL_CEILING: Duration = Duration::from_secs(5);

/// The event the platform publishes for each invocation the environment serves, and the one it
/// publishes when the environment is going away, as the Extensions API names them.
const INVOKE_EVENT: &str = "INVOKE";
/// See [`INVOKE_EVENT`].
const SHUTDOWN_EVENT: &str = "SHUTDOWN";

/// The reason a SHUTDOWN event states for an environment the platform is taking down after the
/// work it had: "SPINDOWN – normal shutdown".
const SHUTDOWN_REASON: &str = "SPINDOWN";

/// WHICH engine performs one extension program, read off the program itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Engine {
    /// The execution environment's own SHELL ([`shell_program`]): a program whose interpreter
    /// line names that shell, or that names no interpreter at all.
    Shell,
    /// The environment's own PYTHON interpreter ([`python_program`]): a program whose
    /// interpreter line names it, which is the interpreter this emulator runs a `python3.x`
    /// handler in.
    Python,
}

/// The interpreters a program's own first line may name, by the engine that performs one.
///
/// The SHELL's names are the workspace's own list of them
/// ([`::service_common::posix_shell_session::NESTED_SHELL_NAMES`]); the names the environment's
/// own PYTHON interpreter is reached by are the ones its installation really carries it under,
/// read off the function's `Runtime` identifier rather than enumerated here
/// ([`super::python_release::interpreter_names_of`]) — so a program naming another release, or
/// naming an interpreter in an environment that has none, is a program nothing starts.
fn python_interpreters(runtime: Option<&str>) -> Vec<String> {
    runtime
        .and_then(super::python_release::interpreter_names_of)
        .unwrap_or_default()
}

/// WHICH engine performs `source`, and `None` for a program no engine here performs — a native
/// program a layer ships, or one written for an interpreter this environment does not have.
///
/// A program's own interpreter line is what says which program runs it, exactly as it does for
/// the program that starts the runtime ([`super::exec_wrapper`]) and for a child a handler
/// starts ([`super::guest_child_process`]). A file with no such line is a program the
/// environment's shell runs, which is what a shell does with a file it could not execute itself.
fn engine_for(source: &str, interpreters: &[String]) -> Option<Engine> {
    let Some(interpreter) = script_interpreter(source) else {
        return Some(Engine::Shell);
    };
    let named = command_base_name(&interpreter);
    if ::service_common::posix_shell_session::NESTED_SHELL_NAMES.contains(&named) {
        return Some(Engine::Shell);
    }
    // An interpreter reached through the environment's own resolver (`/usr/bin/env python3`)
    // is named by the OPERAND of that program rather than by the program itself.
    let named = if named == ENVIRONMENT_RESOLVER {
        interpreter
            .split_whitespace()
            .nth(1)
            .map(command_base_name)
            .unwrap_or_default()
    } else {
        named
    };
    if interpreters.iter().any(|held| held == named) {
        return Some(Engine::Python);
    }
    if ::service_common::posix_shell_session::NESTED_SHELL_NAMES.contains(&named) {
        return Some(Engine::Shell);
    }
    None
}

/// The program that runs another one under the environment's own search path, which an
/// interpreter line names the interpreter through: `#!/usr/bin/env python3`.
const ENVIRONMENT_RESOLVER: &str = "env";

/// ONE extension program the deployment's layers ship.
#[derive(Debug, Clone)]
pub(super) struct Program {
    /// The file's own name, which is the name the extension registers under ("the full file
    /// name of the extension").
    name: String,
    /// Its text, as the layer ships it.
    source: String,
    /// Which engine of the environment performs it.
    engine: Engine,
}

/// Every external extension the function's layers ship that this emulator can PERFORM, in the
/// order the layers are mounted.
///
/// An entry directly under the layer's own `extensions/` directory is such a program: "to
/// register an extension, add it to the `extensions` directory of a layer". A directory entry,
/// an entry deeper in the tree, an entry whose bytes are no text this emulator can read and a
/// program written for an interpreter this environment does not have (`interpreters`, the names
/// its own interpreter is reached by) are none — each being a program this emulator does not
/// start, and about which nothing of a run is therefore reported.
fn programs_in(layer_zips: &[Arc<Vec<u8>>], interpreters: &[String]) -> Vec<Program> {
    let mut budget = ReadBudget {
        entries: MAX_PACKAGE_ENTRIES,
        bytes: MAX_EXTENSION_PROGRAM_BYTES as u64 * MAX_EXTENSIONS as u64,
    };
    let mut programs: Vec<Program> = Vec::new();
    for archive in layer_zips {
        let Ok(entries) = text_entries_within(Some(archive.as_slice()), &mut budget) else {
            // A layer this emulator holds no readable bytes for ships nothing, exactly as a
            // mount of it holds nothing.
            continue;
        };
        for entry in entries {
            let Some(name) = extension_name(&entry.path) else {
                continue;
            };
            let Some(engine) = engine_for(&entry.source, interpreters) else {
                ::tracing::debug!(
                    extension = %name,
                    "an external extension of this function is a program this emulator has no \
                     engine for, so the execution environment starts none for it"
                );
                continue;
            };
            if programs.len() >= MAX_EXTENSIONS {
                return programs;
            }
            programs.push(Program {
                name,
                source: entry.source,
                engine,
            });
        }
    }
    programs
}

/// The extension `path` names inside a layer archive, and `None` for an entry that is no
/// external extension: one outside that directory, the directory itself, or one deeper in it.
///
/// The path is read as the archive holds it, with the leading `./` an archive written from a
/// directory walk carries taken off — one entry under that directory either way.
fn extension_name(path: &str) -> Option<String> {
    let path = path.trim_start_matches("./").trim_start_matches('/');
    let rest = path.strip_prefix(&format!("{EXTENSIONS_DIRECTORY}/"))?;
    let name = rest.trim();
    (!name.is_empty() && !name.contains('/')).then(|| name.to_string())
}

/// What one extension program is performed WITH: everything of the invocation its engine needs,
/// read off that invocation before the run of the handler begins.
#[derive(Debug, Clone)]
pub(super) struct Context {
    /// The environment the initialization composed, which is where an extension reads the
    /// address of the runtime API from.
    pub environment: BTreeMap<String, String>,
    /// The TEXT files the deployment and its layers ship, by the absolute path the execution
    /// environment holds each at: the tree a program of the environment's shell runs over.
    pub files: BTreeMap<String, String>,
    /// The MODULES of the same mounts, as the environment's own interpreter resolves them: what
    /// a program of that interpreter imports beside the standard library.
    pub modules: Vec<PackageModule>,
    /// The instruction set architecture the environment runs on.
    pub architecture: String,
    /// The invocation this environment is serving, and the ARN it addressed.
    pub request_id: String,
    /// See [`Context::request_id`].
    pub invoked_function_arn: String,
    /// What a program of this environment may spend, which is what the invocation itself may.
    pub budget: Budget,
    /// The `/tmp` of this execution environment, which every program of it reads and writes
    /// ([`super::environment_ephemeral`]): an extension's own files there are the
    /// environment's, so the handler beside it finds what the extension left.
    pub ephemeral: Arc<super::environment_ephemeral::EphemeralFiles>,
    /// How a program of this environment reaches the rest of this emulator — the runtime API of
    /// its own sandbox among it ([`super::guest_http`]) — and `None` for an invocation with no
    /// such seam.
    pub aws: Option<AwsAccess>,
}

/// The extensions one execution environment RUNS, held by the invocation being served in it.
#[derive(Debug)]
pub(super) struct Extensions {
    /// The lifecycle events of this environment and what each extension has taken of them.
    pump: Arc<Pump>,
    /// The programs this environment is to START, taken by [`Extensions::start`].
    programs: Mutex<Vec<Program>>,
}

impl Extensions {
    /// The extensions of the execution environment of an invocation that mounts `layer_zips` and
    /// is configured with `runtime` — and `None` for an environment that runs none at all.
    ///
    /// An extension of an environment is a PROGRAM its layers ship under `extensions/` that this
    /// emulator can perform ([`programs_in`]): which engine performs one is read off the
    /// program's own interpreter line against the interpreters THIS environment has, which is
    /// what the function's `Runtime` names. An environment whose layers ship none runs no
    /// extension: nothing is started for it and nothing of an extension phase is reported.
    ///
    /// The archives are read by synchronous work, so the read happens on a blocking thread of
    /// the runtime rather than on the worker this invocation is served on.
    pub(super) async fn of(
        layer_zips: Vec<Arc<Vec<u8>>>,
        runtime: Option<&str>,
    ) -> Option<Arc<Self>> {
        if layer_zips.is_empty() {
            return None;
        }
        let interpreters = python_interpreters(runtime);
        let read = ::tokio::task::spawn_blocking(move || programs_in(&layer_zips, &interpreters))
            .await
            .unwrap_or_default();
        if read.is_empty() {
            return None;
        }
        let names: Vec<String> = read.iter().map(|program| program.name.clone()).collect();
        Some(Arc::new(Self {
            pump: Arc::new(Pump::holding(&names)),
            programs: Mutex::new(read),
        }))
    }

    /// The seam the Extensions API of this environment's sandbox is answered from: the lifecycle
    /// events of the environment ([`super::runtime_api::ExtensionEvents`]).
    pub(super) fn events(&self) -> Arc<dyn ExtensionEvents> {
        Arc::clone(&self.pump) as Arc<dyn ExtensionEvents>
    }

    /// START the extension programs of this environment, each on a thread of its own, performed
    /// by the engine of the language it is written for, over `context` — everything of the
    /// invocation its engine needs ([`Context`]).
    pub(super) fn start(&self, sandbox: &Sandbox, context: &Context) {
        let programs = ::std::mem::take(
            &mut *self
                .programs
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for (index, program) in programs.into_iter().enumerate() {
            let pump = Arc::clone(&self.pump);
            let sandbox = sandbox.clone();
            let context = context.clone();
            let started = ::std::thread::Builder::new()
                .name("lambda-extension".to_string())
                .stack_size(shell_program::MAX_EXTENSION_STACK_BYTES)
                .spawn(move || {
                    let ended = Ending {
                        pump: Arc::clone(&pump),
                        index,
                    };
                    performed(&program, &sandbox, &context);
                    drop(ended);
                });
            if started.is_err() {
                // The thread could not be started, so that program is not running: it is
                // reported as one that has ended rather than waited for.
                self.pump.program_ended(index);
            }
        }
    }

    /// Wait for the extensions this environment started to REGISTER, which is what the
    /// initialization of the environment waits for ([`REGISTRATION_CEILING`]).
    pub(super) async fn initialized(&self) {
        self.waited_for(Pump::every_program_registered, REGISTRATION_CEILING)
            .await;
    }

    /// Publish the `INVOKE` event of this invocation, which is what the platform hands every
    /// registered extension when the invocation begins.
    ///
    /// `deadline_ms` is when the invocation's own budget runs out, in milliseconds since the
    /// epoch, and `tracing` the invocation's tracing header where it carries one.
    pub(super) fn invoked(
        &self,
        request_id: &str,
        invoked_function_arn: &str,
        deadline_ms: i64,
        tracing: Option<&str>,
    ) {
        let mut event = json!({
            "eventType": INVOKE_EVENT,
            "deadlineMs": deadline_ms,
            "requestId": request_id,
            "invokedFunctionArn": invoked_function_arn,
        });
        if let (Some(header), Some(members)) = (tracing, event.as_object_mut()) {
            members.insert(
                "tracing".to_string(),
                json!({ "type": "X-Amzn-Trace-Id", "value": header }),
            );
        }
        self.pump.publish(&event);
    }

    /// Wait for every registered extension to FINISH this invocation, and answer how long the
    /// POST-RUNTIME phase of it took.
    ///
    /// The phase is the span the environment spends running extension code AFTER the handler has
    /// answered. An extension runs BESIDE the handler — it is handed the invocation's event when
    /// the invocation begins, which is when the handler is called — so what is left of its own
    /// span once the handler has answered is the part of it the handler did not cover: the
    /// extension's span for this invocation, less the span the handler's own run took
    /// (`handler`).
    ///
    /// `None` where no extension of this environment registered at all: such an environment runs
    /// no extension, so it has no such phase and nothing is measured for it.
    pub(super) async fn post_invoke(&self, handler: Duration) -> Option<Duration> {
        // Every extension the environment STARTED is waited for, including one whose program is
        // still coming up: an extension that has not registered yet is one the invocation's own
        // event is still owed to, and the phase is not over until it has had it.
        self.waited_for(Pump::every_program_settled, POST_INVOKE_CEILING)
            .await;
        if !self.pump.any_program_registered() {
            return None;
        }
        Some(self.pump.longest_event_span().saturating_sub(handler))
    }

    /// Publish the `SHUTDOWN` event and wait for the extensions it was dispatched to, then
    /// CLOSE the pump: a poll made after it is answered by no event, which is what ends a
    /// program that keeps polling.
    pub(super) async fn shut_down(&self) {
        let deadline_ms = super::epoch_millis(::std::time::SystemTime::now() + SHUTDOWN_CEILING);
        self.pump.publish(&json!({
            "eventType": SHUTDOWN_EVENT,
            "shutdownReason": SHUTDOWN_REASON,
            "deadlineMs": deadline_ms,
        }));
        self.waited_for(Pump::every_program_idle, SHUTDOWN_CEILING)
            .await;
        self.pump.close();
    }

    /// Wait until `held` holds of the pump, or until `ceiling` has passed — a ceiling on
    /// PATIENCE, never a span anything here counts on.
    async fn waited_for(&self, held: impl Fn(&Pump) -> bool, ceiling: Duration) {
        let until = Instant::now() + ceiling;
        while !held(&self.pump) {
            if Instant::now() >= until {
                return;
            }
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// PERFORM one extension program, by the engine of the language it is written for.
fn performed(program: &Program, sandbox: &Sandbox, context: &Context) {
    match program.engine {
        Engine::Shell => shell_program::performed(program, sandbox, context),
        Engine::Python => python_program::performed(program, context),
    }
}

/// The mark one extension's thread leaves on the pump however it ends, so a program that
/// finished — or that unwound — is no longer one the platform waits for.
#[derive(Debug)]
struct Ending {
    /// The pump the program was running against.
    pump: Arc<Pump>,
    /// Which program it was.
    index: usize,
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.pump.program_ended(self.index);
    }
}

/// WHAT one extension of this environment has done with its lifecycle events.
#[derive(Debug)]
struct ProgramState {
    /// The name the program is at, which is the name an extension registers under ("the
    /// extension name has to match the file name").
    name: String,
    /// The identifier its registration minted, which its later requests name it by.
    identifier: Option<String>,
    /// How many of the published events it has TAKEN.
    taken: usize,
    /// Whether it is WAITING for its next event, which is what an extension that has finished
    /// the event before it does.
    idle: bool,
    /// Whether its program has ENDED, after which it takes no further event.
    ended: bool,
    /// When the event it is working on now was taken, for an extension that is working on one.
    taken_at: Option<Instant>,
    /// How long the LONGEST event it has finished took it: the span from taking that event to
    /// polling for the next one, which is the extension's own span for that event.
    longest_span: Duration,
}

impl ProgramState {
    /// The state of a program of the deployment this environment started, at `name`.
    fn performed(name: &str) -> Self {
        Self {
            name: name.to_string(),
            identifier: None,
            taken: 0,
            idle: false,
            ended: false,
            taken_at: None,
            longest_span: Duration::ZERO,
        }
    }

    /// Whether this extension has REGISTERED, which is what an identifier minted for it says.
    fn registered(&self) -> bool {
        self.identifier.is_some()
    }

    /// Close out the event this extension was working on, now that it is waiting for the next:
    /// the span it took is the extension's own for that event.
    fn finished_the_event(&mut self) {
        if let Some(taken_at) = self.taken_at.take() {
            self.longest_span = self.longest_span.max(taken_at.elapsed());
        }
    }
}

/// The lifecycle events of ONE execution environment and what each of its extensions has taken
/// of them.
#[derive(Debug)]
pub(super) struct Pump {
    /// The state behind the two things a poll waits on: the events published and the extensions.
    held: Mutex<Published>,
    /// Woken whenever an event is published, an extension takes one, or the pump closes.
    woken: Condvar,
}

/// What [`Pump`] holds.
#[derive(Debug)]
struct Published {
    /// The events the environment has published, in the order it published them.
    events: Vec<Value>,
    /// One entry per extension this environment runs.
    programs: Vec<ProgramState>,
    /// Whether the environment has gone: a poll made after it is answered by no event.
    closed: bool,
}

impl Pump {
    /// The pump of an environment running the extension programs `names` names.
    fn holding(names: &[String]) -> Self {
        Self {
            held: Mutex::new(Published {
                events: Vec::new(),
                programs: names.iter().map(|name| ProgramState::performed(name)).collect(),
                closed: false,
            }),
            woken: Condvar::new(),
        }
    }

    /// Publish one event of the environment, which every extension that has not taken it yet is
    /// then owed — including one that registers after it was published, because the events of
    /// an environment are the environment's rather than one poll's.
    fn publish(&self, event: &Value) {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .events
            .push(event.clone());
        self.woken.notify_all();
    }

    /// The next event the extension `identifier` names is owed, waiting up to `within` for one —
    /// `None` for a wait that ran out, for a pump that has closed, and for an identifier this
    /// environment registered nothing for.
    fn awaited(&self, identifier: &str, within: Duration) -> Option<Value> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let deadline = Instant::now() + within;
        loop {
            if held.closed {
                return None;
            }
            if let Some(event) = taken_from(&mut held, identifier) {
                drop(held);
                self.woken.notify_all();
                return Some(event);
            }
            waiting_in(&mut held, identifier);
            self.woken.notify_all();
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let (waited, _timed_out) = self
                .woken
                .wait_timeout(held, left)
                .unwrap_or_else(PoisonError::into_inner);
            held = waited;
        }
    }

    /// Record that the program `index` has ENDED.
    fn program_ended(&self, index: usize) {
        {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(program) = held.programs.get_mut(index) {
                // The event it was working on when it ended is one it finished by ending: an
                // extension that exits on the shutdown event has done its work on it.
                program.finished_the_event();
                program.ended = true;
                program.idle = false;
            }
        }
        self.woken.notify_all();
    }

    /// Whether every extension this environment runs has registered or ended, which is what the
    /// initialization of the environment waits for.
    fn every_program_registered(&self) -> bool {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .programs
            .iter()
            .all(|program| program.registered() || program.ended)
    }

    /// Whether any extension of this environment registered at all.
    fn any_program_registered(&self) -> bool {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .programs
            .iter()
            .any(ProgramState::registered)
    }

    /// Whether every registered extension has FINISHED the events published so far: it has taken
    /// each of them and is waiting for the next, or its program has ended.
    fn every_program_idle(&self) -> bool {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let published = held.events.len();
        held.programs.iter().all(|program| {
            program.ended || !program.registered() || (program.taken >= published && program.idle)
        })
    }

    /// Whether every extension this environment STARTED has SETTLED on the events published so
    /// far: it has registered, taken each of them and is waiting for the next, or its program has
    /// ended.
    ///
    /// It differs from [`Self::every_program_idle`] in what it says about an extension that has
    /// not registered YET: such an extension is one the events published so far are still owed
    /// to — its program is coming up — so it has not settled, and a platform waiting for the
    /// extensions of an invocation waits for it.
    fn every_program_settled(&self) -> bool {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let published = held.events.len();
        held.programs.iter().all(|program| {
            program.ended
                || (program.registered() && program.taken >= published && program.idle)
        })
    }

    /// The LONGEST span any extension of this environment took over one event of it, which for
    /// an invocation's own event is what the extensions of that invocation spent on it.
    fn longest_event_span(&self) -> Duration {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .programs
            .iter()
            .map(|program| program.longest_span)
            .max()
            .unwrap_or_default()
    }

    /// Close the pump: the environment has gone, so a poll made after it is answered by no
    /// event at all.
    fn close(&self) {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.woken.notify_all();
    }
}

/// TAKE the next event the extension `identifier` names is owed out of `held`, and `None` when
/// the environment has none for it yet.
fn taken_from(held: &mut Published, identifier: &str) -> Option<Value> {
    let program = held
        .programs
        .iter()
        .position(|program| program.identifier.as_deref() == Some(identifier))?;
    let taken = held.programs[program].taken;
    let event = held.events.get(taken).cloned()?;
    let state = &mut held.programs[program];
    state.taken = taken + 1;
    state.idle = false;
    state.taken_at = Some(Instant::now());
    Some(event)
}

/// Record that the extension `identifier` names is WAITING for its next event, which is what
/// says it has finished the one before it.
fn waiting_in(held: &mut Published, identifier: &str) {
    if let Some(program) = held
        .programs
        .iter_mut()
        .find(|program| program.identifier.as_deref() == Some(identifier))
    {
        program.finished_the_event();
        program.idle = true;
    }
}

impl ExtensionEvents for Pump {
    /// The registration of an extension of this environment: the program it is reaches the
    /// Extensions API under this identifier from now on, so the events the environment publishes
    /// are read against it.
    ///
    /// WHICH program registered is read off the NAME it registered under — "the extension name
    /// has to match the file name" — and, for a program that registered under another name, the
    /// first of them that has not registered yet: a program of this environment registered, and
    /// the environment runs no extension it did not start.
    fn registered(&self, name: &str, identifier: &str) {
        {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            let at = held
                .programs
                .iter()
                .position(|program| program.identifier.is_none() && program.name == name)
                .or_else(|| {
                    held.programs
                        .iter()
                        .position(|program| program.identifier.is_none())
                });
            if let Some(at) = at {
                let program = &mut held.programs[at];
                program.identifier = Some(identifier.to_string());
                program.idle = true;
            }
        }
        self.woken.notify_all();
    }

    fn awaiting(&self, identifier: &str) {
        {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            waiting_in(&mut held, identifier);
        }
        self.woken.notify_all();
    }

    fn taken_event(&self, identifier: &str) -> Option<String> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.closed {
            return None;
        }
        let event = taken_from(&mut held, identifier)?;
        drop(held);
        self.woken.notify_all();
        Some(event.to_string())
    }

    fn awaited_event(&self, identifier: &str, within: Duration) -> Option<String> {
        self.awaited(identifier, within)
            .map(|event| event.to_string())
    }
}

#[cfg(test)]
mod tests;
