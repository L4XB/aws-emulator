// SPDX-License-Identifier: CC0-1.0

//! Starting the RUNTIME of an execution environment THROUGH a program the deployment ships:
//! `AWS_LAMBDA_EXEC_WRAPPER`.
//!
//! # The rule
//!
//! "AWS_LAMBDA_EXEC_WRAPPER – The path to the wrapper script": when a function's environment
//! names a program there, the initialization of its execution environment does not start the
//! managed runtime itself — it starts THAT program, handing it the runtime's own command as
//! its operands, and the program starts the runtime (`exec "$@"`). So the environment the
//! runtime runs with is the environment that program gave it: a variable the wrapper exported
//! is a variable of the runtime, and therefore one the handler reads; and the command it
//! started the runtime with is the one the wrapper passed on. That is the whole point of the
//! hook — it is how a profiler, a tracer or an agent is injected into the runtime without
//! touching the function's own code.
//!
//! Two failures follow from the same fact, and both are the PLATFORM's rather than the
//! handler's, because the handler never runs:
//!
//! * a value naming a file the deployment does not hold is a program that cannot be executed
//!   at all, so no runtime is ever started and the invocation fails as the entrypoint that
//!   could not be started ([`INVALID_ENTRYPOINT`]);
//! * a wrapper that ends WITHOUT starting the runtime leaves the invocation with no runtime to
//!   answer it, which is the end the platform reports as a runtime that exited
//!   ([`super::Stop::RuntimeExit`]).
//!
//! # What runs the program
//!
//! The ONE bounded, in-process POSIX shell session this workspace performs caller-supplied
//! shell programs with ([`::service_common::posix_shell_session`], which the child a handler
//! starts is performed by too — [`super::guest_child_process`]). Nothing here starts a host
//! process and nothing opens a host path: the wrapper is read by that module's grammar and
//! performed over a tree held in this process's memory, seeded with the TEXT files the
//! deployment package and the function's layers ship — at the two directories a managed
//! runtime mounts them at, which is where a wrapper shipped in a layer really is — and sealed
//! read-only as those mounts are.
//!
//! The RUNTIME itself is the one program that tree does not hold: it is the environment's own
//! ([`runtime_command`]), so it is provided to that session as a program of the environment
//! ([`::service_common::posix_shell_session::EnvironmentPrograms`]) which, when the wrapper
//! starts it, records the environment and the operands it was started with and holds the
//! program that started it — the way a runtime that does not return holds the script that
//! exec'd it. Those recorded variables ARE the environment this invocation then runs with, so
//! nothing about the wrapper's effect is synthesised: a wrapper that exports nothing changes
//! nothing, and a wrapper that never reaches the runtime starts none.
//!
//! A wrapper whose own interpreter line names something other than the environment's shell —
//! a native program a layer ships — needs a capability this emulator does not have, and is
//! reported as that ([`Started::Unperformable`]) rather than as a run that happened.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ::service_common::posix_shell_session::{
    command_base_name, script_interpreter, shared, Bounds, EnvironmentPrograms, OutputLimits,
    ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams, SessionConfig, ShellSession,
    NESTED_SHELL_NAMES,
};
use ::service_common::posix_shell_volume::{resolved_path, ShellVolume, VolumeLimits};

use super::environment_ephemeral::{EphemeralFiles, EPHEMERAL_ROOT};
use super::outcome::Stop;
use super::package::{holds_entry, text_entries_within, PackageFault, ReadBudget, MAX_PACKAGE_ENTRIES};
use super::python::{LAYER_ROOT, TASK_ROOT};
use super::Engine;

/// The variable a function names the program the runtime is started through in.
pub const EXEC_WRAPPER_VARIABLE: &str = "AWS_LAMBDA_EXEC_WRAPPER";

/// The class the platform reports a run whose ENTRYPOINT could not be started under: the
/// program the environment was to start is not one that can be executed, so nothing of the
/// function ever ran.
pub(super) const INVALID_ENTRYPOINT: &str = "Runtime.InvalidEntrypoint";

/// What the platform states about such a program: the system call that could not start it,
/// naming the path as the variable named it, and why it could not — the diagnostic a failed
/// execution of a path nothing holds reports.
fn fork_exec_failure(named: &str) -> String {
    format!("fork/exec {named}: no such file or directory")
}

/// The runtime's own entry module, in the directory a managed runtime's environment publishes
/// as `LAMBDA_RUNTIME_DIR` (`super::runtime_environment`): the module the interpreter of a
/// `python3.x` runtime is started on, and the one a node runtime's own argument vector names
/// ([`super::node`]'s runtime sets `process.argv` to the interpreter and this module).
const PYTHON_RUNTIME_ENTRY: &str = "/var/runtime/bootstrap.py";

