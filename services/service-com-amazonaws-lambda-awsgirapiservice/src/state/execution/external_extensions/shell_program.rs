// SPDX-License-Identifier: CC0-1.0

//! An extension program the execution environment's own SHELL performs: the shell script every
//! published example of an external extension is, run over the files the deployment ships.
//!
//! What performs it is the ONE bounded, in-process POSIX shell session this workspace performs
//! caller-supplied shell programs with ([`::service_common::posix_shell_session`], which the
//! program that starts the runtime is performed by too — [`super::super::exec_wrapper`]), over a
//! tree holding the TEXT files the deployment package and the function's layers ship, at the two
//! directories a managed runtime mounts them at and sealed read-only as those mounts are.
//! Nothing here starts a host process and nothing opens a host path.
//!
//! The one program that tree does not hold is the HTTP CLIENT the extension addresses the
//! Extensions API with: that is the environment's own, provided to the session as a program of
//! the environment ([`super::client`]).

use ::std::sync::Arc;

use ::service_common::posix_shell_session::{
    shared, Bounds, EnvironmentPrograms, OutputLimits, SessionConfig, ShellSession,
};

use super::super::runtime_api::Sandbox;
use super::{client, Context, Program, EXTENSIONS_ROOT};

/// How many commands one extension program may perform, how long its program may be and how
/// deeply it may nest: the figures the other caller-supplied program of an execution environment
/// is performed under ([`super::super::exec_wrapper`]), because an extension is the same kind of
/// program — a script the deployment ships, read in one piece. The command bound is what ENDS a
/// program that keeps polling after the environment has shut down.
const MAX_EXTENSION_COMMANDS: usize = 1_000;

/// See [`MAX_EXTENSION_COMMANDS`].
const MAX_EXTENSION_PROGRAM_NESTING: usize = 256;

/// How many lines of each of an extension's streams are kept, and how many bytes one of them
/// carries: what it wrote goes to the log of the environment it runs in, so it is kept under the
/// same shape of bound as the program that starts the runtime.
const MAX_EXTENSION_OUTPUT_LINES: usize = 256;

/// See [`MAX_EXTENSION_OUTPUT_LINES`].
const MAX_EXTENSION_OUTPUT_LINE_BYTES: usize = 8 * 1024;

/// The stack the thread one extension is performed on is given, which is the stack the other
/// caller-supplied program of an environment is performed on
/// ([`super::super::exec_wrapper`]).
pub(super) const MAX_EXTENSION_STACK_BYTES: usize = 16 * 1024 * 1024;

/// What PERFORMING one extension program came to: the status its session ended with and what the
/// program wrote on each of its streams.
#[derive(Debug, Default)]
pub(super) struct Ran {
    /// The status the program ended with.
    pub status: i32,
    /// What it wrote on standard output.
    pub output: Vec<String>,
    /// What it wrote on standard error.
    pub errors: Vec<String>,
}

/// PERFORM `program` in a session of this execution environment, and report what it came to.
pub(super) fn performed(program: &Program, sandbox: &Sandbox, context: &Context) {
    let ran = run(program, sandbox, context);
    ::tracing::debug!(
        extension = %program.name,
        status = ran.status,
        wrote = ?ran.output,
        said = ?ran.errors,
        "an external extension of this execution environment ran to its end"
    );
}

/// The run itself, answered so a test can read what the program came to.
pub(super) fn run(program: &Program, sandbox: &Sandbox, context: &Context) -> Ran {
    let catalog: Arc<dyn EnvironmentPrograms> =
        Arc::new(client::ExtensionsApiClient::new(sandbox.clone()));
    let path = format!("{EXTENSIONS_ROOT}/{}", program.name);
    let mut session = ShellSession::in_volume(
        context.environment.clone(),
        session_config(),
        super::super::exec_wrapper::deployment_volume(
            &context.files,
            &context.ephemeral.entries(),
        ),
    )
    .in_directory(EXTENSIONS_ROOT)
    // The program is invoked under its own PATH, which is what `$0` is worth inside it — and
    // therefore the name an extension that registers under its own file name registers with.
    .with_arguments(vec![path])
    .with_environment_programs(shared(&catalog));
    let ran = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
        // The program is handed over in ONE piece, so the action it asked for on its own end is
        // performed when it ends ([`ShellSession::run_to_its_end`]).
        let status = session.run_to_its_end(&program.source);
        // What it left in the one writable directory of the environment is the ENVIRONMENT's,
        // so the handler — and the next invocation this environment serves — reads it
        // ([`super::super::environment_ephemeral`]).
        context.ephemeral.left_behind(session.volume());
        Ran {
            status: session.exit_status().unwrap_or(status),
            output: session.output().to_vec(),
            errors: session.errors().to_vec(),
        }
    }));
    ran.unwrap_or_default()
}

/// What one extension program may do, which is what bounds the work one environment costs.
fn session_config() -> SessionConfig {
    SessionConfig {
        bounds: Bounds {
            commands: MAX_EXTENSION_COMMANDS,
            command_bytes: super::MAX_EXTENSION_PROGRAM_BYTES,
            nesting: MAX_EXTENSION_PROGRAM_NESTING,
            ..Bounds::default()
        },
        output: Some(OutputLimits {
            lines: MAX_EXTENSION_OUTPUT_LINES,
            line_bytes: MAX_EXTENSION_OUTPUT_LINE_BYTES,
        }),
        ..SessionConfig::default()
    }
}
