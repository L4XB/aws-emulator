// SPDX-License-Identifier: CC0-1.0

//! The COMMAND plane of an agent runtime: the shell a caller's command line is performed in
//! when it is sent to one of this plane's runtimes.
//!
//! `InvokeAgentRuntimeCommand` carries "the shell command to execute on the agent runtime.
//! This command is executed in the runtime environment and its output is streamed back to
//! the caller" (`smithy_query(query="doc", shape="InvokeAgentRuntimeCommandRequestBody",
//! member="command")`), so the command is PERFORMED here rather than stored: by the one
//! bounded, session-local POSIX shell this workspace drives for every service whose API
//! carries caller-supplied shell text (`service_common::posix_shell_session`), which
//! tokenizes and parses the line with the POSIX/bash grammar and performs its commands in
//! this process. NO HOST PROCESS IS STARTED — nothing here names `std::process::Command` or
//! any other spawn — no host `PATH` is resolved, no host file is opened and no socket is
//! reached: a command naming a program that session does not provide does not run at all and
//! is reported the way a shell reports that.
//!
//! What the command can reach is the RUNTIME SESSION it runs in and nothing else: the
//! session's own filesystem ([`super::RuntimeSessionRecord::session_files`]), handed to the
//! shell before the line runs and taken back out of it afterwards — so a file one command
//! wrote is a file the next command of the same session reads, and no command can see
//! another session's — and the environment variables the deployed runtime version configures
//! ([`super::DeployedAgent::environment`]), which are the environment the runtime gives
//! anything running in it.
//!
//! What the shell answers is what the stream reports: the lines the command wrote to standard
//! output, the lines it wrote to standard error, and the status it exited with — `0` for a
//! command that succeeded, the shell's own status for one that failed, and the status a shell
//! answers for a command it could not run when the program a line names is not one of the
//! shell's own utilities.

use std::collections::BTreeMap;
use std::time::Duration;

use ::service_common::posix_shell_session::{
    stream_text, Bounds, OutputLimits, SessionConfig, ShellSession, Statuses, NULL_DEVICE,
};
use ::service_common::posix_shell_volume::{ShellVolume, VolumeLimits};

/// `CommandExecutionStatus`'s value for a command that reached its own end (source:
/// `smithy_query(query="shape", shape="CommandExecutionStatus")`, values COMPLETED |
/// TIMED_OUT).
pub const COMMAND_COMPLETED: &str = "COMPLETED";

/// `CommandExecutionStatus`'s value for a command the runtime ended because it took longer
/// than the invocation allowed it, from the same enum.
pub const COMMAND_TIMED_OUT: &str = "TIMED_OUT";

/// How long a command invocation that asks for no `timeout` is allowed, and the bounds on
/// what one may ask for: "the maximum duration in seconds to wait for the command to
/// complete. If the command execution exceeds this timeout, it will be terminated. Default
/// is 300 seconds. Minimum is 1 second. Maximum is 3600 seconds." (`smithy_query(query="doc",
/// shape="InvokeAgentRuntimeCommandRequestBody", member="timeout")`).
pub const DEFAULT_COMMAND_TIMEOUT_SECONDS: i64 = 300;
/// See [`DEFAULT_COMMAND_TIMEOUT_SECONDS`].
pub const MIN_COMMAND_TIMEOUT_SECONDS: i64 = 1;
/// See [`DEFAULT_COMMAND_TIMEOUT_SECONDS`].
pub const MAX_COMMAND_TIMEOUT_SECONDS: i64 = 3_600;

/// The most lines of one stream a command's answer carries, and the most bytes of one line.
///
/// EMULATOR bounds, not modelled ones: the lines travel in this process's memory on their way
/// to the stream, so what a one-line command can make it hold and send is bounded here rather
/// than by the command.
const MAX_OUTPUT_LINES: usize = 2_048;
/// See [`MAX_OUTPUT_LINES`].
const MAX_OUTPUT_LINE_BYTES: usize = 8 * 1024;