/// See [`PYTHON_RUNTIME_ENTRY`].
const NODE_RUNTIME_ENTRY: &str = "/var/runtime/index.mjs";

/// The interpreter of a managed node runtime's own language installation, which is the program
/// such an environment starts its runtime with ([`super::node`]'s `process.execPath`).
const NODE_INTERPRETER: &str = "/var/lang/bin/node";

/// How many commands the wrapper may perform, how long its program may be and how deeply it
/// may nest: the figures the other caller-supplied program of an execution environment is
/// performed under ([`super::guest_child_process`]), because a wrapper is the same kind of
/// program — a script the deployment ships, read in one piece.
const MAX_WRAPPER_COMMANDS: usize = 1_000;

/// See [`MAX_WRAPPER_COMMANDS`].
const MAX_WRAPPER_PROGRAM_BYTES: usize = 64 * 1024;

/// See [`MAX_WRAPPER_COMMANDS`].
const MAX_WRAPPER_PROGRAM_NESTING: usize = 256;

/// How many lines of each of the wrapper's streams are kept, and how many bytes one of them
/// carries: what it wrote goes to the log of the environment it is initializing, so it is kept
/// under the same shape of bound as a child's output.
const MAX_WRAPPER_OUTPUT_LINES: usize = 256;

/// See [`MAX_WRAPPER_OUTPUT_LINES`].
const MAX_WRAPPER_OUTPUT_LINE_BYTES: usize = 8 * 1024;

/// How many files the tree the wrapper runs over holds, and how many bytes they come to: the
/// TEXT entries of the deployment package and of the function's layers, which is what a
/// program of the deployment can be read out of, plus whatever the wrapper writes.
const MAX_WRAPPER_FILES: usize = 1_024;

/// See [`MAX_WRAPPER_FILES`].
const MAX_WRAPPER_TREE_BYTES: usize = 16 * 1024 * 1024;

/// The stack the thread the wrapper is performed on is given: far above what a program nesting
/// [`MAX_WRAPPER_PROGRAM_NESTING`] groups costs the grammar's recursive descent and the
/// session's own walk over what it parsed, so a program inside the bound is answered by the
/// bound rather than by the stack it ran on.
const MAX_WRAPPER_STACK_BYTES: usize = 16 * 1024 * 1024;

/// The device of the environment a program's output is thrown away by writing to, which every
/// sandbox has.
const NULL_DEVICE: &str = "/dev/null";


/// What the INITIALIZATION of an execution environment came to, for a function that names a
/// program its runtime is started through.
#[derive(Debug)]
pub(super) enum Started {
    /// The wrapper STARTED the runtime, and this is WHAT it started it with: the variables the
    /// session held at that moment, which are the ones the runtime — and so the handler — runs
    /// with, and the command it passed on.
    Runtime(Startup),
    /// NO runtime was started at all, so nothing of the function ran: the invocation is
    /// answered the platform's own document for that end.
    Nothing(NotStarted),
    /// The wrapper is a program this emulator cannot perform at all — one written for an
    /// interpreter it has no engine for — so nothing was run and nothing about a run is
    /// reported. The sentence says which program and which interpreter.
    Unperformable(String),
}

/// A run that never had a runtime: what the platform answers for it.
#[derive(Debug)]
pub(super) struct NotStarted {
    /// WHICH end the platform reports the run on, which is the class its answer and its log
    /// both state ([`super::stopped_class`]).
    pub stop: Stop,
    /// The sentence the platform states about it, in the frame every failure the sandbox
    /// reports an invocation with carries — `RequestId: <id> Error: <what happened>`.
    pub message: String,
}

/// Start the runtime of this invocation's execution environment, for a function whose
/// environment names a program to start it THROUGH — and `None` for one that names none, whose
/// runtime the initialization starts itself.
///
/// `environment` is the environment that initialization composed
/// ([`super::runtime_environment`]), `zip_bytes` and `layer_zips` the archives the environment
/// mounts, and `request_id` the invocation the failure of a start is reported against.
pub(super) fn start_the_runtime(
    engine: Engine,
    runtime: Option<&str>,
    environment: &BTreeMap<String, String>,
    zip_bytes: Option<&[u8]>,
    layer_zips: &[Arc<Vec<u8>>],
    request_id: &str,
    ephemeral: &EphemeralFiles,
) -> Option<Started> {
    let named = environment
        .get(EXEC_WRAPPER_VARIABLE)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())?;
    let files = deployment_files(zip_bytes, layer_zips);
    let path = at(TASK_ROOT, &named);
    let Some(program) = files.get(&path).cloned() else {
        // The deployment HOLDS a file there, and it is not text this environment's own shell
        // performs — a native program a layer ships, which needs a capability this emulator does
        // not have. Nothing ran, and nothing about a run is reported for it; it is NOT the file
        // that is not there, which is a different answer to the caller.
        if holds_entry(zip_bytes, &relative_to(TASK_ROOT, &path))
            || layer_zips.iter().any(|archive| {
                holds_entry(Some(archive.as_slice()), &relative_to(LAYER_ROOT, &path))
            })
        {
            return Some(Started::Unperformable(format!(
                "the program {named} this function names as its exec wrapper is not text the \
                 execution environment's own shell performs"
            )));
        }
        // The program the environment was told to start the runtime through is not one the
        // deployment holds at all, so the execution of it fails before anything of the function
        // runs.
        return Some(Started::Nothing(NotStarted {
            stop: Stop::Entrypoint,
            message: sandbox_frame(request_id, &fork_exec_failure(&named)),
        }));
    };
    // A file whose own interpreter line names something other than the environment's shell is
    // run by THAT interpreter, which is a capability this emulator does not have: nothing is
    // run for it and nothing about a run is reported, exactly as for a child of the handler
    // naming such a program ([`super::guest_child_process`]).
    if let Some(interpreter) = script_interpreter(&program) {
        if !NESTED_SHELL_NAMES.contains(&command_base_name(&interpreter)) {
            return Some(Started::Unperformable(format!(
                "a Lambda function in this emulator starts its runtime through a wrapper its \
                 execution environment's own shell performs, and {named} is run by {interpreter}"
            )));
        }
    }
    let command = runtime_command(engine, runtime);
    let recorded = Arc::new(Mutex::new(None));
    let programs: Arc<dyn EnvironmentPrograms> = Arc::new(ManagedRuntime {
        program: command.first().cloned().unwrap_or_default(),
        started: Arc::clone(&recorded),
    });
    // The wrapper is invoked the way the initialization invokes it: under its own path, with
    // the runtime's command as its operands, in the directory the function's own code is at.
    let mut arguments = vec![named.clone()];
    arguments.extend(command.iter().cloned());
    let session = ShellSession::in_volume(
        environment.clone(),
        wrapper_session_config(),
        deployment_volume(&files, &ephemeral.entries()),
    )
    .in_directory(TASK_ROOT)
    .with_arguments(arguments)
    .with_environment_programs(shared(&programs));
    // The program is performed, or it was not performed at all: a program this process could
    // not perform is NOT a function that names no wrapper — it named one, and nothing ran it —
    // so it is reported as the capability that failed rather than left to start the runtime
    // directly with an environment no wrapper composed.
    let Some(status) = performed(session, &program, ephemeral) else {
        return Some(Started::Unperformable(format!(
            "the program {named} this function names as its exec wrapper could not be performed \
             by this emulator at all, so no runtime was started"
        )));
    };
    // What the runtime was started with, when the wrapper started it: those variables are the
    // environment of the runtime, and so of the handler it goes on to run.
    if let Some(startup) = recorded.lock().ok().and_then(|held| held.clone()) {
        ::tracing::debug!(
            wrapper = %named,
            command = ?startup.command,
            "the runtime of this execution environment was started through the program the \
             function names, with the command that program passed on"
        );
        return Some(Started::Runtime(startup));
    }
    // The wrapper ended without ever starting the runtime, so this invocation has no runtime
    // to answer it: the platform states how that program ended.
    Some(Started::Nothing(NotStarted {
        stop: Stop::RuntimeExit {
            status: i64::from(status),
        },
        message: sandbox_frame(request_id, &super::runtime_exit_reason(i64::from(status))),
    }))
}

/// The frame every failure the SANDBOX reports an invocation with is stated in.
fn sandbox_frame(request_id: &str, detail: &str) -> String {
    format!("RequestId: {request_id} Error: {detail}")
}

/// The COMMAND the initialization of an execution environment of `engine` starts its runtime
/// with: the interpreter of the environment's own language installation, and the runtime's own
/// entry module — which is the command a wrapper is handed as its operands and passes on.
fn runtime_command(engine: Engine, runtime: Option<&str>) -> Vec<String> {
    match engine {
        Engine::Python => {
            let interpreter = runtime
                .and_then(super::python_release::interpreter_program)
                .unwrap_or_default();
            if interpreter.is_empty() {
                return Vec::new();
            }
            vec![interpreter, PYTHON_RUNTIME_ENTRY.to_string()]
        }
        Engine::Node => vec![
            NODE_INTERPRETER.to_string(),
            NODE_RUNTIME_ENTRY.to_string(),
        ],
    }
}