/// How many files the filesystem of ONE runtime session holds at once, how many bytes one of
/// them may hold, and how many bytes the whole of it may hold.
///
/// EMULATOR ceilings like the two above: the filesystem is what a session's commands and its
/// agent invocations write, and it is held in this process's memory between the calls of one
/// session, so what it may grow to is decided here.
pub(crate) const MAX_COMMAND_FILES: usize = 256;
/// See [`MAX_COMMAND_FILES`].
pub(crate) const MAX_COMMAND_FILE_BYTES: usize = 256 * 1024;
/// See [`MAX_COMMAND_FILES`].
pub(crate) const MAX_COMMAND_TREE_BYTES: usize = 4 * 1024 * 1024;

/// How many bytes of MEMORY one command of a runtime session may hold at once.
///
/// An EMULATOR bound for the same reason: the command line is the caller's own, so what
/// performing it can make this process hold is decided here, and a command that would go past
/// it is killed where it stands rather than left to allocate on.
const MAX_COMMAND_MEMORY_BYTES: usize = 8 * 1024 * 1024;

/// What one command invocation produced: the two streams, the status it ended with, whether
/// the runtime ENDED it for taking longer than the invocation allowed, and what the command
/// itself stated it took.
#[derive(Debug, Clone)]
pub struct RuntimeCommandRun {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    /// Whether the command was ended for passing the time the invocation allowed it, which is
    /// what makes the answer's status `TIMED_OUT` rather than `COMPLETED`.
    pub timed_out: bool,
    /// What the command's own `sleep` commands stated it took. No thread waited for it: the
    /// invocation honours it by answering no sooner than the time the command stated, which is
    /// what makes a command that waits take that time.
    pub slept: Duration,
}

impl RuntimeCommandRun {
    /// The `CommandExecutionStatus` this run ended in.
    #[must_use]
    pub fn status(&self) -> &'static str {
        if self.timed_out {
            COMMAND_TIMED_OUT
        } else {
            COMMAND_COMPLETED
        }
    }
}

/// How long one command invocation is allowed: what it asked for, inside the published
/// bounds, and the published default for one that asked for nothing.
#[must_use]
pub fn allowed_command_time(timeout_seconds: Option<i32>) -> Duration {
    let asked = i64::from(timeout_seconds.unwrap_or(0));
    let seconds = if timeout_seconds.is_none() || asked <= 0 {
        DEFAULT_COMMAND_TIMEOUT_SECONDS
    } else {
        asked.clamp(MIN_COMMAND_TIMEOUT_SECONDS, MAX_COMMAND_TIMEOUT_SECONDS)
    };
    Duration::from_secs(u64::try_from(seconds).unwrap_or(0))
}

/// The directory a command of an agent runtime starts in, which the paths it names without
/// one are resolved against.
///
/// The runtime serves one session out of one container, so a command of it runs over that
/// container's filesystem with a working directory of its own — and the one directory both
/// kinds of call of a session can WRITE is the writable one the runtime gives the deployed
/// code ([`super::SESSION_STORAGE_ROOT`]), which is therefore where a command's relative path
/// lands and where a file one call leaves for another one lives.
pub const COMMAND_WORKING_DIRECTORY: &str = super::SESSION_STORAGE_ROOT;