/// What the wrapper STARTED the runtime with.
#[derive(Debug, Clone)]
pub(super) struct Startup {
    /// The variables the session held when the runtime was started, which are the environment
    /// it was started with — and therefore the environment the handler reads.
    pub environment: BTreeMap<String, String>,
    /// The command it was started with, as the wrapper passed it on: the program in the first
    /// position and the operands after it.
    pub command: Vec<String>,
}

/// The MANAGED RUNTIME of the execution environment, as a program of that environment: the one
/// program the wrapper starts that the deployment's own files do not hold.
#[derive(Debug)]
struct ManagedRuntime {
    /// The program the runtime is started by ([`runtime_command`]).
    program: String,
    /// Where the start is recorded, shared with the caller that reads it back.
    started: Arc<Mutex<Option<Startup>>>,
}

impl ManagedRuntime {
    /// Whether `name` names this program: the path it is installed at, and the name it is
    /// reached by, which are one program.
    fn names_the_runtime(&self, name: &str) -> bool {
        !self.program.is_empty()
            && (name == self.program || command_base_name(name) == command_base_name(&self.program))
    }
}

impl EnvironmentPrograms for ManagedRuntime {
    fn run(
        &self,
        _name: &str,
        _arguments: &[String],
        _files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        // Every invocation of this program is answered by the form that carries the
        // ENVIRONMENT it was started with, which is the whole point of this catalog.
        None
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        _files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if !self.names_the_runtime(invocation.name) {
            return None;
        }
        if let Ok(mut held) = self.started.lock() {
            // The FIRST start is the one that holds the environment: the runtime does not
            // return, so nothing after it starts a second one.
            let mut command = vec![invocation.name.to_string()];
            command.extend(invocation.arguments.iter().cloned());
            held.get_or_insert(Startup {
                environment: invocation.environment.clone(),
                command,
            });
        }
        Some(ProgramStreams::default())
    }

    fn runs_on(&self, name: &str, _arguments: &[String]) -> bool {
        // A runtime does not return to the program that started it: it serves the environment
        // for as long as the environment stands, so nothing the wrapper wrote after starting it
        // is performed.
        self.names_the_runtime(name)
    }

    fn provides(&self, name: &str) -> bool {
        self.names_the_runtime(name)
    }
}

/// Perform `program` in `session` and answer the status it ended with — `None` for a program
/// this process could not perform at all.
///
/// The run happens on a THREAD of its own with a stack sized for the nesting bound the session
/// was constructed with ([`MAX_WRAPPER_STACK_BYTES`]), and inside
/// [`::std::panic::catch_unwind`] on that thread, exactly as a child of the handler is
/// performed ([`super::guest_child_process`]).
fn performed(
    mut session: ShellSession,
    program: &str,
    ephemeral: &EphemeralFiles,
) -> Option<i32> {
    let run = move || {
        // The wrapper is handed over in ONE piece, so the action it asked for on its own end is
        // performed when it ends ([`ShellSession::run_to_its_end`]).
        let status = session.run_to_its_end(program);
        // Whatever it left in the one writable directory of the environment is the
        // ENVIRONMENT's, so the handler the runtime goes on to run reads it
        // ([`super::environment_ephemeral`]).
        ephemeral.left_behind(session.volume());
        session.exit_status().unwrap_or(status)
    };
    let contained = move || ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(run)).ok();
    ::std::thread::scope(|scope| {
        ::std::thread::Builder::new()
            .stack_size(MAX_WRAPPER_STACK_BYTES)
            .spawn_scoped(scope, contained)
            .ok()
            .and_then(|thread| thread.join().ok())
            .flatten()
    })
}

/// What the wrapper may do, which is what bounds the work one initialization costs.
fn wrapper_session_config() -> SessionConfig {
    SessionConfig {
        bounds: Bounds {
            commands: MAX_WRAPPER_COMMANDS,
            command_bytes: MAX_WRAPPER_PROGRAM_BYTES,
            nesting: MAX_WRAPPER_PROGRAM_NESTING,
            ..Bounds::default()
        },
        output: Some(OutputLimits {
            lines: MAX_WRAPPER_OUTPUT_LINES,
            line_bytes: MAX_WRAPPER_OUTPUT_LINE_BYTES,
        }),
        ..SessionConfig::default()
    }
}

/// How much the tree the wrapper runs over may hold.
fn wrapper_volume_limits() -> VolumeLimits {
    VolumeLimits {
        files: MAX_WRAPPER_FILES,
        bytes: MAX_WRAPPER_TREE_BYTES,
        directories: MAX_WRAPPER_FILES,
        ..VolumeLimits::default()
    }
}

/// The TEXT files the deployment ships, by the absolute path the execution environment holds
/// each at: the entries of the deployment package under the task root, and the entries of each
/// of the function's layers under the layer root, where a later layer's entry wins over an
/// earlier one's — which is what mounting one layer's content over another's leaves.
///
/// ONE budget across every archive, which is what bounds what this read costs: as many entries
/// as an invocation's mounts are read under ([`MAX_PACKAGE_ENTRIES`]) and no more bytes than the
/// tree the program runs over may hold ([`MAX_WRAPPER_TREE_BYTES`]) — the program a deployment
/// ships is a script, so the whole of what it and its siblings can be read out of fits inside
/// that tree. An archive this emulator holds no readable bytes for contributes nothing, exactly
/// as a mount of it holds nothing.
pub(super) fn deployment_files(
    zip_bytes: Option<&[u8]>,
    layer_zips: &[Arc<Vec<u8>>],
) -> BTreeMap<String, String> {
    let mut budget = ReadBudget {
        entries: MAX_PACKAGE_ENTRIES,
        bytes: MAX_WRAPPER_TREE_BYTES as u64,
    };
    let mut files = BTreeMap::new();
    let mut read = |archive: Option<&[u8]>, root: &str, budget: &mut ReadBudget| {
        match text_entries_within(archive, budget) {
            Ok(entries) => {
                for entry in entries {
                    files.insert(format!("{root}/{}", entry.path), entry.source);
                }
            }
            Err(PackageFault::NotHeld | PackageFault::Unreadable(_)) => {}
        }
    };
    read(zip_bytes, TASK_ROOT, &mut budget);
    for archive in layer_zips {
        read(Some(archive.as_slice()), LAYER_ROOT, &mut budget);
    }
    files
}

/// The tree the wrapper runs over: the deployment's own files at the directories the execution
/// environment mounts them at, with those mounts sealed as the read-only filesystems they are —
/// so a write under one fails the way it fails on the real runtime — beside the writable
/// directory every environment has and its discarding device.
///
/// `ephemeral` is what the OTHER programs of this execution environment have already left in
/// that writable directory ([`super::environment_ephemeral`]): `/tmp` belongs to the
/// environment, so a program of it starts out reading what the programs before it wrote there.
///
/// The entries are seeded FIRST and the roots sealed after, because seeding is the
/// environment's own and not a program's write.
pub(super) fn deployment_volume(
    files: &BTreeMap<String, String>,
    ephemeral: &BTreeMap<String, String>,
) -> ShellVolume {
    let mut volume = ShellVolume::new(wrapper_volume_limits());
    volume.add_discarding_device(NULL_DEVICE);
    for directory in [TASK_ROOT, LAYER_ROOT, EPHEMERAL_ROOT] {
        volume.make_directories(directory);
    }
    for (path, contents) in files {
        volume.write(path, contents, false);
    }
    for root in [TASK_ROOT, LAYER_ROOT] {
        volume.seal_directory(root);
    }
    for (path, contents) in ephemeral {
        // Each entry is put back under the directory it was written in, which the environment
        // holds because the program that wrote it made it: a tree seeded without those
        // directories refuses the write and would drop every entry below the root.
        if let Some(above) = ::service_common::posix_shell_volume::parent_path(path) {
            volume.make_directories(&above);
        }
        volume.write(path, contents, false);
    }
    volume
}

/// `path` as the archive-relative path an entry under `root` is stored at: the path with that
/// mount root taken off, which is the name the archive holds it under ([`holds_entry`]).
fn relative_to(root: &str, path: &str) -> String {
    path.strip_prefix(&format!("{}/", root.trim_end_matches('/')))
        .unwrap_or(path)
        .to_string()
}

/// `named` resolved against the directory the initialization starts the program in, the way a
/// process resolves a path it was given.
fn at(cwd: &str, named: &str) -> String {
    if named.starts_with('/') {
        return resolved_path(named).unwrap_or_else(|| named.to_string());
    }
    let joined = format!("{}/{named}", cwd.trim_end_matches('/'));
    resolved_path(&joined).unwrap_or(joined)
}

#[cfg(test)]
mod tests;