/// Perform `command` in the runtime session whose filesystem is `files`, with `environment`
/// as the environment the runtime gives it, allowing it `allowed` of the time its own waits
/// state it took.
///
/// `files` is left holding the filesystem as the command left it, so the next call of the same
/// session reads what this one wrote and a removal is gone from it. A file whose bytes are not
/// text is not in it at all: a shell reads and writes text, so the filesystem is text.
///
/// The session runs over the FILESYSTEM of its runtime's container rather than over a bare set
/// of paths: it has directories of its own and a working directory to resolve a relative path
/// against, so a command changing directory, asking which one it is in, or writing under a
/// directory it made is performed exactly as it is in the container — and the device every
/// POSIX environment discards a stream to is there to be written to.
pub fn run_runtime_command(
    command: &str,
    environment: &BTreeMap<String, String>,
    files: &mut BTreeMap<String, String>,
    allowed: Duration,
) -> RuntimeCommandRun {
    let mut tree = ShellVolume::new(VolumeLimits {
        // What the session's filesystem may hold, which is what the records of a session hold
        // between its calls.
        files: MAX_COMMAND_FILES,
        bytes: MAX_COMMAND_TREE_BYTES,
        ..VolumeLimits::default()
    });
    tree.add_discarding_device(NULL_DEVICE);
    tree.make_directories(COMMAND_WORKING_DIRECTORY);
    for (path, text) in files.iter() {
        tree.put_file(path, text);
    }
    let mut session = ShellSession::in_volume(
        environment.clone(),
        SessionConfig {
            statuses: Statuses::default(),
            bounds: Bounds {
                // What the filesystem may hold is the volume's own; the total time a command
                // may STATE is the longest an invocation may allow one, so the allowance below
                // is what ends it.
                files: MAX_COMMAND_FILES,
                file_bytes: MAX_COMMAND_FILE_BYTES,
                tree_bytes: MAX_COMMAND_TREE_BYTES,
                sleep_seconds: u64::try_from(MAX_COMMAND_TIMEOUT_SECONDS).unwrap_or(0),
                ..Bounds::default()
            },
            output: Some(OutputLimits {
                lines: MAX_OUTPUT_LINES,
                line_bytes: MAX_OUTPUT_LINE_BYTES,
            }),
            memory: Some(MAX_COMMAND_MEMORY_BYTES),
        },
        tree,
    )
    .in_directory(COMMAND_WORKING_DIRECTORY)
    // The answer reports the two streams as members of its own — `contentDelta` carries
    // `stdout` and `stderr` apart — so a diagnostic is kept on the stream it was written to
    // rather than also put on the one console a container's log file is.
    .reporting_both_streams()
    .allowing_time(allowed);

    let status = session.run(command);
    let exit_code = session.exit_status().unwrap_or(status);
    let timed_out = session.ended_for_time();

    // The filesystem as the command left it, back into the session's own.
    *files = session
        .tree_files()
        .into_iter()
        .map(|(path, contents)| (path.to_string(), contents.to_string()))
        .collect();

    RuntimeCommandRun {
        stdout: stream_text(session.output(), session.output_ends_with_newline()),
        stderr: stream_text(session.errors(), session.errors_end_with_newline()),
        exit_code,
        timed_out,
        slept: session.slept(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the allowance is what the invocation asked for inside the published bounds, and
    /// the published default for one that asked for nothing. Rows cover the default, both
    /// published bounds and one value past each of them.
    #[test]
    fn the_allowance_is_what_the_invocation_asked_for_inside_the_published_bounds() {
        // (case, what the body asked for, the seconds allowed)
        let rows: [(&str, Option<i32>, u64); 6] = [
            ("no timeout at all", None, 300),
            ("the published minimum", Some(1), 1),
            ("the published maximum", Some(3_600), 3_600),
            ("one second past the maximum", Some(3_601), 3_600),
            ("one below the minimum", Some(0), 300),
            ("a value in between", Some(42), 42),
        ];
        for (case, asked, expected) in rows {
            let allowed = allowed_command_time(asked);
            assert_eq!(
                allowed.as_secs(),
                expected,
                "case {case:?}: expected {expected}s, got {allowed:?}"
            );
        }
    }

    /// RULE: the command is performed — what it wrote, the status it exited with and what it
    /// left in the session's tree are the shell's own — and the tree persists across the
    /// commands of one session.
    #[test]
    fn a_command_is_performed_and_its_tree_persists() {
        let environment: BTreeMap<String, String> =
            [("AGENT_STAGE".to_string(), "probe".to_string())]
                .into_iter()
                .collect();
        let mut files: BTreeMap<String, String> = BTreeMap::new();

        let wrote = run_runtime_command(
            "echo \"$AGENT_STAGE\" > stage.txt",
            &environment,
            &mut files,
            allowed_command_time(None),
        );
        assert_eq!(
            (wrote.exit_code, wrote.status()),
            (0, COMMAND_COMPLETED),
            "case \"a redirection of the environment\": got {wrote:?}"
        );
        assert_eq!(
            files
                .get(&format!("{COMMAND_WORKING_DIRECTORY}/stage.txt"))
                .map(String::as_str),
            Some("probe\n"),
            "case \"a redirection of the environment\": expected the file in the session's \
             filesystem, at the path the working directory resolves it to, got {files:?}"
        );

        let read = run_runtime_command(
            "cat stage.txt",
            &environment,
            &mut files,
            allowed_command_time(None),
        );
        assert_eq!(
            (read.exit_code, read.stdout.as_str()),
            (0, "probe\n"),
            "case \"the next command of the session\": got {read:?}"
        );

        // A command naming nothing the shell provides did not run, and says so the way a
        // shell says it.
        let unresolved = run_runtime_command(
            "definitely-not-a-utility",
            &environment,
            &mut files,
            allowed_command_time(None),
        );
        assert_eq!(
            unresolved.exit_code, 127,
            "case \"a command nothing resolved\": got {unresolved:?}"
        );
        assert!(
            !unresolved.stderr.is_empty(),
            "case \"a command nothing resolved\": expected a diagnostic, got {unresolved:?}"
        );
    }

    /// RULE: a command runs over the runtime's own FILESYSTEM, with a working directory: the
    /// shell writes which directory it is in, a change of directory is what a relative path is
    /// then resolved against, a directory the command made is one it can write under, and the
    /// device a POSIX environment discards a stream to stores nothing.
    ///
    /// The rows span the forms that reach the filesystem of the environment rather than a bare
    /// set of paths.
    #[test]
    fn a_command_runs_over_the_runtimes_filesystem_with_a_working_directory() {
        let environment = BTreeMap::new();
        // (case, the command line, what it writes to standard output, the path its file is at)
        let rows: [(&str, &str, &str, Option<&str>); 4] = [
            (
                "the directory a command starts in",
                "pwd",
                "/tmp\n",
                None,
            ),
            (
                "a relative path after a change of directory",
                "mkdir -p /tmp/work && cd /tmp/work && printf '%s' held > note.txt",
                "",
                Some("/tmp/work/note.txt"),
            ),
            (
                "a directory the command made, written under by absolute path",
                "mkdir -p /tmp/work/deeper && printf '%s' held > /tmp/work/deeper/note.txt",
                "",
                Some("/tmp/work/deeper/note.txt"),
            ),
            (
                "a stream sent to the null device",
                "echo discarded > /dev/null",
                "",
                None,
            ),
        ];
        for (case, line, stdout, held) in rows {
            let mut files: BTreeMap<String, String> = BTreeMap::new();
            let run = run_runtime_command(line, &environment, &mut files, allowed_command_time(None));
            assert_eq!(
                (run.exit_code, run.stdout.as_str(), run.stderr.as_str()),
                (0, stdout, ""),
                "case {case:?}: expected a success writing {stdout:?}, got {run:?}"
            );
            match held {
                Some(path) => assert_eq!(
                    files.get(path).map(String::as_str),
                    Some("held"),
                    "case {case:?}: expected the file at {path:?}, got {files:?}"
                ),
                None => assert!(
                    files.is_empty(),
                    "case {case:?}: expected nothing stored, got {files:?}"
                ),
            }
        }
    }

    /// RULE: a command whose own waits state more time than the invocation allows it is ENDED
    /// where it stands, so its status is `TIMED_OUT` and what it wrote after that point was
    /// never written.
    #[test]
    fn a_command_past_its_allowance_is_ended_and_reports_timed_out() {
        let environment = BTreeMap::new();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        let run = run_runtime_command(
            "echo before; sleep 30; echo after",
            &environment,
            &mut files,
            allowed_command_time(Some(1)),
        );
        assert_eq!(
            run.status(),
            COMMAND_TIMED_OUT,
            "case \"a command past its allowance\": got {run:?}"
        );
        assert_eq!(
            run.stdout, "before\n",
            "case \"a command past its allowance\": expected only what it wrote before, got \
             {run:?}"
        );
    }
}
